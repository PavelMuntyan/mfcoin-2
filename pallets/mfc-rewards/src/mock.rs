use crate as pallet_mfc_rewards;
use frame_support::{
	derive_impl,
	traits::{ConstU32, ConstU64, VariantCountOf},
};
use sp_core::{crypto::AccountId32, Void};
use sp_keyring::Ed25519Keyring;
use sp_runtime::BuildStorage;

type Block = frame_system::mocking::MockBlock<Test>;

frame_support::parameter_types! {
	/// Per-test (thread-local) so the audit I-02 tests can raise it.
	pub static ExistentialDeposit: u64 = 1;
}

#[frame_support::runtime]
mod runtime {
	#[runtime::runtime]
	#[runtime::derive(
		RuntimeCall,
		RuntimeEvent,
		RuntimeError,
		RuntimeOrigin,
		RuntimeFreezeReason,
		RuntimeHoldReason,
		RuntimeSlashReason,
		RuntimeLockId,
		RuntimeTask,
		RuntimeViewFunction
	)]
	pub struct Test;

	#[runtime::pallet_index(0)]
	pub type System = frame_system::Pallet<Test>;

	#[runtime::pallet_index(1)]
	pub type Balances = pallet_balances::Pallet<Test>;

	#[runtime::pallet_index(2)]
	pub type MfcRewards = pallet_mfc_rewards::Pallet<Test>;

	#[runtime::pallet_index(3)]
	pub type Grandpa = pallet_grandpa::Pallet<Test>;

	#[runtime::pallet_index(4)]
	pub type MfcGovernance = pallet_mfc_governance::Pallet<Test>;
}

// Runtime 127: governance and rewards together, wired as in the runtime, so that a GRANDPA change
// scheduled by governance is followed by reward evidence of the new set.
impl pallet_mfc_governance::Config for Test {
	type SetCodeDelay = ConstU64<1>;
	type NoteStalledDelay = ConstU64<1>;
	type RotateGrandpaDelay = ConstU64<1>;
	type SetGovernanceAccountDelay = ConstU64<1>;
	type ExecutionWindow = ConstU64<10>;
	type MaxScheduleAhead = ConstU64<100>;
	type FinalityStallBlocks = ConstU64<5>;
	type MinForcedDelay = ConstU64<1>;
	type MaxForcedDelay = ConstU64<3>;
	type ProvenFinality = RewardsProvenFinality;
}

pub struct RewardsProvenFinality;
impl pallet_mfc_governance::ProvenFinality<u64> for RewardsProvenFinality {
	fn latest_proven_finalized() -> Option<u64> {
		pallet_mfc_rewards::LatestProvenFinalized::<Test>::get()
	}
}

#[derive_impl(frame_system::config_preludes::TestDefaultConfig)]
impl frame_system::Config for Test {
	type Block = Block;
	type AccountId = AccountId32;
	type Lookup = sp_runtime::traits::IdentityLookup<AccountId32>;
	type AccountData = pallet_balances::AccountData<u64>;
}

impl pallet_balances::Config for Test {
	type MaxLocks = ConstU32<50>;
	type MaxReserves = ();
	type ReserveIdentifier = [u8; 8];
	type Balance = u64;
	type DustRemoval = ();
	type ExistentialDeposit = ExistentialDeposit;
	type AccountStore = System;
	type WeightInfo = ();
	type RuntimeEvent = RuntimeEvent;
	type RuntimeHoldReason = RuntimeHoldReason;
	type RuntimeFreezeReason = RuntimeFreezeReason;
	type FreezeIdentifier = RuntimeFreezeReason;
	type MaxFreezes = VariantCountOf<RuntimeFreezeReason>;
	type DoneSlashHandler = ();
}

impl pallet_grandpa::Config for Test {
	type RuntimeEvent = RuntimeEvent;
	type WeightInfo = ();
	type MaxAuthorities = ConstU32<32>;
	type MaxNominators = ConstU32<0>;
	type MaxSetIdSessionEntries = ConstU64<0>;
	type KeyOwnerProof = Void;
	type EquivocationReportSystem = ();
}

pub struct Governance;
impl frame_support::traits::Get<Option<AccountId32>> for Governance {
    fn get() -> Option<AccountId32> {
        Some(account(42))
    }
}

impl pallet_mfc_rewards::Config for Test {
	type RuntimeEvent = RuntimeEvent;
	type Currency = Balances;
    type GovernanceAccount = Governance;
	type RewardMaturation = ConstU64<2>;
	type EvidenceRetention = ConstU64<4>;
	type MaxEncodedEvidence = ConstU32<{ 256 * 1024 }>;
	type WeightInfo = pallet_mfc_rewards::weights::SubstrateWeight<Test>;
}

pub fn account(id: u64) -> AccountId32 {
	let mut bytes = [0u8; 32];
	bytes[..8].copy_from_slice(&id.to_le_bytes());
	AccountId32::new(bytes)
}

pub fn new_test_ext(enabled: bool) -> sp_io::TestExternalities {
	new_test_ext_with_authorities(enabled, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
}

pub fn new_test_ext_with_authorities(
	enabled: bool,
	authorities: &[Ed25519Keyring],
) -> sp_io::TestExternalities {
	let mut storage = frame_system::GenesisConfig::<Test>::default()
		.build_storage()
		.unwrap();
	pallet_grandpa::GenesisConfig::<Test> {
		authorities: authorities.iter().map(|key| (key.public().into(), 1)).collect(),
		_config: Default::default(),
	}
	.assimilate_storage(&mut storage)
	.unwrap();
	pallet_mfc_rewards::GenesisConfig::<Test> {
		enabled,
		activation_block: 0,
		treasury_account: Some(account(99)),
	}
	.assimilate_storage(&mut storage)
	.unwrap();
	storage.into()
}
