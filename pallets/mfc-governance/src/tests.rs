use crate::{mock::{new_test_ext, set_proven_finalized, Grandpa, MfcGovernance, RuntimeOrigin, System, Test}, Error, GovernanceAuthorities, Proposal, Proposals, RuntimeCode};
use frame_support::{assert_noop, assert_ok, traits::Hooks};
use sp_core::crypto::AccountId32;
use sp_keyring::Ed25519Keyring;
use codec::Encode;

struct TestRuntimeVersion;

impl sp_core::traits::ReadRuntimeVersion for TestRuntimeVersion {
    fn read_runtime_version(&self, _wasm_code: &[u8], _ext: &mut dyn sp_externalities::Externalities) -> Result<Vec<u8>, String> {
        Ok(sp_version::RuntimeVersion { spec_version: 1, ..Default::default() }.encode())
    }
}

fn governance() -> sp_core::crypto::AccountId32 {
    AccountId32::new([1; 32])
}

fn code(value: Vec<u8>) -> RuntimeCode {
    RuntimeCode::try_from(value).unwrap()
}

fn authorities() -> GovernanceAuthorities {
    GovernanceAuthorities::try_from(vec![(Ed25519Keyring::Charlie.public().into(), 1)]).unwrap()
}

#[test]
fn proposals_require_governance_signature() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            MfcGovernance::rotate_grandpa(
                RuntimeOrigin::signed(AccountId32::new([2; 32])),
                authorities(),
                10,
                None,
                10,
            ),
            Error::<Test>::Unauthorized
        );
    });
}

#[test]
fn grandpa_rotation_executes_only_after_timelock() {
    new_test_ext().execute_with(|| {
        let next = authorities();
        let proposal: Proposal<AccountId32, u64> = Proposal::RotateGrandpa { next_authorities: next.clone(), in_blocks: 5, forced: None, execute_at: 10 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), next.clone(), 5, None, 10));
        assert!(pallet_grandpa::PendingChange::<Test>::get().is_none());
        assert_noop!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id), Error::<Test>::DelayTooShort);

        System::set_block_number(10);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id));
        let change = pallet_grandpa::PendingChange::<Test>::get().expect("rotation must be scheduled");
        assert_eq!(change.delay, 5);
        assert_eq!(change.next_authorities.into_inner(), next.into_inner());
        assert!(Proposals::<Test>::get(proposal_id).is_none());
    });
}

#[test]
fn duplicate_proposal_is_rejected() {
    new_test_ext().execute_with(|| {
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), authorities(), 5, None, 10));
        assert_noop!(
            MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), authorities(), 5, None, 10),
            Error::<Test>::ProposalAlreadyExists
        );
    });
}

#[test]
fn runtime_code_executes_from_a_scheduled_proposal() {
    let mut ext = new_test_ext();
    ext.register_extension(sp_core::traits::ReadRuntimeVersionExt::new(TestRuntimeVersion));
    ext.execute_with(|| {
        let proposal: Proposal<AccountId32, u64> = Proposal::SetCode { code: code(vec![1, 2, 3]), execute_at: 10 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::set_code(RuntimeOrigin::signed(governance()), code(vec![1, 2, 3]), 10));
        System::set_block_number(10);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id));
        assert_eq!(sp_io::storage::get(sp_storage::well_known_keys::CODE).map(|code| code.to_vec()), Some(vec![1, 2, 3]));
    });
}

#[test]
fn governance_account_can_rotate_after_timelock() {
    new_test_ext().execute_with(|| {
        let new = AccountId32::new([9; 32]);
        let proposal: Proposal<AccountId32, u64> = Proposal::SetGovernanceAccount { new: new.clone(), execute_at: 10 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::set_governance_account(RuntimeOrigin::signed(governance()), new.clone(), 10));
        System::set_block_number(10);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id));
        assert_noop!(
            MfcGovernance::set_code(RuntimeOrigin::signed(governance()), code(vec![1]), 20),
            Error::<Test>::Unauthorized
        );
        assert_ok!(MfcGovernance::set_code(RuntimeOrigin::signed(new), code(vec![1]), 20));
    });
}

#[test]
fn governance_can_cancel_a_proposal() {
    new_test_ext().execute_with(|| {
        let proposal: Proposal<AccountId32, u64> = Proposal::SetCode { code: code(vec![1]), execute_at: 10 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::set_code(RuntimeOrigin::signed(governance()), code(vec![1]), 10));
        assert_noop!(
            MfcGovernance::cancel(RuntimeOrigin::signed(AccountId32::new([2; 32])), proposal_id),
            Error::<Test>::Unauthorized
        );
        assert_ok!(MfcGovernance::cancel(RuntimeOrigin::signed(governance()), proposal_id));
        assert_noop!(
            MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id),
            Error::<Test>::ProposalNotFound
        );
    });
}

#[test]
fn expired_proposal_cannot_execute() {
    new_test_ext().execute_with(|| {
        let proposal: Proposal<AccountId32, u64> = Proposal::RotateGrandpa { next_authorities: authorities(), in_blocks: 5, forced: None, execute_at: 10 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), authorities(), 5, None, 10));
        System::set_block_number(31);
        assert_noop!(
            MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id),
            Error::<Test>::ProposalExpired
        );
    });
}

#[test]
fn proposals_from_previous_governance_epoch_are_stale() {
    new_test_ext().execute_with(|| {
        let new = AccountId32::new([9; 32]);
        let rotation: Proposal<AccountId32, u64> = Proposal::SetGovernanceAccount { new: new.clone(), execute_at: 10 };
        let rotation_id = rotation.id();
        let stale: Proposal<AccountId32, u64> = Proposal::RotateGrandpa { next_authorities: authorities(), in_blocks: 5, forced: None, execute_at: 20 };
        let stale_id = stale.id();
        assert_ok!(MfcGovernance::set_governance_account(RuntimeOrigin::signed(governance()), new, 10));
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), authorities(), 5, None, 20));
        System::set_block_number(10);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), rotation_id));
        System::set_block_number(20);
        assert_noop!(
            MfcGovernance::execute(RuntimeOrigin::signed(governance()), stale_id),
            Error::<Test>::StaleProposal
        );
    });
}

#[test]
fn empty_or_oversized_inputs_are_rejected() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), GovernanceAuthorities::default(), 5, None, 10),
            Error::<Test>::EmptyAuthorities
        );
        assert!(GovernanceAuthorities::try_from(vec![(Ed25519Keyring::Alice.public().into(), 1); 33]).is_err());
        assert!(RuntimeCode::try_from(vec![0; 3_000_001]).is_err());
    });
}

#[test]
fn execution_weight_accounts_for_runtime_code_size() {
    new_test_ext().execute_with(|| {
        let small: Proposal<AccountId32, u64> = Proposal::SetCode { code: code(vec![1]), execute_at: 10 };
        let large: Proposal<AccountId32, u64> = Proposal::SetCode { code: code(vec![0; 100_000]), execute_at: 10 };
        let small_id = small.id();
        let large_id = large.id();
        Proposals::<Test>::insert(small_id, small);
        Proposals::<Test>::insert(large_id, large);
        let small_weight = MfcGovernance::execute_weight(small_id);
        let large_weight = MfcGovernance::execute_weight(large_id);
        assert!(small_weight.ref_time() < large_weight.ref_time());
        assert!(small_weight.proof_size() < large_weight.proof_size());
    });
}

#[test]
fn proposals_cannot_be_scheduled_beyond_the_allowed_horizon() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            MfcGovernance::set_code(RuntimeOrigin::signed(governance()), code(vec![1]), 41),
            Error::<Test>::ScheduleTooFar
        );
    });
}

#[test]
fn recovery_has_a_shorter_delay_than_runtime_upgrades() {
    new_test_ext().execute_with(|| {
        // Finality stalled: block 5 is the newest proven final, now 40 (FinalityStallBlocks = 30).
        System::set_block_number(40);
        set_proven_finalized(Some(5));
        let proposal: Proposal<AccountId32, u64> = Proposal::NoteStalled { delay: 2, best_finalized_block_number: 5, execute_at: 42 };
        let proposal_id = proposal.id();
        assert_ok!(MfcGovernance::note_stalled(RuntimeOrigin::signed(governance()), 2, 5, 42));
        System::set_block_number(42);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id));
        // H-02: in 125 note_stalled only wrote Grandpa::Stalled. Now it forces the current set again.
        let change = pallet_grandpa::PendingChange::<Test>::get().expect("a forced change");
        assert_eq!(change.forced, Some(5));
        assert_eq!(change.next_authorities.into_inner(), pallet_grandpa::Pallet::<Test>::grandpa_authorities());
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
    });
}

fn set(keys: &[Ed25519Keyring]) -> GovernanceAuthorities {
    GovernanceAuthorities::try_from(keys.iter().map(|k| (k.public().into(), 1)).collect::<Vec<_>>()).unwrap()
}

#[test]
fn h02_every_executed_change_raises_the_grandpa_set_id() {
    new_test_ext().execute_with(|| {
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 0);
        let next = authorities();
        let proposal_id = Proposal::<AccountId32, u64>::RotateGrandpa { next_authorities: next.clone(), in_blocks: 5, forced: None, execute_at: 10 }.id();
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), next, 5, None, 10));
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 0, "scheduling the proposal changes nothing yet");
        System::set_block_number(10);
        assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id));
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
        System::assert_has_event(crate::Event::<Test>::GrandpaChangeScheduled { set_id: 1, delay: 5, forced: None }.into());
    });
}

#[test]
fn l04_duplicate_and_zero_weight_authorities_are_rejected() {
    new_test_ext().execute_with(|| {
        let alice: pallet_grandpa::AuthorityId = Ed25519Keyring::Alice.public().into();
        let duplicate = GovernanceAuthorities::try_from(vec![(alice.clone(), 1), (alice.clone(), 1)]).unwrap();
        let zero = GovernanceAuthorities::try_from(vec![(alice, 0)]).unwrap();
        assert_noop!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), duplicate, 5, None, 10), Error::<Test>::DuplicateAuthority);
        assert_noop!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), zero, 5, None, 10), Error::<Test>::ZeroWeightAuthority);
    });
}

#[test]
fn emergency_rotation_needs_a_stall_and_a_subset() {
    use Ed25519Keyring::*;
    new_test_ext().execute_with(|| {
        let gov = || RuntimeOrigin::signed(governance());
        System::set_block_number(40);
        // No finality proven on chain yet, or a recent one: not stalled.
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 2, 20, 60), Error::<Test>::FinalityNotStalled);
        set_proven_finalized(Some(20));
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 2, 20, 60), Error::<Test>::FinalityNotStalled);
        set_proven_finalized(Some(10));
        // Only removing validators, at least half of them, same weights.
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Eve]), 2, 10, 60), Error::<Test>::NotASubset);
        let heavier = GovernanceAuthorities::try_from(vec![(Alice.public().into(), 2), (Bob.public().into(), 1)]).unwrap();
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), heavier, 2, 10, 60), Error::<Test>::NotASubset);
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice]), 2, 10, 60), Error::<Test>::TooFewAuthorities);
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 2, 9, 60), Error::<Test>::FinalizedBelowProof);
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 2, 40, 60), Error::<Test>::FinalizedInFuture);
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 6, 12, 60), Error::<Test>::ForcedDelayTooLong);
        // The 2-day delay does not apply: NoteStalledDelay (2 blocks in the mock).
        assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), 2, 12, 41), Error::<Test>::DelayTooShort);

        let next = set(&[Alice, Bob]);
        let proposal_id = Proposal::<AccountId32, u64>::EmergencyRotateGrandpa { next_authorities: next.clone(), delay: 2, best_finalized_block_number: 12, execute_at: 42 }.id();
        assert_ok!(MfcGovernance::emergency_rotate_grandpa(gov(), next.clone(), 2, 12, 42));
        System::set_block_number(42);
        assert_ok!(MfcGovernance::execute(gov(), proposal_id));
        let change = pallet_grandpa::PendingChange::<Test>::get().expect("a forced change");
        assert_eq!((change.delay, change.forced), (2, Some(12)));
        assert_eq!(change.next_authorities.into_inner(), next.into_inner());
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
    });
}

#[test]
fn emergency_rotation_is_refused_if_finality_came_back_before_execution() {
    use Ed25519Keyring::*;
    new_test_ext().execute_with(|| {
        System::set_block_number(40);
        set_proven_finalized(Some(10));
        let next = set(&[Alice, Bob, Charlie]);
        let proposal_id = Proposal::<AccountId32, u64>::EmergencyRotateGrandpa { next_authorities: next.clone(), delay: 2, best_finalized_block_number: 10, execute_at: 42 }.id();
        assert_ok!(MfcGovernance::emergency_rotate_grandpa(RuntimeOrigin::signed(governance()), next, 2, 10, 42));
        System::set_block_number(42);
        set_proven_finalized(Some(39));
        assert_noop!(MfcGovernance::execute(RuntimeOrigin::signed(governance()), proposal_id), Error::<Test>::FinalityNotStalled);
        assert!(pallet_grandpa::PendingChange::<Test>::get().is_none());
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 0);
    });
}

#[test]
fn forced_changes_have_a_minimum_delay() {
    use Ed25519Keyring::*;
    new_test_ext().execute_with(|| {
        let gov = || RuntimeOrigin::signed(governance());
        System::set_block_number(40);
        set_proven_finalized(Some(10));
        for delay in [0, 1] {
            assert_noop!(MfcGovernance::emergency_rotate_grandpa(gov(), set(&[Alice, Bob]), delay, 10, 60), Error::<Test>::ForcedDelayTooShort);
            assert_noop!(MfcGovernance::note_stalled(gov(), delay, 10, 60), Error::<Test>::ForcedDelayTooShort);
            assert_noop!(MfcGovernance::rotate_grandpa(gov(), set(&[Alice, Bob]), delay, Some(10), 60), Error::<Test>::ForcedDelayTooShort);
        }
        assert_noop!(MfcGovernance::rotate_grandpa(gov(), set(&[Alice, Bob]), 6, Some(10), 60), Error::<Test>::ForcedDelayTooLong);
        // A standard change keeps its free choice.
        assert_ok!(MfcGovernance::rotate_grandpa(gov(), set(&[Alice, Bob]), 0, None, 60));
    });
}

/// Schedules at the current block and executes `wait` blocks later; returns the result of `execute`.
fn rotate(next: &[Ed25519Keyring], in_blocks: u64, execute_at: u64) -> sp_runtime::DispatchResult {
    let id = Proposal::<AccountId32, u64>::RotateGrandpa { next_authorities: set(next), in_blocks, forced: None, execute_at }.id();
    if crate::Proposals::<Test>::get(id).is_none() {
        assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(governance()), set(next), in_blocks, None, execute_at));
    }
    System::set_block_number(execute_at);
    frame_support::storage::with_storage_layer(|| MfcGovernance::execute(RuntimeOrigin::signed(governance()), id))
}

fn emergency(next: &[Ed25519Keyring], best_finalized: u64, execute_at: u64) -> sp_runtime::DispatchResult {
    let id = Proposal::<AccountId32, u64>::EmergencyRotateGrandpa { next_authorities: set(next), delay: 2, best_finalized_block_number: best_finalized, execute_at }.id();
    assert_ok!(MfcGovernance::emergency_rotate_grandpa(RuntimeOrigin::signed(governance()), set(next), 2, best_finalized, execute_at));
    System::set_block_number(execute_at);
    frame_support::storage::with_storage_layer(|| MfcGovernance::execute(RuntimeOrigin::signed(governance()), id))
}

fn enact(block: u64) {
    System::set_block_number(block);
    Grandpa::on_finalize(block);
    assert!(pallet_grandpa::PendingChange::<Test>::get().is_none());
}

#[test]
fn recovery_after_an_unapplied_rotation_keeps_the_set_id() {
    use Ed25519Keyring::*;
    let set_id = || pallet_grandpa::CurrentSetId::<Test>::get();
    new_test_ext().execute_with(|| {
        set_proven_finalized(Some(8));
        assert_ok!(rotate(&[Alice, Bob, Charlie, Eve], 5, 10));
        assert_eq!(set_id(), 1);
        enact(15);
        // Finality stopped at 12: no node reached the set of block 15, so all of them are still at 0.
        set_proven_finalized(Some(12));
        System::set_block_number(50);
        // Naming a block the nodes would refuse as a base is refused here.
        assert_eq!(emergency(&[Alice, Bob, Charlie], 15, 52), Err(Error::<Test>::PreviousChangeNotFinal.into()));
        assert_eq!(set_id(), 1);
        assert_ok!(emergency(&[Alice, Bob, Charlie], 12, 54));
        assert_eq!(set_id(), 1, "the nodes go from 0 to 1 once");
        enact(56);
        // A second recovery replaces an applied set: both sides count.
        System::set_block_number(60);
        assert_ok!(emergency(&[Alice, Bob], 12, 62));
        assert_eq!(set_id(), 2);
    });
}

#[test]
fn recovery_after_a_final_rotation_raises_the_set_id() {
    use Ed25519Keyring::*;
    new_test_ext().execute_with(|| {
        set_proven_finalized(Some(8));
        assert_ok!(rotate(&[Alice, Bob, Charlie, Eve], 5, 10));
        enact(15);
        set_proven_finalized(Some(15));
        System::set_block_number(50);
        assert_ok!(emergency(&[Alice, Bob, Charlie], 15, 52));
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 2);
    });
}

#[test]
fn a_rotation_waits_for_finality_of_the_chain_and_of_the_previous_one() {
    use Ed25519Keyring::*;
    new_test_ext().execute_with(|| {
        set_proven_finalized(Some(8));
        assert_ok!(rotate(&[Alice, Bob, Charlie, Eve], 5, 10));
        enact(15);
        set_proven_finalized(Some(14));
        assert_eq!(rotate(&[Alice, Bob, Eve], 5, 30), Err(Error::<Test>::PreviousChangeNotFinal.into()));
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
        // The proposal stays and works once block 15 is proven final.
        set_proven_finalized(Some(15));
        assert_ok!(rotate(&[Alice, Bob, Eve], 5, 30));
        assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 2);
        enact(35);
        set_proven_finalized(Some(35));
        assert_eq!(rotate(&[Alice, Bob], 5, 65), Err(Error::<Test>::FinalityStalled.into()));
    });
}
