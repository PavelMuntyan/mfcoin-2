#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

use codec::{Decode, Encode, MaxEncodedLen};
use frame_support::{pallet_prelude::{RuntimeDebug, TypeInfo}, traits::{ConstU32, UnfilteredDispatchable}};
use sp_runtime::Saturating;
use sp_core::H256;

pub use pallet::*;

pub type RuntimeCode = frame_support::BoundedVec<u8, ConstU32<3_000_000>>;
pub type GovernanceAuthorities = frame_support::BoundedVec<(pallet_grandpa::AuthorityId, u64), ConstU32<32>>;

#[derive(Clone, Decode, Encode, Eq, MaxEncodedLen, PartialEq, RuntimeDebug, TypeInfo)]
pub enum Proposal<AccountId, BlockNumber> {
    SetCode {
        code: RuntimeCode,
        execute_at: BlockNumber,
    },
    NoteStalled {
        delay: BlockNumber,
        best_finalized_block_number: BlockNumber,
        execute_at: BlockNumber,
    },
    RotateGrandpa {
        next_authorities: GovernanceAuthorities,
        in_blocks: BlockNumber,
        forced: Option<BlockNumber>,
        execute_at: BlockNumber,
    },
    SetGovernanceAccount {
        new: AccountId,
        execute_at: BlockNumber,
    },
    /// Finality recovery (runtime 127): a forced change to a subset of the current GRANDPA set, allowed
    /// only while finality is stalled, after `NoteStalledDelay` instead of `RotateGrandpaDelay`.
    EmergencyRotateGrandpa {
        next_authorities: GovernanceAuthorities,
        delay: BlockNumber,
        best_finalized_block_number: BlockNumber,
        execute_at: BlockNumber,
    },
}

impl<AccountId: Encode, BlockNumber: Encode> Proposal<AccountId, BlockNumber> {
    pub fn id(&self) -> H256 {
        sp_io::hashing::blake2_256(&self.encode()).into()
    }

    pub fn execute_at(&self) -> &BlockNumber {
        match self {
            Self::SetCode { execute_at, .. } |
            Self::NoteStalled { execute_at, .. } |
            Self::RotateGrandpa { execute_at, .. } |
            Self::SetGovernanceAccount { execute_at, .. } |
            Self::EmergencyRotateGrandpa { execute_at, .. } => execute_at,
        }
    }
}

/// The newest block whose finality the chain itself has verified (GRANDPA commits checked on chain,
/// for example by validator reward evidence). Emergency finality recovery is allowed only when it is old.
pub trait ProvenFinality<BlockNumber> {
    fn latest_proven_finalized() -> Option<BlockNumber>;
}

impl<BlockNumber> ProvenFinality<BlockNumber> for () {
    fn latest_proven_finalized() -> Option<BlockNumber> {
        None
    }
}

/// The governance epoch: raised whenever the governance account is replaced.
pub struct RuntimeGovernanceEpoch<T>(core::marker::PhantomData<T>);

impl<T: Config> frame_support::traits::Get<u64> for RuntimeGovernanceEpoch<T> {
    fn get() -> u64 {
        GovernanceEpoch::<T>::get()
    }
}

pub struct RuntimeGovernanceAccount<T>(core::marker::PhantomData<T>);

impl<T: Config> frame_support::traits::Get<Option<T::AccountId>> for RuntimeGovernanceAccount<T> {
    fn get() -> Option<T::AccountId> {
        GovernanceAccount::<T>::get()
    }
}

#[frame_support::pallet]
pub mod pallet {
    use super::*;
    use frame_support::{pallet_prelude::*, traits::BuildGenesisConfig};
    use frame_system::{pallet_prelude::*, RawOrigin};

    #[pallet::config]
    pub trait Config: frame_system::Config + pallet_grandpa::Config {
        /// Blocks between scheduling and executing a runtime upgrade. In the metadata so that a release
        /// check can refuse a runtime built with the devnet delays (PQC review, finding L05).
        #[pallet::constant]
        type SetCodeDelay: Get<BlockNumberFor<Self>>;
        /// Delay of finality recovery: `note_stalled` and `emergency_rotate_grandpa`.
        type NoteStalledDelay: Get<BlockNumberFor<Self>>;
        type RotateGrandpaDelay: Get<BlockNumberFor<Self>>;
        type SetGovernanceAccountDelay: Get<BlockNumberFor<Self>>;
        type ExecutionWindow: Get<BlockNumberFor<Self>>;
        type MaxScheduleAhead: Get<BlockNumberFor<Self>>;
        /// Finality counts as stalled when the newest block proven final on chain is at least this old.
        type FinalityStallBlocks: Get<BlockNumberFor<Self>>;
        /// Shortest wait between signalling a forced change and enacting it. A node applies a forced change
        /// at its height on every branch it imports; with a wait of 0 or 1 a PoW fork at that height can make
        /// it apply the change twice.
        type MinForcedDelay: Get<BlockNumberFor<Self>>;
        /// Longest wait between signalling a forced change and enacting it.
        type MaxForcedDelay: Get<BlockNumberFor<Self>>;
        type ProvenFinality: ProvenFinality<BlockNumberFor<Self>>;
    }

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    #[pallet::storage]
    pub type GovernanceAccount<T: Config> = StorageValue<_, T::AccountId, OptionQuery>;

    #[pallet::storage]
    pub type GovernanceEpoch<T: Config> = StorageValue<_, u64, ValueQuery>;

    #[pallet::storage]
    pub type Proposals<T: Config> = StorageMap<_, Blake2_128Concat, H256, Proposal<T::AccountId, BlockNumberFor<T>>, OptionQuery>;

    #[pallet::storage]
    pub type ProposalEpochs<T: Config> = StorageMap<_, Blake2_128Concat, H256, u64, ValueQuery>;

    #[pallet::storage]
    pub type ProposalExpiries<T: Config> = StorageMap<_, Blake2_128Concat, H256, BlockNumberFor<T>, OptionQuery>;

    /// Block at which the last executed standard GRANDPA change takes effect. Nodes apply such a change only
    /// when that block is final; a forced change made before that replaces it (see `schedule_grandpa_change`).
    #[pallet::storage]
    pub type LastStandardChange<T: Config> = StorageValue<_, BlockNumberFor<T>, OptionQuery>;

    #[pallet::genesis_config]
    pub struct GenesisConfig<T: Config> {
        pub governance_account: Option<T::AccountId>,
    }

    impl<T: Config> Default for GenesisConfig<T> {
        fn default() -> Self {
            Self { governance_account: None }
        }
    }

    #[pallet::genesis_build]
    impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
        fn build(&self) {
            if let Some(account) = &self.governance_account {
                GovernanceAccount::<T>::put(account);
            } else {
                GovernanceAccount::<T>::kill();
            }
        }
    }

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        ProposalScheduled { proposal_id: H256, execute_at: BlockNumberFor<T>, expires_at: BlockNumberFor<T> },
        ProposalCancelled { proposal_id: H256 },
        ProposalExecuted { proposal_id: H256 },
        /// A GRANDPA set change was scheduled; `set_id` is the new set's id.
        GrandpaChangeScheduled { set_id: u64, delay: BlockNumberFor<T>, forced: Option<BlockNumberFor<T>> },
    }

    #[pallet::error]
    pub enum Error<T> {
        GovernanceDisabled,
        Unauthorized,
        DelayTooShort,
        ScheduleTooFar,
        ProposalAlreadyExists,
        ProposalNotFound,
        ProposalExpired,
        StaleProposal,
        EmptyAuthorities,
        DuplicateAuthority,
        ZeroWeightAuthority,
        /// Emergency recovery may only remove validators: every new authority must be in the current set
        /// with the same weight.
        NotASubset,
        /// Emergency recovery must keep at least half of the current set.
        TooFewAuthorities,
        /// Finality is not stalled: a block at most `FinalityStallBlocks` old is proven final on chain.
        FinalityNotStalled,
        /// The forced change must start from a block at least as new as the one proven final on chain.
        FinalizedBelowProof,
        FinalizedInFuture,
        ForcedDelayTooLong,
        ForcedDelayTooShort,
        /// A standard change is not proven final on chain yet: another standard change must wait, and a forced
        /// change must start from a block below it (or its finality must be proven first).
        PreviousChangeNotFinal,
        /// Finality is stalled: a standard change cannot take effect on the nodes; use emergency recovery.
        FinalityStalled,
    }

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        #[pallet::call_index(0)]
        #[pallet::weight(Pallet::<T>::schedule_weight(code.len()))]
        pub fn set_code(
            origin: OriginFor<T>,
            code: RuntimeCode,
            execute_at: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::ensure_governance(origin)?;
            Self::schedule(Proposal::SetCode { code, execute_at })
        }

        #[pallet::call_index(1)]
        #[pallet::weight(Pallet::<T>::schedule_weight(0))]
        pub fn note_stalled(
            origin: OriginFor<T>,
            delay: BlockNumberFor<T>,
            best_finalized_block_number: BlockNumberFor<T>,
            execute_at: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::ensure_governance(origin)?;
            // Runtime 127: a forced change to the current set (in 125 this only wrote Grandpa::Stalled,
            // which nothing reads without a session pallet).
            Self::check_emergency(&Self::current_authorities()?, delay, best_finalized_block_number)?;
            Self::schedule(Proposal::NoteStalled { delay, best_finalized_block_number, execute_at })
        }

        #[pallet::call_index(2)]
        #[pallet::weight(Pallet::<T>::schedule_weight(0))]
        pub fn rotate_grandpa(
            origin: OriginFor<T>,
            next_authorities: GovernanceAuthorities,
            in_blocks: BlockNumberFor<T>,
            forced: Option<BlockNumberFor<T>>,
            execute_at: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::ensure_governance(origin)?;
            Self::check_authorities(&next_authorities)?;
            Self::check_forced_delay(in_blocks, forced)?;
            Self::schedule(Proposal::RotateGrandpa { next_authorities, in_blocks, forced, execute_at })
        }

        #[pallet::call_index(3)]
        #[pallet::weight(Pallet::<T>::schedule_weight(0))]
        pub fn set_governance_account(
            origin: OriginFor<T>,
            new: T::AccountId,
            execute_at: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::ensure_governance(origin)?;
            Self::schedule(Proposal::SetGovernanceAccount { new, execute_at })
        }

        #[pallet::call_index(4)]
        #[pallet::weight(Pallet::<T>::execute_weight(*proposal_id))]
        pub fn execute(origin: OriginFor<T>, proposal_id: H256) -> DispatchResult {
            let _ = ensure_signed(origin)?;
            let proposal = Proposals::<T>::get(proposal_id).ok_or(Error::<T>::ProposalNotFound)?;
            ensure!(ProposalEpochs::<T>::get(proposal_id) == GovernanceEpoch::<T>::get(), Error::<T>::StaleProposal);
            let now = frame_system::Pallet::<T>::block_number();
            ensure!(now >= *proposal.execute_at(), Error::<T>::DelayTooShort);
            let expires_at = ProposalExpiries::<T>::get(proposal_id)
                .unwrap_or_else(|| proposal.execute_at().saturating_add(T::ExecutionWindow::get()));
            ensure!(now <= expires_at, Error::<T>::ProposalExpired);
            Self::remove_proposal(proposal_id);

            match proposal {
                Proposal::SetCode { code, .. } => {
                    frame_system::Call::<T>::set_code { code: code.into_inner() }.dispatch_bypass_filter(RawOrigin::Root.into()).map_err(|error| error.error)?;
                },
                Proposal::NoteStalled { delay, best_finalized_block_number, .. } => {
                    let current = Self::current_authorities()?;
                    Self::check_emergency(&current, delay, best_finalized_block_number)?;
                    Self::schedule_grandpa_change(current, delay, Some(best_finalized_block_number))?;
                },
                Proposal::RotateGrandpa { next_authorities, in_blocks, forced, .. } => {
                    Self::check_authorities(&next_authorities)?;
                    Self::check_forced_delay(in_blocks, forced)?;
                    if forced.is_none() {
                        Self::check_standard_change()?;
                    }
                    Self::schedule_grandpa_change(next_authorities, in_blocks, forced)?;
                },
                Proposal::EmergencyRotateGrandpa { next_authorities, delay, best_finalized_block_number, .. } => {
                    Self::check_emergency(&next_authorities, delay, best_finalized_block_number)?;
                    Self::schedule_grandpa_change(next_authorities, delay, Some(best_finalized_block_number))?;
                },
                Proposal::SetGovernanceAccount { new, .. } => {
                    GovernanceAccount::<T>::put(new);
                    GovernanceEpoch::<T>::mutate(|epoch| *epoch = epoch.saturating_add(1));
                },
            }

            Self::deposit_event(Event::ProposalExecuted { proposal_id });
            Ok(())
        }

        #[pallet::call_index(5)]
        #[pallet::weight(Pallet::<T>::schedule_weight(0))]
        pub fn cancel(origin: OriginFor<T>, proposal_id: H256) -> DispatchResult {
            Self::ensure_governance(origin)?;
            ensure!(Proposals::<T>::contains_key(proposal_id), Error::<T>::ProposalNotFound);
            Self::remove_proposal(proposal_id);
            Self::deposit_event(Event::ProposalCancelled { proposal_id });
            Ok(())
        }

        /// Finality recovery: while finality is stalled, replace the GRANDPA set with a subset of it
        /// (at least half, same weights) through a forced change that starts from
        /// `best_finalized_block_number`, after `NoteStalledDelay` blocks.
        #[pallet::call_index(6)]
        #[pallet::weight(Pallet::<T>::schedule_weight(0))]
        pub fn emergency_rotate_grandpa(
            origin: OriginFor<T>,
            next_authorities: GovernanceAuthorities,
            delay: BlockNumberFor<T>,
            best_finalized_block_number: BlockNumberFor<T>,
            execute_at: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::ensure_governance(origin)?;
            Self::check_emergency(&next_authorities, delay, best_finalized_block_number)?;
            Self::schedule(Proposal::EmergencyRotateGrandpa { next_authorities, delay, best_finalized_block_number, execute_at })
        }
    }

    impl<T: Config> Pallet<T> {
        fn ensure_governance(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let governance = GovernanceAccount::<T>::get().ok_or(Error::<T>::GovernanceDisabled)?;
            ensure!(who == governance, Error::<T>::Unauthorized);
            Ok(())
        }

        fn schedule(proposal: Proposal<T::AccountId, BlockNumberFor<T>>) -> DispatchResult {
            let now = frame_system::Pallet::<T>::block_number();
            let execute_at = *proposal.execute_at();
            let delay = match &proposal {
                Proposal::SetCode { .. } => T::SetCodeDelay::get(),
                Proposal::NoteStalled { .. } | Proposal::EmergencyRotateGrandpa { .. } => T::NoteStalledDelay::get(),
                Proposal::RotateGrandpa { .. } => T::RotateGrandpaDelay::get(),
                Proposal::SetGovernanceAccount { .. } => T::SetGovernanceAccountDelay::get(),
            };
            ensure!(execute_at >= now.saturating_add(delay), Error::<T>::DelayTooShort);
            ensure!(execute_at <= now.saturating_add(T::MaxScheduleAhead::get()), Error::<T>::ScheduleTooFar);

            let proposal_id = proposal.id();
            let expires_at = execute_at.saturating_add(T::ExecutionWindow::get());
            ensure!(!Proposals::<T>::contains_key(proposal_id), Error::<T>::ProposalAlreadyExists);
            Proposals::<T>::insert(proposal_id, proposal);
            ProposalEpochs::<T>::insert(proposal_id, GovernanceEpoch::<T>::get());
            ProposalExpiries::<T>::insert(proposal_id, expires_at);
            Self::deposit_event(Event::ProposalScheduled { proposal_id, execute_at, expires_at });
            Ok(())
        }

        fn current_authorities() -> Result<GovernanceAuthorities, DispatchError> {
            GovernanceAuthorities::try_from(pallet_grandpa::Pallet::<T>::grandpa_authorities())
                .map_err(|_| Error::<T>::TooFewAuthorities.into())
        }

        /// L-04: a set the GRANDPA voter can use: not empty, no key twice, no zero weight.
        pub(crate) fn check_authorities(authorities: &GovernanceAuthorities) -> DispatchResult {
            ensure!(!authorities.is_empty(), Error::<T>::EmptyAuthorities);
            for (index, (key, weight)) in authorities.iter().enumerate() {
                ensure!(*weight > 0, Error::<T>::ZeroWeightAuthority);
                ensure!(!authorities[..index].iter().any(|(other, _)| other == key), Error::<T>::DuplicateAuthority);
            }
            Ok(())
        }

        /// Checked when an emergency change is scheduled and again when it executes.
        pub(crate) fn check_emergency(
            next: &GovernanceAuthorities,
            delay: BlockNumberFor<T>,
            best_finalized: BlockNumberFor<T>,
        ) -> DispatchResult {
            Self::check_authorities(next)?;
            let current = pallet_grandpa::Pallet::<T>::grandpa_authorities();
            ensure!(next.iter().all(|entry| current.contains(entry)), Error::<T>::NotASubset);
            ensure!(next.len().saturating_mul(2) >= current.len(), Error::<T>::TooFewAuthorities);
            Self::check_forced_delay(delay, Some(best_finalized))?;
            let now = frame_system::Pallet::<T>::block_number();
            let proven = T::ProvenFinality::latest_proven_finalized().ok_or(Error::<T>::FinalityNotStalled)?;
            ensure!(now >= proven.saturating_add(T::FinalityStallBlocks::get()), Error::<T>::FinalityNotStalled);
            ensure!(best_finalized >= proven, Error::<T>::FinalizedBelowProof);
            ensure!(best_finalized < now, Error::<T>::FinalizedInFuture);
            Ok(())
        }

        fn check_forced_delay(delay: BlockNumberFor<T>, forced: Option<BlockNumberFor<T>>) -> DispatchResult {
            if forced.is_some() {
                ensure!(delay >= T::MinForcedDelay::get(), Error::<T>::ForcedDelayTooShort);
                ensure!(delay <= T::MaxForcedDelay::get(), Error::<T>::ForcedDelayTooLong);
            }
            Ok(())
        }

        /// A standard change is applied by the nodes when its block is final. While finality is stalled, or
        /// while the previous standard change is not final, it would only move the runtime's set id away from
        /// the nodes' one.
        fn check_standard_change() -> DispatchResult {
            if let Some(proven) = T::ProvenFinality::latest_proven_finalized() {
                let now = frame_system::Pallet::<T>::block_number();
                ensure!(now < proven.saturating_add(T::FinalityStallBlocks::get()), Error::<T>::FinalityStalled);
            }
            ensure!(Self::unproven_standard_change().is_none(), Error::<T>::PreviousChangeNotFinal);
            Ok(())
        }

        /// The block of the last standard change if no block at or above it is proven final on chain.
        fn unproven_standard_change() -> Option<BlockNumberFor<T>> {
            LastStandardChange::<T>::get()
                .filter(|effective| T::ProvenFinality::latest_proven_finalized().map_or(true, |proven| proven < *effective))
        }

        /// H-02: pallet-grandpa raises `CurrentSetId` only in its session handler, and this runtime has
        /// no sessions, so the set id stayed 0 after every change. It is raised here, when the change is
        /// scheduled, as the session handler does (mfc-rewards keeps the old set while `PendingChange` exists).
        ///
        /// A forced change drops a standard change the nodes have not applied yet: they go from set k to k+1
        /// once, while the runtime has already counted k+1 for the standard change. Then the id stays.
        fn schedule_grandpa_change(
            next: GovernanceAuthorities,
            delay: BlockNumberFor<T>,
            forced: Option<BlockNumberFor<T>>,
        ) -> DispatchResult {
            let replaces_unapplied = match (forced, Self::unproven_standard_change()) {
                (Some(best_finalized), Some(effective)) => {
                    ensure!(best_finalized < effective, Error::<T>::PreviousChangeNotFinal);
                    true
                },
                _ => false,
            };
            pallet_grandpa::Pallet::<T>::schedule_change(next.into_inner(), delay, forced)?;
            if forced.is_some() {
                LastStandardChange::<T>::kill();
            } else {
                LastStandardChange::<T>::put(frame_system::Pallet::<T>::block_number().saturating_add(delay));
            }
            let set_id = pallet_grandpa::CurrentSetId::<T>::mutate(|id| {
                if !replaces_unapplied {
                    *id = id.saturating_add(1);
                }
                *id
            });
            Self::deposit_event(Event::GrandpaChangeScheduled { set_id, delay, forced });
            Ok(())
        }

        fn remove_proposal(proposal_id: H256) {
            Proposals::<T>::remove(proposal_id);
            ProposalEpochs::<T>::remove(proposal_id);
            ProposalExpiries::<T>::remove(proposal_id);
        }

        fn schedule_weight(code_len: usize) -> Weight {
            Weight::from_parts(50_000_000, 1024)
                .saturating_add(Weight::from_parts(code_len as u64 * 1_000, code_len as u64))
        }

        pub(crate) fn execute_weight(proposal_id: H256) -> Weight {
            let code_len = Proposals::<T>::get(proposal_id)
                .map(|proposal| match proposal {
                    Proposal::SetCode { code, .. } => Some(code.len()),
                    _ => None,
                })
                .unwrap_or(None);
            let base = Weight::from_parts(200_000_000, 1024);
            match code_len {
                // L-03: set_code decompresses the new runtime and reads its version: use frame-system's
                // benchmarked weight, not 1 ns per byte.
                Some(len) => base
                    .saturating_add(<<T as frame_system::Config>::SystemWeightInfo as frame_system::WeightInfo>::set_code())
                    .saturating_add(Weight::from_parts(len as u64 * 1_000, len as u64)),
                None => base,
            }
        }
    }
}
