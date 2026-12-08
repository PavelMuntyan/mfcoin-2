use codec::DecodeAll;
use jsonrpsee::{core::client::ClientT, http_client::HttpClientBuilder, rpc_params};
use serde::{Deserialize, Serialize};
use sp_core::H256;
use std::{
    path::{Path, PathBuf},
    str::FromStr,
};
use subxt::{config::DefaultExtrinsicParamsBuilder, dynamic::Value, OnlineClient};

/// Chain configuration: Polkadot's, plus the stage 11.3 `CheckPqcSignature` extension. Without
/// it, subxt refuses to build any transaction for a runtime that has the extension
/// (`UnknownTransactionExtension`). On a runtime without the extension it is not used.
mod mfc_config {
    use subxt::{
        client::ClientState,
        config::{
            polkadot::MultiAddress,
            transaction_extensions::{self, AnyOf},
            Config, ExtrinsicParams, ExtrinsicParamsEncoder, ExtrinsicParamsError, PolkadotConfig,
            TransactionExtension,
        },
        ext::{codec::Encode, scale_value},
    };

    #[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
    pub enum MfcConfig {}

    impl Config for MfcConfig {
        type AccountId = <PolkadotConfig as Config>::AccountId;
        type Signature = <PolkadotConfig as Config>::Signature;
        type Hasher = <PolkadotConfig as Config>::Hasher;
        type Header = <PolkadotConfig as Config>::Header;
        type AssetId = <PolkadotConfig as Config>::AssetId;
        type Address = MultiAddress<Self::AccountId, ()>;
        type ExtrinsicParams = AnyOf<
            Self,
            (
                transaction_extensions::VerifySignature<Self>,
                transaction_extensions::CheckSpecVersion,
                transaction_extensions::CheckTxVersion,
                transaction_extensions::CheckNonce,
                transaction_extensions::CheckGenesis<Self>,
                transaction_extensions::CheckMortality<Self>,
                transaction_extensions::ChargeAssetTxPayment<Self>,
                transaction_extensions::ChargeTransactionPayment,
                transaction_extensions::CheckMetadataHash,
                CheckPqcSignature,
            ),
        >;
    }

    /// The relayer's account is legacy (Sr25519 only), so it always sends `None`: one 0x00 byte
    /// and no implicit data.
    pub struct CheckPqcSignature;

    impl<T: Config> ExtrinsicParams<T> for CheckPqcSignature {
        type Params = ();
        fn new(_client: &ClientState<T>, _params: ()) -> Result<Self, ExtrinsicParamsError> {
            Ok(CheckPqcSignature)
        }
    }

    impl ExtrinsicParamsEncoder for CheckPqcSignature {
        fn encode_value_to(&self, v: &mut Vec<u8>) {
            None::<()>.encode_to(v);
        }
    }

    impl<T: Config> TransactionExtension<T> for CheckPqcSignature {
        type Decoded = scale_value::Value;
        fn matches(identifier: &str, _type_id: u32, _types: &scale_info::PortableRegistry) -> bool {
            identifier == "CheckPqcSignature"
        }
    }

    /// Default parameters with an explicit nonce.
    pub fn params(
        nonce: u64,
    ) -> <<MfcConfig as Config>::ExtrinsicParams as ExtrinsicParams<MfcConfig>>::Params {
        let (a, b, c, d, e, f, g, h, i) =
            super::DefaultExtrinsicParamsBuilder::<MfcConfig>::default().nonce(nonce).build();
        (a, b, c, d, e, f, g, h, i, ())
    }
}
use mfc_config::MfcConfig;
use subxt_signer::{
    sr25519::{self, Keypair},
    SecretUri,
};

const MAX_PENDING: usize = 1200;
const RELEASE_BATCH_SIZE: usize = 64;
/// Runtime 122 accepts the GRANDPA justification of a canonical descendant as evidence for a
/// mature ancestor, so blocks finalized as part of a batch no longer lose their validator reward.
const DESCENDANT_EVIDENCE_SPEC_VERSION: u64 = 122;

fn proof_counts(proof: &[u8]) -> Result<(u32, u32), Box<dyn std::error::Error>> {
    let justification = sc_consensus_grandpa::GrandpaJustification::<
        solochain_template_runtime::opaque::Block,
    >::decode_all(&mut &proof[..])?;
    Ok((
        justification.justification.commit.precommits.len() as u32,
        justification.justification.votes_ancestries.len() as u32,
    ))
}

#[derive(Default, Serialize, Deserialize)]
struct Queue {
    next_target: u32,
    pending: Vec<PendingProof>,
    #[serde(default)]
    bootstrap_complete: bool,
    #[serde(default)]
    next_batch_at: u32,
}

#[derive(Clone, Serialize, Deserialize)]
struct PendingProof {
    target: u32,
    proof: Vec<u8>,
    /// Block whose justification is used when the target has none of its own.
    #[serde(default)]
    source: Option<u32>,
}

async fn spec_version(
    http: &jsonrpsee::http_client::HttpClient,
) -> Result<u64, Box<dyn std::error::Error>> {
    let version = http
        .request::<serde_json::Value, _>("state_getRuntimeVersion", rpc_params![])
        .await?;
    version["specVersion"]
        .as_u64()
        .ok_or_else(|| "Missing specVersion".into())
}

async fn block_justification(
    http: &jsonrpsee::http_client::HttpClient,
    number: u32,
) -> Result<Option<Vec<u8>>, Box<dyn std::error::Error>> {
    let hash = http
        .request::<H256, _>("chain_getBlockHash", rpc_params![number])
        .await?;
    let block = http
        .request::<serde_json::Value, _>("chain_getBlock", rpc_params![hash])
        .await?;
    match justification_bytes(&block) {
        Ok(proof) => Ok(Some(proof)),
        Err(error) => {
            let reason = error.to_string();
            if reason == "Missing justifications"
                || reason == "No FRNK justification in target block"
            {
                Ok(None)
            } else {
                Err(format!("Cannot read justification of block {number}: {reason}").into())
            }
        }
    }
}

/// Justifications are stored per node, so the cache is reset whenever the endpoint changes.
#[derive(Default)]
struct DescendantCache {
    /// Nearest justified block found so far and its justification.
    found: Option<(u32, Vec<u8>)>,
    /// Every block up to this number is known to carry no justification of its own.
    scanned_through: u32,
}

/// Finds the nearest finalized descendant of `target` that carries its own justification.
async fn descendant_justification(
    http: &jsonrpsee::http_client::HttpClient,
    target: u32,
    finalized: u32,
    cache: &mut DescendantCache,
) -> Result<Option<(u32, Vec<u8>)>, Box<dyn std::error::Error>> {
    if let Some((source, proof)) = &cache.found {
        if *source > target && *source <= finalized {
            return Ok(Some((*source, proof.clone())));
        }
    }
    let first = target.max(cache.scanned_through).saturating_add(1);
    for number in first..=finalized {
        if let Some(proof) = block_justification(http, number).await? {
            cache.found = Some((number, proof.clone()));
            return Ok(Some((number, proof)));
        }
        cache.scanned_through = number;
    }
    Ok(None)
}

fn justification_bytes(block: &serde_json::Value) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let entries = block["justifications"]
        .as_array()
        .ok_or("Missing justifications")?;
    for entry in entries {
        let is_grandpa = entry[0]
            .as_array()
            .map(|id| {
                id.iter()
                    .map(|byte| byte.as_u64().unwrap_or_default())
                    .collect::<Vec<_>>()
                    == vec![70, 82, 78, 75]
            })
            .unwrap_or(false);
        if is_grandpa {
            if let Some(bytes) = entry[1].as_array() {
                return bytes
                    .iter()
                    .map(|byte| {
                        byte.as_u64()
                            .and_then(|value| u8::try_from(value).ok())
                            .ok_or_else(|| "Invalid FRNK byte".into())
                    })
                    .collect();
            }
            return Ok(sp_core::bytes::from_hex(
                entry[1].as_str().ok_or("Missing FRNK proof")?,
            )?);
        }
    }
    Err("No FRNK justification in target block".into())
}

fn load_queue(path: &Path) -> Result<Queue, Box<dyn std::error::Error>> {
    if !path.exists() {
        return Ok(Queue::default());
    }
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

fn save_queue(path: &Path, queue: &Queue) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec(queue)?)?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

async fn reward(
    http: &jsonrpsee::http_client::HttpClient,
    target: u32,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(http
        .request(
            "mfc_validatorReward",
            rpc_params![target, Option::<H256>::None],
        )
        .await?)
}

async fn submit_releases(
    api: &OnlineClient<MfcConfig>,
    http: &jsonrpsee::http_client::HttpClient,
    signer: &Keypair,
    pending: &[PendingProof],
) -> Result<(), Box<dyn std::error::Error>> {
    let account_id = <Keypair as subxt::tx::Signer<MfcConfig>>::account_id(signer);
    // The pool-aware next index: the runtime API answers at the finalized block, which on Main Net
    // trails the best block by ~15 blocks, so after a restart it returns nonces already used by
    // included-but-unfinalized releases and the pool rejects them as outdated (1010).
    let mut nonce = http
        .request::<u64, _>("system_accountNextIndex", rpc_params![account_id.to_string()])
        .await?;
    let mut submitted = Vec::new();
    let mut submission_error = None;
    for pending in pending {
        let (signer_count, ancestry_count) = proof_counts(&pending.proof)?;
        println!(
            "validator_relay_submitting=true target={} signers={signer_count} ancestry={ancestry_count} proof_bytes={}",
            pending.target,
            pending.proof.len()
        );
        let release = subxt::dynamic::tx(
            "MfcRewards",
            "release_validator_reward",
            vec![
                Value::u128(pending.target.into()),
                Value::from_bytes(&pending.proof),
                Value::u128(signer_count.into()),
                Value::u128(ancestry_count.into()),
            ],
        );
        let params = mfc_config::params(nonce);
        match api
            .tx()
            .sign_and_submit_then_watch(&release, signer, params)
            .await
        {
            Ok(progress) => {
                submitted.push((pending.target, pending.source, progress));
                nonce += 1;
            }
            Err(error) => {
                submission_error = Some((pending.target, error));
                break;
            }
        }
    }

    let mut finalization_error = None;
    for (target, source, progress) in submitted {
        match progress.wait_for_finalized_success().await {
            Ok(_) => println!("validator_relay_finalized=true target={target}"),
            Err(error) => {
                let obligation = reward(http, target).await?;
                if obligation.is_null() {
                    println!("validator_relay_expired_skipped=true target={target}");
                } else if obligation["released"].is_null() && source.is_some() {
                    // A descendant signed by a later validator set cannot release this target.
                    println!(
                        "validator_relay_descendant_rejected=true target={target} source={} error={error}",
                        source.unwrap_or_default()
                    );
                } else if obligation["released"].is_null() {
                    finalization_error = Some((target, error));
                    break;
                } else {
                    println!("validator_relay_finalized=true target={target}");
                }
            }
        }
    }
    if let Some((target, error)) = submission_error {
        if error.to_string().contains("Inability to pay some fees") {
            eprintln!("validator_relay_insufficient_fees=true target={target}");
        }
        return Err(format!("Release submission failed for target {target}: {error}").into());
    }
    if let Some((target, error)) = finalization_error {
        if error.to_string().contains("Inability to pay some fees") {
            eprintln!("validator_relay_insufficient_fees=true target={target}");
        }
        return Err(format!("Release failed for target {target}: {error}").into());
    }
    Ok(())
}

fn should_failover(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "transport error",
        "connection refused",
        "connection closed",
        "connection reset",
        "broken pipe",
        "request timeout",
        "request timed out",
        "timed out",
        "deadline elapsed",
        "websocket",
        "unexpected eof",
        "incomplete message",
        "dns error",
        "network error",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

fn should_retry(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("transaction is outdated") || message.contains("priority is too low")
}

fn error_chain(mut error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    while let Some(source) = error.source() {
        message.push_str(&format!(" {source}"));
        error = source;
    }
    message
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_transport_errors_trigger_failover() {
        for message in [
            "RPC error: Request timeout",
            "Transport error: connection refused",
            "WebSocket connection closed",
            "unexpected EOF",
        ] {
            assert!(super::should_failover(message), "{message}");
        }
        for message in [
            "Release failed: Invalid transaction: Inability to pay some fees",
            "Invalid Transaction (1010)",
            "Transaction is outdated",
            "Priority is too low",
            "Reward relayer queue is full",
            "Permission denied",
        ] {
            assert!(!super::should_failover(message), "{message}");
        }

        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("client error (Connect)")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        let error = Outer(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "Connection refused",
        ));
        assert!(super::should_failover(&super::error_chain(&error)));
        assert!(super::should_retry(
            "Invalid transaction: Transaction is outdated"
        ));
        assert!(super::should_retry("Priority is too low"));
        assert!(!super::should_retry("Inability to pay some fees"));
        assert!(!super::should_retry("Connection refused"));
    }
}

async fn flush_pending(
    api: &OnlineClient<MfcConfig>,
    http: &jsonrpsee::http_client::HttpClient,
    signer: &Keypair,
    queue_path: &Path,
    queue: &mut Queue,
) -> Result<(), Box<dyn std::error::Error>> {
    let pending = std::mem::take(&mut queue.pending);
    for (index, chunk) in pending.chunks(RELEASE_BATCH_SIZE).enumerate() {
        if let Err(error) = submit_releases(api, http, signer, chunk).await {
            queue
                .pending
                .extend_from_slice(&pending[index * RELEASE_BATCH_SIZE..]);
            save_queue(queue_path, queue)?;
            return Err(error);
        }
    }
    save_queue(queue_path, queue)?;
    Ok(())
}

async fn connect(
    url: &str,
) -> Result<
    (
        OnlineClient<MfcConfig>,
        jsonrpsee::http_client::HttpClient,
    ),
    Box<dyn std::error::Error>,
> {
    let api = OnlineClient::<MfcConfig>::from_insecure_url(url).await?;
    // Follow runtime upgrades: without this, the client keeps the metadata, spec version and
    // transaction extensions of the runtime it connected to, and every release after an upgrade
    // fails until the process is restarted.
    let updater = api.updater();
    tokio::spawn(async move {
        if let Err(error) = updater.perform_runtime_updates().await {
            eprintln!("validator_relay_runtime_update_error=true error={error}");
        }
    });
    let http = HttpClientBuilder::default().build(url.replace("ws://", "http://"))?;
    Ok((api, http))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("DEVNET_WS_URL").unwrap_or_else(|_| "ws://127.0.0.1:9944".to_string());
    let local = url.starts_with("ws://127.0.0.1:") || url.starts_with("ws://localhost:");
    let signer = if let Ok(seed) = std::env::var("MFC_RELAYER_SEED") {
        let uri = SecretUri::from_str(&seed)?;
        Keypair::from_uri(&uri)?
    } else if local {
        sr25519::dev::alice()
    } else {
        return Err("MFC_RELAYER_SEED is required outside the development network".into());
    };
    let queue_path = match std::env::var("MFC_RELAYER_QUEUE") {
        Ok(path) => PathBuf::from(path),
        Err(_) if local => PathBuf::from(".devnet/reward-relayer-queue.json"),
        Err(_) => {
            return Err("MFC_RELAYER_QUEUE is required outside the development network".into())
        }
    };
    let start = std::env::var("MFC_RELAYER_START_TARGET")
        .ok()
        .map(|value| value.parse::<u32>())
        .transpose()?
        .unwrap_or(1);
    let end = std::env::var("MFC_RELAYER_END_TARGET")
        .ok()
        .map(|value| value.parse::<u32>())
        .transpose()?;
    let batch_interval = std::env::var("MFC_RELAYER_BATCH_INTERVAL")
        .ok()
        .map(|value| value.parse::<u32>())
        .transpose()?
        .unwrap_or(1);
    if batch_interval == 0 {
        return Err("MFC_RELAYER_BATCH_INTERVAL must be positive".into());
    }
    let once = std::env::var("MFC_RELAYER_ONCE").unwrap_or_default() == "1";
    let mut once_mature = None;
    let mut urls = vec![url];
    if let Ok(fallbacks) = std::env::var("MFC_RELAYER_FALLBACK_WS_URLS") {
        urls.extend(
            fallbacks
                .split(',')
                .filter(|value| !value.trim().is_empty())
                .map(|value| value.trim().to_string()),
        );
    }
    let mut active = 0;
    let (mut api, mut http) = loop {
        match connect(&urls[active]).await {
            Ok(client) => break client,
            Err(error) => {
                eprintln!(
                    "validator_relay_rpc_error=true endpoint={} error={error}",
                    urls[active]
                );
                active = (active + 1) % urls.len();
                if active == 0 {
                    return Err(error);
                }
            }
        }
    };
    println!(
        "validator_relay_rpc_connected=true endpoint={}",
        urls[active]
    );
    let mut queue = load_queue(&queue_path)?;
    if queue.next_target == 0 {
        queue.next_target = start;
    }
    if batch_interval > 1 && queue.next_batch_at == 0 {
        queue.next_batch_at = queue.next_target.max(start);
    }
    let mut last_lag_report = std::time::Instant::now() - std::time::Duration::from_secs(60);
    let mut descendant_cache = DescendantCache::default();

    loop {
        // The runtime version the client builds transactions for in this round.
        let spec_at_start = api.runtime_version().spec_version;
        let result: Result<(), Box<dyn std::error::Error>> = async {
            let mut unreleased = Vec::new();
            for pending in &queue.pending {
                let obligation = reward(&http, pending.target).await?;
                if obligation.is_null() {
                    println!(
                        "validator_relay_expired_skipped=true target={}",
                        pending.target
                    );
                } else if obligation["released"].is_null() {
                    unreleased.push(pending.clone());
                }
            }
            queue.pending = unreleased;
            save_queue(&queue_path, &queue)?;
            flush_pending(&api, &http, &signer, &queue_path, &mut queue).await?;

            let finalized_hash = http
                .request::<H256, _>("chain_getFinalizedHead", rpc_params![])
                .await?;
            let header = http
                .request::<serde_json::Value, _>("chain_getHeader", rpc_params![finalized_hash])
                .await?;
            let finalized = u32::from_str_radix(
                header["number"]
                    .as_str()
                    .ok_or("Missing finalized number")?
                    .trim_start_matches("0x"),
                16,
            )?;
            if last_lag_report.elapsed() >= std::time::Duration::from_secs(60) {
                println!(
                    "validator_relay_lag={} finalized={} next_target={}",
                    finalized.saturating_sub(queue.next_target),
                    finalized,
                    queue.next_target
                );
                last_lag_report = std::time::Instant::now();
            }
            let current_mature = end.map_or_else(
                || finalized.saturating_sub(10),
                |target| target.min(finalized.saturating_sub(10)),
            );
            let mature = if once {
                *once_mature.get_or_insert(current_mature)
            } else {
                current_mature
            };
            let batch_due = batch_interval == 1 || mature >= queue.next_batch_at;
            let descendant_evidence =
                spec_version(&http).await? >= DESCENDANT_EVIDENCE_SPEC_VERSION;
            while queue.next_target <= mature && batch_due {
                let target = queue.next_target;
                let obligation = reward(&http, target).await?;
                if obligation.is_null() || !obligation["released"].is_null() {
                    queue.next_target += 1;
                    save_queue(&queue_path, &queue)?;
                    continue;
                }
                let (proof, source) = match block_justification(&http, target).await? {
                    Some(proof) => (proof, None),
                    None if descendant_evidence => {
                        match descendant_justification(
                            &http,
                            target,
                            finalized,
                            &mut descendant_cache,
                        )
                        .await?
                        {
                            Some((source, proof)) => {
                                println!(
                                    "validator_relay_descendant_evidence=true target={target} source={source}"
                                );
                                (proof, Some(source))
                            }
                            // No finalized descendant is justified yet: wait rather than lose
                            // the reward. A target whose obligation expires is skipped above.
                            None => break,
                        }
                    }
                    None => {
                        println!("validator_relay_unfinalized_skipped=true target={target}");
                        queue.next_target += 1;
                        save_queue(&queue_path, &queue)?;
                        continue;
                    }
                };
                queue.bootstrap_complete = true;
                if queue.pending.len() >= MAX_PENDING {
                    return Err("Reward relayer queue is full".into());
                }
                queue.pending.push(PendingProof {
                    target,
                    proof,
                    source,
                });
                queue.next_target += 1;
                save_queue(&queue_path, &queue)?;
                if queue.pending.len() >= RELEASE_BATCH_SIZE {
                    flush_pending(&api, &http, &signer, &queue_path, &mut queue).await?;
                }
            }
            flush_pending(&api, &http, &signer, &queue_path, &mut queue).await?;
            if batch_interval > 1 && batch_due {
                queue.next_batch_at = queue.next_target.saturating_add(batch_interval - 1);
                save_queue(&queue_path, &queue)?;
                println!(
                    "validator_relay_batch_scheduled=true next_batch_at={}",
                    queue.next_batch_at
                );
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            let message = error_chain(error.as_ref());
            // A runtime upgrade between building and submitting: the transaction was encoded for
            // the old runtime (extensions, spec version). The updater task follows the upgrade;
            // wait for it and build again.
            let spec_now = spec_version(&http).await.ok();
            if spec_now.is_some() && spec_now != Some(u64::from(spec_at_start)) {
                eprintln!(
                    "validator_relay_runtime_upgrade_retry=true from={spec_at_start} to={} error={error}",
                    spec_now.unwrap_or_default()
                );
                tokio::time::sleep(std::time::Duration::from_secs(6)).await;
                continue;
            }
            if should_retry(&message) {
                eprintln!(
                    "validator_relay_nonce_retry=true endpoint={} error={error}",
                    urls[active]
                );
                tokio::time::sleep(std::time::Duration::from_secs(6)).await;
                continue;
            }
            let failover = urls.len() > 1 && should_failover(&message);
            eprintln!(
                "validator_relay_{}_error=true endpoint={} error={error}",
                if failover { "rpc" } else { "fatal" },
                urls[active]
            );
            if !failover {
                return Err(error);
            }
            active = (active + 1) % urls.len();
            let (new_api, new_http) = connect(&urls[active]).await?;
            api = new_api;
            http = new_http;
            descendant_cache = DescendantCache::default();
            println!(
                "validator_relay_rpc_connected=true endpoint={}",
                urls[active]
            );
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            continue;
        }
        if once {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}
