//! A collection of node-specific RPC methods.
//! Substrate provides the `sc-rpc` crate, which defines the core RPC layer
//! used by Substrate nodes. This file extends those RPC definitions with
//! capabilities that are specific to this project's runtime configuration.

#![warn(missing_docs)]

use std::sync::Arc;

use crate::pow::PowRpc;
use jsonrpsee::{
	core::RpcResult,
	proc_macros::rpc,
	types::{
		error::{INTERNAL_ERROR_CODE, INVALID_PARAMS_CODE},
		ErrorObjectOwned,
	},
	RpcModule,
};
use pallet_freeland_records::{
	FreelandApi as FreelandRuntimeApi, FreelandBlockInfo, FreelandRecord, IssuerChange,
	RecordAction, RecordKind, RegistryProof,
};
use pallet_mfc_rewards::{
	MfcRewardsApi as MfcRewardsRuntimeApi, RewardExpirationTotals, RewardObligation, RewardTotals,
};
use sc_client_api::BlockBackend;
use sc_consensus::JustificationSyncLink;
use sc_transaction_pool_api::TransactionPool;
use serde_json::{json, Value};
use solochain_template_runtime::{opaque::Block, AccountId, Balance, Nonce};
use sp_api::ProvideRuntimeApi;
use sp_block_builder::BlockBuilder;
use sp_blockchain::{Error as BlockChainError, HeaderBackend, HeaderMetadata};
use sp_consensus_grandpa::GrandpaApi;
use sp_core::H256;

/// Full client dependencies.
pub struct FullDeps<C, P: ?Sized, L>
where
	L: JustificationSyncLink<Block>,
{
	/// The client instance to use.
	pub client: Arc<C>,
	/// Transaction pool instance.
	pub pool: Arc<P>,
	/// External PoW mining handle when mining RPC is explicitly enabled.
	pub pow: Option<PowRpc<L>>,
}

/// Read-only Freeland registry queries.
pub struct FreelandRpc<C> {
	client: Arc<C>,
}

impl<C> FreelandRpc<C> {
	/// Create a Freeland RPC handler.
	pub fn new(client: Arc<C>) -> Self {
		Self { client }
	}
}

#[rpc(server, namespace = "freeland")]
pub trait Freeland {
	/// Return the latest Freeland block informer at an optional block hash.
	#[method(name = "latestBlockInfo")]
	fn latest_block_info(&self, at: Option<H256>) -> RpcResult<Option<Value>>;

	/// Return the latest record for a kind and subject commitment.
	#[method(name = "latestRecord")]
	fn latest_record(
		&self,
		kind: String,
		subject_commitment: H256,
		at: Option<H256>,
	) -> RpcResult<Option<Value>>;

	/// Return a sparse Merkle proof for a registry subject.
	#[method(name = "registryProof")]
	fn registry_proof(
		&self,
		kind: String,
		subject_commitment: H256,
		at: Option<H256>,
	) -> RpcResult<RegistryProof>;

	/// Return Freeland records submitted in a block with their extrinsic indexes.
	#[method(name = "blockRecords")]
	fn block_records(&self, at: Option<H256>) -> RpcResult<Vec<Value>>;

	/// Return a bounded page of records from a block.
	#[method(name = "blockRecordsPage")]
	fn block_records_page(
		&self,
		offset: u32,
		limit: u32,
		at: Option<H256>,
	) -> RpcResult<Vec<Value>>;

	/// Return the total number of Freeland records in the current state.
	#[method(name = "totalRecords")]
	fn total_records(&self, at: Option<H256>) -> RpcResult<u64>;

	/// Return issuer changes waiting for their timelock to expire.
	#[method(name = "pendingIssuerChanges")]
	fn pending_issuer_changes(&self, at: Option<H256>) -> RpcResult<Vec<Value>>;
}

impl<C> FreelandServer for FreelandRpc<C>
where
	C: ProvideRuntimeApi<Block> + HeaderBackend<Block> + Send + Sync + 'static,
	C::Api: FreelandRuntimeApi<Block, AccountId>,
{
	fn latest_block_info(&self, at: Option<H256>) -> RpcResult<Option<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let info = self
			.client
			.runtime_api()
			.latest_block_info(at)
			.map_err(runtime_error)?;
		Ok(info.map(block_info_json))
	}

	fn latest_record(
		&self,
		kind: String,
		subject_commitment: H256,
		at: Option<H256>,
	) -> RpcResult<Option<Value>> {
		let kind = parse_record_kind(&kind)?;
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let record = self
			.client
			.runtime_api()
			.latest_record(at, kind, subject_commitment)
			.map_err(runtime_error)?;
		Ok(record.map(record_json))
	}

	fn registry_proof(
		&self,
		kind: String,
		subject_commitment: H256,
		at: Option<H256>,
	) -> RpcResult<RegistryProof> {
		let kind = parse_record_kind(&kind)?;
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		self.client
			.runtime_api()
			.registry_proof(at, kind, subject_commitment)
			.map_err(runtime_error)
	}

	fn block_records(&self, at: Option<H256>) -> RpcResult<Vec<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let records = self
			.client
			.runtime_api()
			.block_records(at)
			.map_err(runtime_error)?;
		Ok(records
			.into_iter()
			.map(|(extrinsic_index, record)| {
				let mut value = record_json(record);
				value["extrinsicIndex"] = extrinsic_index.into();
				value
			})
			.collect())
	}

	fn block_records_page(
		&self,
		offset: u32,
		limit: u32,
		at: Option<H256>,
	) -> RpcResult<Vec<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let records = self
			.client
			.runtime_api()
			.block_records_page(at, offset, limit)
			.map_err(runtime_error)?;
		Ok(records
			.into_iter()
			.map(|(extrinsic_index, record)| {
				let mut value = record_json(record);
				value["extrinsicIndex"] = extrinsic_index.into();
				value
			})
			.collect())
	}

	fn total_records(&self, at: Option<H256>) -> RpcResult<u64> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		self.client
			.runtime_api()
			.total_records(at)
			.map_err(runtime_error)
	}

	fn pending_issuer_changes(&self, at: Option<H256>) -> RpcResult<Vec<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let changes = self
			.client
			.runtime_api()
			.pending_issuer_changes(at)
			.map_err(runtime_error)?;
		Ok(changes
			.into_iter()
			.map(|(proposal_id, change)| {
				let IssuerChange {
					kind,
					issuer,
					allowed,
					execute_at,
				} = change;
				json!({
					"proposalId": proposal_id,
					"kind": kind_name(kind),
					"issuer": issuer,
					"allowed": allowed,
					"executeAt": execute_at,
				})
			})
			.collect())
	}
}

/// Read-only native reward accounting.
pub struct MfcRewardsRpc<C> {
	client: Arc<C>,
}

impl<C> MfcRewardsRpc<C> {
	fn new(client: Arc<C>) -> Self {
		Self { client }
	}
}

#[rpc(server, namespace = "mfc")]
pub trait MfcRewards {
	/// Return native scheduled, minted and accrued balances at an optional block hash.
	#[method(name = "rewardTotals")]
	fn reward_totals(&self, at: Option<H256>) -> RpcResult<Value>;

    /// Return the capped validator compensation schedule and remaining debt.
    #[method(name = "validatorCompensation")]
    fn validator_compensation(&self, at: Option<H256>) -> RpcResult<Value>;

	/// Return the reward obligation for a specific block height.
	#[method(name = "rewardObligation")]
	fn reward_obligation(&self, block: u32, at: Option<H256>) -> RpcResult<Option<Value>>;

	/// Return a validator obligation and its release status.
	#[method(name = "validatorReward")]
	fn validator_reward(&self, block: u32, at: Option<H256>) -> RpcResult<Option<Value>>;

	/// Return an unclaimed validator credit.
	#[method(name = "validatorCredit")]
    fn validator_credit(
        &self,
        block: u32,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<Option<String>>;

	/// Return the next payout-registration nonce for a validator.
	#[method(name = "validatorPayoutNonce")]
    fn validator_payout_nonce(
        &self,
        set_id: u64,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<String>;

	/// Return a registered validator payout account.
	#[method(name = "validatorPayout")]
    fn validator_payout(
        &self,
        set_id: u64,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<Option<AccountId>>;

	/// Verify GRANDPA justification and return the actual precommit signers for a block.
	#[method(name = "validatorEvidence")]
	fn validator_evidence(&self, block_hash: H256) -> RpcResult<Value>;
}

impl<C> MfcRewardsServer for MfcRewardsRpc<C>
where
	C: ProvideRuntimeApi<Block>
		+ HeaderBackend<Block>
		+ BlockBackend<Block>
		+ Send
		+ Sync
		+ 'static,
	C::Api: MfcRewardsRuntimeApi<Block, AccountId, Balance>,
	C::Api: sp_consensus_grandpa::GrandpaApi<Block>,
{
	fn reward_totals(&self, at: Option<H256>) -> RpcResult<Value> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let totals: RewardTotals<Balance> = self
			.client
			.runtime_api()
			.reward_totals(at)
			.map_err(runtime_error)?;
		let expiration: RewardExpirationTotals<Balance> = self
			.client
			.runtime_api()
			.reward_expiration_totals(at)
			.unwrap_or_default();
		Ok(json!({
			"scheduled": totals.scheduled.to_string(),
			"minted": totals.minted.to_string(),
			"validatorAccrued": totals.validator_accrued.to_string(),
			"validatorPaid": totals.validator_paid.to_string(),
			"validatorCredit": totals.validator_credit.to_string(),
			"validatorExpired": expiration.validator_expired.to_string(),
			"legacyValidatorUnissued": expiration.legacy_validator_unissued.to_string(),
			"powPaid": totals.pow_paid.to_string(),
			"treasuryPaid": totals.treasury_paid.to_string(),
		}))
	}

    fn validator_compensation(&self, at: Option<H256>) -> RpcResult<Value> {
        let at = at.unwrap_or_else(|| self.client.info().best_hash);
        let status = self
            .client
            .runtime_api()
            .validator_compensation_status(at)
            .map_err(runtime_error)?;
        Ok(json!({
            "cap": status.cap.to_string(),
            "trancheAmount": status.tranche_amount.to_string(),
            "interval": status.interval,
            "tranchesPaid": status.tranches_paid,
            "paid": status.paid.to_string(),
            "remainingDebt": status.remaining_debt.to_string(),
            "nextBlock": status.next_block,
            "stopped": status.stopped,
        }))
    }

	fn reward_obligation(&self, block: u32, at: Option<H256>) -> RpcResult<Option<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let reward = self
			.client
			.runtime_api()
			.reward_obligation(at, block)
			.map_err(runtime_error)?;
		Ok(reward.map(|reward| {
			let RewardObligation {
				pow_payout,
				pow_amount,
				treasury_amount,
				validator_amount,
			} = reward;
			json!({
				"powPayout": pow_payout,
				"powAmount": pow_amount.to_string(),
				"treasuryAmount": treasury_amount.to_string(),
				"validatorAmount": validator_amount.to_string(),
			})
		}))
	}

	fn validator_reward(&self, block: u32, at: Option<H256>) -> RpcResult<Option<Value>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		let obligation = self
			.client
			.runtime_api()
			.validator_obligation(at, block)
			.map_err(runtime_error)?;
		let release = self
			.client
			.runtime_api()
			.validator_release(at, block)
			.map_err(runtime_error)?;
		Ok(obligation.map(|obligation| {
			json!({
				"amount": obligation.amount.to_string(),
				"setId": obligation.set_id,
				"released": release.map(|release| json!({
					"round": release.round,
					"setId": release.set_id,
					"signers": release.signers,
					"paid": release.paid.to_string(),
					"credited": release.credited.to_string(),
					"treasuryRemainder": release.treasury_remainder.to_string(),
				})),
			})
		}))
	}

    fn validator_credit(
        &self,
        block: u32,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<Option<String>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		self.client
			.runtime_api()
			.validator_credit(at, block, authority_id(authority))
			.map(|credit| credit.map(|amount| amount.to_string()))
			.map_err(runtime_error)
	}

    fn validator_payout_nonce(
        &self,
        set_id: u64,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<String> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		self.client
			.runtime_api()
			.validator_payout_nonce(at, set_id, authority_id(authority))
			.map(|nonce| nonce.to_string())
			.map_err(runtime_error)
	}

    fn validator_payout(
        &self,
        set_id: u64,
        authority: H256,
        at: Option<H256>,
    ) -> RpcResult<Option<AccountId>> {
		let at = at.unwrap_or_else(|| self.client.info().best_hash);
		self.client
			.runtime_api()
			.validator_payout(at, set_id, authority_id(authority))
			.map_err(runtime_error)
	}

	fn validator_evidence(&self, block_hash: H256) -> RpcResult<Value> {
		let signed_block = self
			.client
			.block(block_hash)
			.map_err(runtime_error)?
			.ok_or_else(|| runtime_error(format!("Block not found: {block_hash}")))?;
		let authorities = self
			.client
			.runtime_api()
			.grandpa_authorities(block_hash)
			.map_err(runtime_error)?;
		let set_id = self
			.client
			.runtime_api()
			.current_set_id(block_hash)
			.map_err(runtime_error)?;
		let evidence =
			crate::grandpa_evidence::verify_signed_block(signed_block, &authorities, set_id)
				.map_err(runtime_error)?;
		Ok(json!({
			"blockHash": evidence.block_hash,
			"blockNumber": evidence.block_number,
			"round": evidence.round,
			"precommitAuthorities": evidence.precommit_authorities,
			"precommitCount": evidence.precommit_authorities.len(),
			"verified": true,
		}))
	}
}

fn authority_id(authority: H256) -> sp_consensus_grandpa::AuthorityId {
	sp_core::ed25519::Public::from_raw(authority.0).into()
}

fn runtime_error(error: impl std::fmt::Display) -> ErrorObjectOwned {
	ErrorObjectOwned::owned(INTERNAL_ERROR_CODE, error.to_string(), None::<()>)
}

fn parse_record_kind(value: &str) -> RpcResult<RecordKind> {
	match value.to_ascii_lowercase().as_str() {
		"passport" => Ok(RecordKind::Passport),
		"citizen" => Ok(RecordKind::Citizen),
		"election" => Ok(RecordKind::Election),
		"document" => Ok(RecordKind::Document),
		"revocation" => Ok(RecordKind::Revocation),
		_ => Err(ErrorObjectOwned::owned(
			INVALID_PARAMS_CODE,
			format!("Unknown Freeland record kind: {value}"),
			None::<()>,
		)),
	}
}

fn kind_name(kind: RecordKind) -> &'static str {
	match kind {
		RecordKind::Passport => "passport",
		RecordKind::Citizen => "citizen",
		RecordKind::Election => "election",
		RecordKind::Document => "document",
		RecordKind::Revocation => "revocation",
	}
}

fn action_name(action: RecordAction) -> &'static str {
	match action {
		RecordAction::Issue => "issue",
		RecordAction::Renew => "renew",
		RecordAction::Revoke => "revoke",
		RecordAction::Update => "update",
		RecordAction::Open => "open",
		RecordAction::Commit => "commit",
		RecordAction::Reveal => "reveal",
		RecordAction::Close => "close",
	}
}

fn block_info_json(info: FreelandBlockInfo) -> Value {
	json!({
		"version": info.version,
		"previousInfoRoot": info.previous_info_root,
		"recordsRoot": info.records_root,
		"registryRoot": info.registry_root,
		"governanceRoot": info.governance_root,
		"recordsCount": info.records_count,
		"epoch": info.epoch,
		"validatorSetHash": info.validator_set_hash,
		"infoRoot": info.root(),
	})
}

fn record_json(record: FreelandRecord<AccountId>) -> Value {
	json!({
		"recordId": record.id(),
		"version": record.version,
		"kind": kind_name(record.kind),
		"action": action_name(record.action),
		"subjectCommitment": record.subject_commitment,
		"payloadHash": record.payload_hash,
		"issuer": record.issuer,
		"nonce": record.nonce,
		"evidenceHash": record.evidence_hash,
	})
}

/// Instantiate all full RPC extensions.
pub fn create_full<C, P, L>(
	deps: FullDeps<C, P, L>,
) -> Result<RpcModule<()>, Box<dyn std::error::Error + Send + Sync>>
where
	C: ProvideRuntimeApi<Block>,
	C: HeaderBackend<Block>
		+ HeaderMetadata<Block, Error = BlockChainError>
		+ BlockBackend<Block>
		+ 'static,
	C: Send + Sync + 'static,
	C::Api: substrate_frame_rpc_system::AccountNonceApi<Block, AccountId, Nonce>,
	C::Api: pallet_transaction_payment_rpc::TransactionPaymentRuntimeApi<Block, Balance>,
	C::Api: BlockBuilder<Block>,
	C::Api: FreelandRuntimeApi<Block, AccountId>,
	C::Api: MfcRewardsRuntimeApi<Block, AccountId, Balance>,
	C::Api: sp_consensus_grandpa::GrandpaApi<Block>,
	P: TransactionPool + 'static + ?Sized,
	L: JustificationSyncLink<Block> + 'static,
{
	use crate::pow::PowMiningServer;
	use pallet_transaction_payment_rpc::{TransactionPayment, TransactionPaymentApiServer};
	use substrate_frame_rpc_system::{System, SystemApiServer};

	let mut module = RpcModule::new(());
	let FullDeps { client, pool, pow } = deps;

	module.merge(System::new(client.clone(), pool).into_rpc())?;
	module.merge(TransactionPayment::new(client.clone()).into_rpc())?;
	module.merge(FreelandRpc::new(client.clone()).into_rpc())?;
	module.merge(MfcRewardsRpc::new(client).into_rpc())?;
	if let Some(pow) = pow {
		module.merge(pow.into_rpc())?;
	}

	Ok(module)
}
