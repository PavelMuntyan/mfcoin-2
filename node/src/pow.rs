use crate::service::FullClient;
use codec::{Decode, Encode};
use jsonrpsee::{
	core::RpcResult,
	proc_macros::rpc,
	types::{
		error::{INTERNAL_ERROR_CODE, INVALID_PARAMS_CODE},
		ErrorObjectOwned,
	},
};
use sc_client_api::AuxStore;
use sc_consensus::JustificationSyncLink;
use sc_consensus_pow::{Error, MiningHandle, PowAlgorithm, PowAux};
use serde_json::{json, Value};
use solochain_template_runtime::{opaque::Block, MILLI_SECS_PER_BLOCK};
use sp_api::ProvideRuntimeApi;
use sp_consensus_pow::TimestampApi;
use sp_blockchain::HeaderBackend;
use sp_core::{Bytes, H256, U256, U512};
use sp_runtime::{generic::BlockId, traits::Header as HeaderT};
use std::collections::HashMap;
use std::sync::{
	atomic::{AtomicBool, Ordering},
	Arc, Mutex,
};
use std::thread::JoinHandle;

type BlockHash = <Block as sp_runtime::traits::Block>::Hash;
type DifficultyReader = Arc<dyn Fn(BlockHash) -> Result<U256, Error<Block>> + Send + Sync>;
type TimestampReader = Arc<dyn Fn(BlockHash) -> Result<u64, Error<Block>> + Send + Sync>;

pub struct MiningLifecycle {
    stop: Arc<AtomicBool>,
    join_handles: Vec<JoinHandle<()>>,
}

impl MiningLifecycle {
    pub fn new(stop: Arc<AtomicBool>, join_handles: Vec<JoinHandle<()>>) -> Self {
        Self { stop, join_handles }
    }
}

impl Drop for MiningLifecycle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for handle in self.join_handles.drain(..) {
            let _ = handle.join();
        }
    }
}

#[derive(Clone)]
pub struct Sha256Algorithm {
    target: U256,
    client: Option<Arc<FullClient>>,
    difficulty_reader: Option<DifficultyReader>,
    timestamp_reader: Option<TimestampReader>,
    window: u32,
    asert: Option<Arc<AsertState>>,
}

impl Default for Sha256Algorithm {
    fn default() -> Self {
        Self {
            target: U256::MAX / 25_000,
            client: None,
            difficulty_reader: None,
            timestamp_reader: None,
            window: 60,
            asert: None,
        }
    }
}

fn missing_aux_target(block_number: u32) -> Option<U256> {
    (block_number == 0).then(|| U256::MAX / 25_000)
}

impl Sha256Algorithm {
    /// `asert_activation` is the first block number that uses the ASERT rule, see
    /// [`asert_activation`]. `None` keeps the 60-block retarget forever.
    pub fn new(client: Arc<FullClient>, asert_activation: Option<u32>) -> Self {
        let mut algorithm = Self::default();
        algorithm.asert = asert_activation.map(|activation| Arc::new(AsertState::new(activation)));
        algorithm.difficulty_reader = Some(Arc::new({
            let client = client.clone();
            move |parent| {
                let header = client
                    .header(parent)
                    .map_err(|error| Error::Other(error.to_string()))?
                    .ok_or(Error::NoBestHeader)?;
                let aux: PowAux<U256> = PowAux::read::<_, Block>(client.as_ref(), &parent)?;
                if aux.difficulty.is_zero() {
                    missing_aux_target(*header.number())
                        .ok_or_else(|| Error::Other("Missing PoW auxiliary difficulty after genesis".to_string()))
                } else {
                    Ok(work_to_target(aux.difficulty))
                }
            }
        }));
        algorithm.timestamp_reader = Some(Arc::new({
            let client = client.clone();
            move |hash| {
                client
                    .runtime_api()
                    .timestamp(hash)
                    .map_err(|error| Error::Other(error.to_string()))
            }
        }));
        algorithm.client = Some(client);
        algorithm
    }

    fn timestamp(&self, hash: BlockHash) -> Result<u64, Error<Block>> {
        let reader = self.timestamp_reader.as_ref().ok_or_else(|| {
            Error::Other("Timestamp reader is not configured".to_string())
        })?;
        reader(hash)
    }
}

impl Sha256Algorithm {
    /// Difficulty of the child of `parent` under ASERT. `number` is the parent's height and is
    /// at least the anchor height.
    fn asert_difficulty(
        &self,
        client: &Arc<FullClient>,
        asert: &AsertState,
        parent: BlockHash,
        number: u32,
    ) -> Result<U256, Error<Block>> {
        let anchor_height = asert.anchor_height();
        let anchor_hash = if number == anchor_height {
            parent
        } else {
            let info = client.info();
            let finalized_anchor = if info.finalized_number >= anchor_height {
                // Below the finalized height the canonical hash is the only one a valid block
                // can descend from; anything else is rejected by the client import anyway.
                client.hash(anchor_height).map_err(|error| Error::Other(error.to_string()))?
            } else {
                None
            };
            match finalized_anchor {
                Some(hash) => hash,
                None => {
                    let mut memo = asert
                        .ancestry
                        .lock()
                        .map_err(|_| Error::Other("ASERT ancestry cache lock is poisoned".to_string()))?;
                    let hash = find_ancestor_at(parent, number, anchor_height, &memo, |hash| {
                        client
                            .header(hash)
                            .map_err(|error| Error::Other(error.to_string()))?
                            .map(|header| *header.parent_hash())
                            .ok_or(Error::NoBestHeader)
                    })?;
                    if memo.len() >= ASERT_ANCESTRY_CACHE {
                        memo.clear();
                    }
                    memo.insert(parent, hash);
                    hash
                }
            }
        };
        let (anchor_target, anchor_ts) = self.asert_anchor(client, asert, anchor_hash)?;
        let parent_ts = if parent == anchor_hash { anchor_ts } else { self.timestamp(parent)? };
        Ok(target_to_work(asert_target(anchor_target, anchor_ts, anchor_height, parent_ts, number)))
    }

    /// Target and timestamp of the anchor block. They are read from the runtime once, when the
    /// first ASERT block is imported on top of the anchor (its state is always present then),
    /// and kept in the node's auxiliary database so that state pruning and restarts do not
    /// matter afterwards.
    fn asert_anchor(
        &self,
        client: &Arc<FullClient>,
        asert: &AsertState,
        anchor_hash: BlockHash,
    ) -> Result<(U256, u64), Error<Block>> {
        let lock_error = || Error::Other("ASERT anchor cache lock is poisoned".to_string());
        if let Some(values) = asert.anchors.lock().map_err(|_| lock_error())?.get(&anchor_hash) {
            return Ok(*values);
        }
        let key = asert_aux_key(&anchor_hash);
        let stored = client
            .get_aux(&key)
            .map_err(|error| Error::Other(error.to_string()))?
            .map(|bytes| {
                <(U256, u64)>::decode(&mut &bytes[..])
                    .map_err(|error| Error::Other(format!("Corrupt ASERT anchor record: {error}")))
            })
            .transpose()?;
        let values = match stored {
            Some(values) => values,
            None => {
                let reader = self.difficulty_reader.as_ref().ok_or_else(|| {
                    Error::Other("Difficulty reader is not configured".to_string())
                })?;
                let values = (reader(anchor_hash)?, self.timestamp(anchor_hash)?);
                client
                    .insert_aux(&[(&key[..], &values.encode()[..])], &[])
                    .map_err(|error| Error::Other(error.to_string()))?;
                values
            }
        };
        asert.anchors.lock().map_err(|_| lock_error())?.insert(anchor_hash, values);
        Ok(values)
    }
}

fn target_to_work(target: U256) -> U256 {
    if target.is_zero() {
        return U256::MAX;
    }
    U256::MAX / target
}

fn work_to_target(work: U256) -> U256 {
    if work.is_zero() {
        return U256::zero();
    }
    U256::MAX / work
}

impl PowAlgorithm<Block> for Sha256Algorithm {
    type Difficulty = U256;

    fn difficulty(&self, parent: BlockHash) -> Result<Self::Difficulty, Error<Block>> {
        if let (Some(client), Some(asert)) = (&self.client, &self.asert) {
            let parent_header = client
                .header(parent)
                .map_err(|error| Error::Other(error.to_string()))?
                .ok_or(Error::NoBestHeader)?;
            let number = *parent_header.number();
            if asert.applies_to_child_of(number) {
                return self.asert_difficulty(client, asert, parent, number);
            }
        }
        let current = match &self.difficulty_reader {
            Some(reader) => reader(parent)?,
            None => self.target,
        };
        let Some(client) = &self.client else {
            return Ok(target_to_work(current));
        };
        let mut ancestor_header = client
            .header(parent)
            .map_err(|error| Error::Other(error.to_string()))?
            .ok_or(Error::NoBestHeader)?;
        let number = *ancestor_header.number();
        if number < self.window || number % self.window != 0 {
            return Ok(target_to_work(current));
        }
        for _ in 0..self.window {
            let ancestor = *ancestor_header.parent_hash();
            ancestor_header = client
                .header(ancestor)
                .map_err(|error| Error::Other(error.to_string()))?
                .ok_or(Error::NoBestHeader)?;
        }
        let elapsed = self
            .timestamp(parent)?
            .saturating_sub(self.timestamp(ancestor_header.hash())?);
        Ok(target_to_work(retarget(current, elapsed, self.window)))
    }

    fn verify(
        &self,
        _parent: &BlockId<Block>,
        pre_hash: &BlockHash,
        _pre_digest: Option<&[u8]>,
        seal: &Vec<u8>,
        difficulty: Self::Difficulty,
    ) -> Result<bool, Error<Block>> {
        let mut payload = pre_hash.as_bytes().to_vec();
        payload.extend_from_slice(seal);
        let hash = sp_crypto_hashing::sha2_256(&payload);
        Ok(U256::from_big_endian(&hash) <= work_to_target(difficulty))
    }
}

fn retarget(current: U256, elapsed: u64, window: u32) -> U256 {
    if elapsed == 0 {
        return current;
    }
    let expected = u64::from(window) * MILLI_SECS_PER_BLOCK;
    let next = current.saturating_mul(U256::from(elapsed)) / U256::from(expected);
    let minimum = current.saturating_mul(U256::from(3)) / U256::from(4);
    let maximum = current.saturating_mul(U256::from(5)) / U256::from(4);
    next.max(minimum).min(maximum)
}

/// Target block interval of the ASERT rule, in milliseconds.
const ASERT_BLOCK_TIME_MS: i128 = 6_000;
/// Every half-life behind schedule doubles the target (halves the difficulty).
const ASERT_HALF_LIFE_MS: i128 = 300_000;
/// Bound on the hash → anchor memo used before the anchor is finalized.
const ASERT_ANCESTRY_CACHE: usize = 4_096;
/// Overrides the activation height on development and local chains only.
pub const DEV_ASERT_ACTIVATION_ENV: &str = "MFC_DEV_ASERT_ACTIVATION";

const MAINNET_GENESIS: &str = "1a468127d7396489006914e0b82cbf7638f0447b044b41e0b64a456e1be2be7e";
const TESTNET2_GENESIS: &str = "fb9eb1e056d815df2090d33f049d1e823430eb7d700cc12eb6949acac470382a";
/// Main Net: first block mined under ASERT (the anchor is the block before it).
/// Owner date 2027-01-11 ~12:00 UTC (6.086 s per block over the 100,000 blocks to block
/// 407,262 on 2026-12-26); re-measure before the release build.
/// This is the only Main Net setting of the ASERT activation.
const MAINNET_ASERT_ACTIVATION_HEIGHT: u32 = 632_700;
const MAINNET_ASERT_ACTIVATION: Option<u32> = Some(MAINNET_ASERT_ACTIVATION_HEIGHT);
/// Testnet 2: block 181,800, about 2026-12-22 10:00 UTC at the measured 6.08 s per block.
const TESTNET2_ASERT_ACTIVATION: Option<u32> = Some(181_800);

pub struct AsertState {
    activation: u32,
    anchors: Mutex<HashMap<BlockHash, (U256, u64)>>,
    ancestry: Mutex<HashMap<BlockHash, BlockHash>>,
}

impl AsertState {
    fn new(activation: u32) -> Self {
        Self { activation, anchors: Mutex::new(HashMap::new()), ancestry: Mutex::new(HashMap::new()) }
    }

    /// The anchor is the last block mined under the old rule.
    fn anchor_height(&self) -> u32 {
        self.activation - 1
    }

    /// Whether the child of the block at `parent_number` is mined under ASERT.
    fn applies_to_child_of(&self, parent_number: u32) -> bool {
        parent_number >= self.anchor_height()
    }
}

fn asert_aux_key(anchor: &BlockHash) -> Vec<u8> {
    let mut key = b"mfc:asert-anchor:".to_vec();
    key.extend_from_slice(anchor.as_bytes());
    key
}

/// ASERT activation height for the chain with `genesis`. Known networks use the compiled-in
/// heights. Development and local chains may set [`DEV_ASERT_ACTIVATION_ENV`]; any other chain
/// keeps the old rule.
pub fn asert_activation(genesis: H256, is_dev_chain: bool) -> Result<Option<u32>, String> {
    asert_activation_with(genesis, is_dev_chain, std::env::var(DEV_ASERT_ACTIVATION_ENV).ok())
}

fn asert_activation_with(
    genesis: H256,
    is_dev_chain: bool,
    override_height: Option<String>,
) -> Result<Option<u32>, String> {
    let genesis_hex: String = genesis.as_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
    let known = match genesis_hex.as_str() {
        MAINNET_GENESIS => Some(MAINNET_ASERT_ACTIVATION),
        TESTNET2_GENESIS => Some(TESTNET2_ASERT_ACTIVATION),
        _ => None,
    };
    match (known, override_height) {
        (Some(_), Some(_)) => Err(format!(
            "{DEV_ASERT_ACTIVATION_ENV} cannot change the activation height of a live network"
        )),
        (Some(height), None) => Ok(height),
        (None, Some(_)) if !is_dev_chain => Err(format!(
            "{DEV_ASERT_ACTIVATION_ENV} is only accepted on development and local chains"
        )),
        (None, Some(value)) => match value.trim().parse::<u32>() {
            Ok(height) if height >= 2 => Ok(Some(height)),
            _ => Err(format!("{DEV_ASERT_ACTIVATION_ENV} must be a block number of at least 2")),
        },
        (None, None) => Ok(None),
    }
}

/// Walks back from `start` (at `start_number`) to its ancestor at `target_number`, stopping
/// early at a block whose ancestor is already in `memo`.
fn find_ancestor_at<H, E, F>(
    start: H,
    start_number: u32,
    target_number: u32,
    memo: &HashMap<H, H>,
    mut parent_of: F,
) -> Result<H, E>
where
    H: Copy + Eq + std::hash::Hash,
    F: FnMut(H) -> Result<H, E>,
{
    let mut cursor = start;
    let mut number = start_number;
    while number > target_number {
        if let Some(found) = memo.get(&cursor) {
            return Ok(*found);
        }
        cursor = parent_of(cursor)?;
        number -= 1;
    }
    Ok(cursor)
}

/// Absolutely scheduled exponential rise target (aserti3-2d with 16 fractional bits).
/// `tools/difficulty-sim/asert_ref.py` is the reference; the two must agree bit for bit.
pub fn asert_target(
    anchor_target: U256,
    anchor_ts: u64,
    anchor_height: u32,
    parent_ts: u64,
    parent_height: u32,
) -> U256 {
    let max_target = U256::MAX / 25_000;
    let blocks = i128::from(parent_height.saturating_sub(anchor_height));
    let num = i128::from(parent_ts) - i128::from(anchor_ts) - ASERT_BLOCK_TIME_MS * blocks;
    let exponent = num * 65_536 / ASERT_HALF_LIFE_MS;
    let shifts = exponent >> 16;
    let frac = (exponent & 0xffff) as u128;
    let poly = 195_766_423_245_049u128 * frac
        + 971_821_376u128 * frac * frac
        + 5_127u128 * frac * frac * frac
        + (1u128 << 47);
    let factor = 65_536u64 + (poly >> 48) as u64;
    let mut next = U512::from(anchor_target) * U512::from(factor);
    if shifts >= 0 {
        // anchor_target × factor < 2^259, and any shift above 252 exceeds the maximum target.
        if shifts > 252 {
            return max_target;
        }
        next <<= shifts as usize;
    } else if shifts <= -512 {
        next = U512::zero();
    } else {
        next >>= (-shifts) as usize;
    }
    next >>= 16;
    if next > U512::from(max_target) {
        return max_target;
    }
    U256::try_from(next).unwrap_or(max_target).max(U256::one())
}

pub fn find_seal_with_stride(
    pre_hash: &BlockHash,
    difficulty: U256,
    nonce: &mut u64,
    stride: u64,
) -> Option<Vec<u8>> {
    const BATCH_SIZE: usize = 65_536;

    let target = work_to_target(difficulty);
    let stride = stride.max(1);
    let mut payload = [0u8; 40];
    payload[..32].copy_from_slice(pre_hash.as_bytes());
    for _ in 0..BATCH_SIZE {
        let seal = nonce.to_le_bytes();
        *nonce = nonce.wrapping_add(stride);
        payload[32..].copy_from_slice(&seal);
        let hash = sp_crypto_hashing::sha2_256(&payload);
        if U256::from_big_endian(&hash) <= target {
            return Some(seal.to_vec());
        }
    }
    None
}

pub struct PowRpc<L, R>
where
	L: JustificationSyncLink<Block>,
{
	worker: Arc<Mutex<Option<MiningHandle<Block, Sha256Algorithm, L, R>>>>,
	client: Arc<FullClient>,
}

impl<L, R> PowRpc<L, R>
where
	L: JustificationSyncLink<Block>,
{
	pub fn new(worker: Arc<Mutex<Option<MiningHandle<Block, Sha256Algorithm, L, R>>>>, client: Arc<FullClient>) -> Self {
		Self { worker, client }
	}

	fn mining_handle(&self) -> RpcResult<Option<MiningHandle<Block, Sha256Algorithm, L, R>>> {
		let worker = self.worker.lock().map_err(|_| {
			ErrorObjectOwned::owned(INTERNAL_ERROR_CODE, "PoW worker lock is poisoned", None::<()>)
		})?;
		Ok(worker.clone())
	}
}

/// L-05: whether to serve `mfc_powWork` / `mfc_submitPowSeal`. Allowed when the operator
/// asks for it, or when every RPC listener is a loopback address (the setup of a mining
/// node with a local pool or GPU miner). `None` means the default localhost listener.
pub fn pow_rpc_allowed(enable_pow_rpc: bool, rpc_listen: Option<&[std::net::SocketAddr]>) -> bool {
	enable_pow_rpc || rpc_listen.map_or(true, |addrs| addrs.iter().all(|addr| addr.ip().is_loopback()))
}

#[rpc(server, namespace = "mfc")]
pub trait PowMining {
	#[method(name = "powWork")]
	fn pow_work(&self) -> RpcResult<Option<Value>>;

	#[method(name = "submitPowSeal", blocking)]
	fn submit_pow_seal(&self, best_hash: H256, seal: String) -> RpcResult<bool>;
}

impl<L, R> PowMiningServer for PowRpc<L, R>
where
	L: JustificationSyncLink<Block> + 'static,
	R: Send + Sync + 'static,
{
	fn pow_work(&self) -> RpcResult<Option<Value>> {
		let Some(worker) = self.mining_handle()? else {
			return Ok(None);
		};
		let Some(metadata) = worker.metadata() else {
			return Ok(None);
		};
		let target = H256::from(work_to_target(metadata.difficulty).to_big_endian());
		let timestamp = self.client.runtime_api().timestamp(metadata.best_hash).map_err(|error| {
			ErrorObjectOwned::owned(INTERNAL_ERROR_CODE, error.to_string(), None::<()>)
		})?;
		Ok(Some(json!({
			"bestHash": metadata.best_hash,
			"preHash": metadata.pre_hash,
			"difficulty": metadata.difficulty.to_string(),
			"target": target,
			"notBefore": timestamp + MILLI_SECS_PER_BLOCK,
		})))
	}

	fn submit_pow_seal(&self, best_hash: H256, seal: String) -> RpcResult<bool> {
		let Some(worker) = self.mining_handle()? else {
			return Ok(false);
		};
		if worker.best_hash() != Some(best_hash) {
			return Ok(false);
		}
		let seal: Bytes = seal.parse().map_err(|error| {
			ErrorObjectOwned::owned(INVALID_PARAMS_CODE, format!("Invalid PoW seal hex: {error}"), None::<()>)
		})?;
		if seal.0.len() != 8 {
			return Err(ErrorObjectOwned::owned(
				INVALID_PARAMS_CODE,
				"PoW seal must contain exactly eight bytes",
				None::<()>,
			));
		}
		Ok(futures::executor::block_on(worker.submit(seal.0)))
	}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_seal(pre_hash: &BlockHash, difficulty: U256, nonce: &mut u64, stride: u64) -> Vec<u8> {
        loop {
            if let Some(seal) = find_seal_with_stride(pre_hash, difficulty, nonce, stride) {
                return seal;
            }
        }
    }

    #[test]
    fn pow_rpc_only_on_loopback_or_explicit_flag() {
        let local: std::net::SocketAddr = "127.0.0.1:9944".parse().unwrap();
        let local6: std::net::SocketAddr = "[::1]:9944".parse().unwrap();
        let public: std::net::SocketAddr = "0.0.0.0:9944".parse().unwrap();
        assert!(pow_rpc_allowed(false, None));
        assert!(pow_rpc_allowed(false, Some(&[local, local6])));
        assert!(!pow_rpc_allowed(false, Some(&[public])));
        assert!(!pow_rpc_allowed(false, Some(&[local, public])));
        assert!(pow_rpc_allowed(true, Some(&[public])));
    }

    #[test]
    fn accepts_seal_when_target_is_maximum() {
        let algorithm = Sha256Algorithm { target: U256::MAX, ..Default::default() };
        let parent = BlockId::Hash(Default::default());
        let pre_hash = Default::default();
        assert!(algorithm
            .verify(&parent, &pre_hash, None, &vec![0], target_to_work(U256::MAX))
            .unwrap());
    }

    #[test]
    fn rejects_seal_when_work_is_zero() {
        let algorithm = Sha256Algorithm::default();
        let parent = BlockId::Hash(Default::default());
        let pre_hash = Default::default();
        assert!(!algorithm
            .verify(&parent, &pre_hash, None, &vec![0], U256::from(0))
            .unwrap());
    }

    #[test]
    fn finds_valid_seal() {
        let pre_hash = Default::default();
        let difficulty = target_to_work(U256::MAX / 25_000);
        let seal = find_seal(&pre_hash, difficulty, &mut 0, 1);
        let algorithm = Sha256Algorithm::default();
        let parent = BlockId::Hash(Default::default());
        assert!(algorithm
            .verify(&parent, &pre_hash, None, &seal, difficulty)
            .unwrap());
    }

    #[test]
    fn difficulty_returns_work_for_the_consensus_engine() {
        let algorithm = Sha256Algorithm::default();
        let work = algorithm.difficulty(Default::default()).unwrap();
        assert_eq!(work, target_to_work(U256::MAX / 25_000));
        assert!(work_to_target(work) > U256::zero());
    }

    #[test]
    fn missing_aux_is_allowed_only_at_genesis() {
        assert_eq!(missing_aux_target(0), Some(U256::MAX / 25_000));
        assert_eq!(missing_aux_target(1), None);
        assert_eq!(missing_aux_target(60), None);
    }

    #[test]
    fn harder_targets_contribute_more_work_to_fork_choice() {
        let easy_target = U256::from(1_000);
        let hard_target = U256::from(500);
        assert!(target_to_work(hard_target) > target_to_work(easy_target));

        let easy_chain_work = target_to_work(easy_target).saturating_mul(U256::from(2));
        let hard_chain_work = target_to_work(hard_target).saturating_mul(U256::from(2));
        assert!(hard_chain_work > easy_chain_work);
    }

    #[test]
    fn retargets_towards_the_runtime_block_interval() {
        // fe62999 rule: target × elapsed / 360 s, clamped to 0.75–1.25 of the current target.
        assert_eq!(retarget(U256::from(1_000), 360_000, 60), U256::from(1_000));
        assert_eq!(retarget(U256::from(1_000), 396_000, 60), U256::from(1_100));
        assert_eq!(retarget(U256::from(1_000), 324_000, 60), U256::from(900));
        assert_eq!(retarget(U256::from(1_000), 150_000, 60), U256::from(750));
        assert_eq!(retarget(U256::from(1_000), 1, 60), U256::from(750));
        assert_eq!(retarget(U256::from(1_000), 480_000, 60), U256::from(1_250));
        assert_eq!(retarget(U256::from(1_000), 36_000_000, 60), U256::from(1_250));
        assert_eq!(retarget(U256::from(1_000), 0, 60), U256::from(1_000));
    }

    #[test]
    fn retarget_recovers_after_a_hashrate_shock() {
        let expected = 60u64 * MILLI_SECS_PER_BLOCK;
        let mut target = U256::from(50);
        for _ in 0..60 {
            target = retarget(target, expected * 100, 60);
        }
        assert!(target > U256::from(50));
    }

    #[test]
    fn retarget_converges_with_constant_hashrate() {
        let window = 60;
        let expected = u64::from(window) * MILLI_SECS_PER_BLOCK;
        let target_block_interval = 1_000_000u64;
        let mut target = U256::from(1_000);

        for _ in 0..500 {
            let elapsed = target_block_interval.saturating_mul(expected) / target.as_u64();
            target = retarget(target, elapsed, window);
        }

        assert!(target > U256::from(990_000));
        assert!(target < U256::from(1_010_000));
    }

    fn parse_target(hex: &str) -> U256 {
        U256::from_str_radix(hex, 16).unwrap()
    }

    #[test]
    fn asert_block_time_matches_the_runtime() {
        assert_eq!(ASERT_BLOCK_TIME_MS, i128::from(MILLI_SECS_PER_BLOCK));
    }

    #[test]
    fn asert_matches_the_reference_vectors() {
        let vectors = include_str!("../../tools/difficulty-sim/asert_vectors.txt");
        let mut count = 0;
        for line in vectors.lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(fields.len(), 6, "{line}");
            let got = asert_target(
                parse_target(fields[0]),
                fields[1].parse().unwrap(),
                fields[2].parse().unwrap(),
                fields[3].parse().unwrap(),
                fields[4].parse().unwrap(),
            );
            assert_eq!(got, parse_target(fields[5]), "{line}");
            count += 1;
        }
        assert!(count > 1_000);
    }

    #[test]
    fn asert_halves_and_doubles_per_half_life() {
        let anchor = U256::MAX / 1_000_000;
        let (ts, h) = (1_000_000u64, 100u32);
        assert_eq!(asert_target(anchor, ts, h, ts + 6_000 * 50, h + 50), anchor);
        assert_eq!(asert_target(anchor, ts, h, ts + 300_000, h), anchor * 2);
        assert_eq!(asert_target(anchor, ts, h, ts + 6_000 * 50 - 300_000, h + 50), anchor / 2);
        assert_eq!(asert_target(U256::MAX / 25_000, ts, h, u64::MAX, h), U256::MAX / 25_000);
        assert_eq!(asert_target(U256::one(), u64::MAX, h, 0, u32::MAX), U256::one());
    }

    #[test]
    fn asert_activation_is_per_network() {
        let mainnet = H256::from_slice(&parse_target(MAINNET_GENESIS).to_big_endian());
        let testnet2 = H256::from_slice(&parse_target(TESTNET2_GENESIS).to_big_endian());
        let other = H256::repeat_byte(7);
        assert_eq!(asert_activation_with(mainnet, false, None), Ok(MAINNET_ASERT_ACTIVATION));
        assert_eq!(asert_activation_with(testnet2, false, None), Ok(TESTNET2_ASERT_ACTIVATION));
        assert_eq!(MAINNET_ASERT_ACTIVATION, Some(MAINNET_ASERT_ACTIVATION_HEIGHT));
        assert_eq!(TESTNET2_ASERT_ACTIVATION, Some(181_800));
        assert!(asert_activation_with(mainnet, true, Some("10".into())).is_err());
        assert!(asert_activation_with(testnet2, true, Some("10".into())).is_err());
        assert_eq!(asert_activation_with(other, false, None), Ok(None));
        assert!(asert_activation_with(other, false, Some("10".into())).is_err());
        assert_eq!(asert_activation_with(other, true, Some(" 10 ".into())), Ok(Some(10)));
        assert!(asert_activation_with(other, true, Some("1".into())).is_err());
        assert!(asert_activation_with(other, true, Some("soon".into())).is_err());
    }

    #[test]
    fn mainnet_activation_is_in_the_future_and_apart_from_testnet2() {
        // Main Net was at block 398,786 on 2026-12-26; an activation at or below a mined block
        // would switch rules retroactively on resync. Two weeks at 6 s are about 200,000 blocks.
        assert!(MAINNET_ASERT_ACTIVATION_HEIGHT > 398_786 + 100_000);
        assert_ne!(MAINNET_GENESIS, TESTNET2_GENESIS);
        // Testnet 2 is untouched by the Main Net setting.
        let testnet2 = H256::from_slice(&parse_target(TESTNET2_GENESIS).to_big_endian());
        assert_eq!(asert_activation_with(testnet2, false, None), Ok(Some(181_800)));
        assert_eq!(asert_activation_with(testnet2, true, None), Ok(Some(181_800)));
    }

    #[test]
    fn mainnet_activation_boundary() {
        let state = AsertState::new(MAINNET_ASERT_ACTIVATION_HEIGHT);
        let activation = MAINNET_ASERT_ACTIVATION_HEIGHT;
        assert_eq!(state.anchor_height(), activation - 1);
        // Blocks up to and including the anchor keep the 60-block retarget.
        for parent in [0, 1, 60, 398_786, activation - 61, activation - 3, activation - 2] {
            assert!(!state.applies_to_child_of(parent), "parent {parent}");
        }
        // The activation block (child of the anchor) and everything after use ASERT.
        for parent in [activation - 1, activation, activation + 59, activation + 60, u32::MAX] {
            assert!(state.applies_to_child_of(parent), "parent {parent}");
        }
        // Same boundary shape as Testnet 2.
        let testnet2 = AsertState::new(181_800);
        assert!(!testnet2.applies_to_child_of(181_798));
        assert!(testnet2.applies_to_child_of(181_799));
    }

    #[test]
    fn asert_reference_vectors_hold_at_testnet2_and_mainnet_anchors() {
        // The rule depends on heights only through parent - anchor, so every reference vector
        // must give the same target when moved to the Testnet 2 anchor (181,799) or the Main Net
        // anchor: Main Net runs exactly the code that has been live on Testnet 2.
        let vectors = include_str!("../../tools/difficulty-sim/asert_vectors.txt");
        let anchors = [TESTNET2_ASERT_ACTIVATION.unwrap() - 1, MAINNET_ASERT_ACTIVATION_HEIGHT - 1];
        let mut count = 0;
        for line in vectors.lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let anchor_height: u32 = fields[2].parse().unwrap();
            let parent_height: u32 = fields[4].parse().unwrap();
            let expected = parse_target(fields[5]);
            for anchor in anchors {
                let Some(parent) = anchor.checked_add(parent_height - anchor_height) else { continue };
                let got = asert_target(
                    parse_target(fields[0]),
                    fields[1].parse().unwrap(),
                    anchor,
                    fields[3].parse().unwrap(),
                    parent,
                );
                assert_eq!(got, expected, "anchor {anchor}: {line}");
            }
            count += 1;
        }
        assert!(count > 1_000);
    }

    #[test]
    fn finds_the_anchor_on_its_own_branch() {
        // Block 10+n is at height n. After block 15 the chain forks: 16 (height 6) and 20..25 (heights 6..11).
        let parent_of = |hash: u32| -> Result<u32, ()> {
            Ok(match hash {
                11..=15 => hash - 1,
                16 => 15,
                21..=25 => hash - 1,
                20 => 15,
                _ => return Err(()),
            })
        };
        let empty = HashMap::new();
        assert_eq!(find_ancestor_at(16u32, 6, 3, &empty, parent_of), Ok(13));
        assert_eq!(find_ancestor_at(25u32, 11, 3, &empty, parent_of), Ok(13));
        assert_eq!(find_ancestor_at(25u32, 11, 7, &empty, parent_of), Ok(21));
        assert_eq!(find_ancestor_at(13u32, 3, 3, &empty, parent_of), Ok(13));

        let mut memo = HashMap::new();
        memo.insert(24u32, 99u32);
        let mut steps = 0;
        let found = find_ancestor_at(25u32, 11, 3, &memo, |hash| {
            steps += 1;
            parent_of(hash)
        });
        assert_eq!((found, steps), (Ok(99), 1));
    }

    #[test]
    fn mining_strides_do_not_start_with_duplicate_nonces() {
        let difficulty = target_to_work(U256::MAX / 25_000);
        let even = find_seal(&Default::default(), difficulty, &mut 0, 2);
        let odd = find_seal(&Default::default(), difficulty, &mut 1, 2);
        assert_ne!(even, odd);
        assert_eq!(even.len(), 8);
        assert_eq!(odd.len(), 8);
    }

    #[test]
    fn mining_batches_resume_after_the_last_scanned_nonce() {
        let mut nonce = 7;
        assert_eq!(find_seal_with_stride(&Default::default(), U256::zero(), &mut nonce, 3), None);
        assert_eq!(nonce, 7 + 65_536 * 3);
    }
}
