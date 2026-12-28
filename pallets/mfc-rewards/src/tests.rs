use crate::{economics::*, mock::*, *};
use codec::{DecodeAll, Encode};
use finality_grandpa::{Commit, Message, Precommit, SignedPrecommit};
use frame_support::{assert_noop, assert_ok, traits::Hooks};
use sp_consensus_grandpa::{
	localized_payload, AuthorityId, AuthoritySignature, GrandpaJustification,
};
use sp_core::{crypto::AccountId32, Pair, H256};
use sp_keyring::Ed25519Keyring;
use sp_runtime::{generic::DigestItem, traits::Header as _, DispatchResult};

#[test]
fn reward_totals_keep_legacy_scale_layout() {
	let totals = RewardTotals {
		scheduled: 1,
		minted: 2,
		validator_accrued: 3,
		validator_paid: 4,
		validator_credit: 5,
		pow_paid: 6,
		treasury_paid: 7,
	};
	let encoded = totals.encode();
	assert_eq!(encoded.len(), 7 * 16);
    assert_eq!(
        RewardTotals::<u128>::decode_all(&mut &encoded[..]).unwrap(),
        totals
    );
}

fn target_hash(block: u64) -> H256 {
	H256::from_low_u64_be(block)
}

fn finalize(block: u64, payout: u64) {
    let parent = if block == 0 {
        H256::default()
    } else {
        target_hash(block - 1)
    };
	System::initialize(&block, &parent, &Default::default());
	frame_system::BlockHash::<Test>::insert(block, target_hash(block));
	System::deposit_log(DigestItem::PreRuntime(POW_ENGINE_ID, payout_digest(payout)));
	Grandpa::on_finalize(block);
	MfcRewards::on_finalize(block);
}

fn payout_digest(payout: u64) -> Vec<u8> {
	let mut data = vec![PAYOUT_VERSION];
	data.extend_from_slice(account(payout).as_ref());
	data
}

fn authority(key: Ed25519Keyring) -> AuthorityId {
	key.public().into()
}

fn assert_emission_invariant() {
	assert_eq!(
		MintedTotal::<Test>::get(),
        PowPaid::<Test>::get()
            + TreasuryPaid::<Test>::get()
            + ValidatorPaid::<Test>::get()
            + ValidatorCompensationPaid::<Test>::get()
	);
}

fn justification(target: u64, round: u64, signers: &[Ed25519Keyring]) -> Vec<u8> {
	justification_for_set(target, round, 0, signers)
}

fn justification_for_set(
	target: u64,
	round: u64,
	set_id: u64,
	signers: &[Ed25519Keyring],
) -> Vec<u8> {
	let hash = target_hash(target);
	let precommit = Precommit::new(hash, target);
	let message = Message::Precommit(precommit.clone());
	let precommits = signers
		.iter()
		.map(|key| {
			let payload = localized_payload(round, set_id, &message);
			SignedPrecommit {
				precommit: precommit.clone(),
				signature: key.pair().sign(&payload).into(),
				id: authority(*key),
			}
		})
		.collect();
	let proof: GrandpaJustification<HeaderOf<Test>> = GrandpaJustification {
		round,
		commit: Commit {
			target_hash: hash,
			target_number: target,
			precommits,
		},
		votes_ancestries: vec![],
	};
	proof.encode()
}

fn release(target: u64, proof: Vec<u8>) -> DispatchResult {
	let decoded = GrandpaJustification::<HeaderOf<Test>>::decode_all(&mut &proof[..]).unwrap();
	let signers = decoded.commit.precommits.len() as u32;
	let headers = decoded.votes_ancestries.len() as u32;
	MfcRewards::release_validator_reward(
		RuntimeOrigin::signed(account(1)),
		target,
		proof,
		signers,
		headers,
	)
	.map(|post| assert_eq!(post.pays_fee, frame_support::dispatch::Pays::No))
	.map_err(|error| error.error)
}

fn register(key: Ed25519Keyring, payout: u64, nonce: u64) -> DispatchResult {
	let id = authority(key);
	let payout = account(payout);
	let payload = validator_payout_payload(System::block_hash(0), 0, &id, &payout, nonce);
	let signature: AuthoritySignature = key.pair().sign(&payload).into();
	MfcRewards::register_validator_payout(
		RuntimeOrigin::signed(account(1)),
		0,
		id,
		payout,
		nonce,
		signature,
	)
}

#[test]
fn pow_and_treasury_mature_without_minting_validator_pool() {
	new_test_ext(true).execute_with(|| {
		let subsidy = block_subsidy(0);
		let (pow, validator, treasury) = split_subsidy(subsidy);
		finalize(1, 42);
		assert_eq!(ScheduledTotal::<Test>::get(), subsidy as u64);
		assert_eq!(MintedTotal::<Test>::get(), 0);
		assert_eq!(ValidatorAccrued::<Test>::get(), validator as u64);
		assert_eq!(Balances::free_balance(account(42)), 0);
		finalize(2, 42);
		assert_eq!(MintedTotal::<Test>::get(), 0);
		finalize(3, 42);
		assert_eq!(Balances::free_balance(account(42)), pow as u64);
		assert_eq!(Balances::free_balance(account(99)), treasury as u64);
		assert_eq!(MintedTotal::<Test>::get(), (pow + treasury) as u64);
		assert_eq!(PowPaid::<Test>::get(), pow as u64);
		assert_eq!(TreasuryPaid::<Test>::get(), treasury as u64);
		assert_eq!(ValidatorAccrued::<Test>::get(), (validator * 3) as u64);
		assert_eq!(ValidatorPaid::<Test>::get(), 0);
		assert_eq!(Balances::total_issuance(), (pow + treasury) as u64);
		assert!(Obligations::<Test>::get(1).is_none());
		assert_eq!(Obligations::<Test>::get(2).unwrap().pow_payout, account(42));
        assert_eq!(
            ValidatorObligations::<Test>::get(1).unwrap().amount,
            validator as u64
        );
	});
}

#[test]
fn validator_release_pays_actual_signers_once() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		assert_ok!(register(Ed25519Keyring::Alice, 42, 0));
		assert_ok!(register(Ed25519Keyring::Bob, 43, 0));
		finalize(2, 42);
		finalize(3, 42);
		let validator = split_subsidy(block_subsidy(0)).1 as u64;
		let minted_before = MintedTotal::<Test>::get();
        assert_ok!(release(
            1,
            justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
        ));
		assert_eq!(ValidatorPaid::<Test>::get(), validator);
		assert_eq!(ValidatorCreditTotal::<Test>::get(), 0);
		assert_eq!(MintedTotal::<Test>::get(), minted_before + validator);
        assert_eq!(
            Balances::free_balance(account(42)) - split_subsidy(block_subsidy(0)).0 as u64,
            validator / 2
        );
        assert_eq!(
            Balances::free_balance(account(43)),
            validator - validator / 2
        );
		let release_info = ValidatorReleases::<Test>::get(1).unwrap();
		assert_eq!(release_info.round, 7);
		assert_eq!(release_info.signers, 2);
		assert_noop!(
			MfcRewards::release_validator_reward(
				RuntimeOrigin::signed(account(2)),
				1,
				justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob]),
				2,
				0
			).map_err(|error| error.error),
			Error::<Test>::AlreadyReleased
		);
		assert_emission_invariant();
	});
}

#[test]
fn descendant_justification_releases_mature_ancestor_reward() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		assert_ok!(register(Ed25519Keyring::Alice, 42, 0));
		assert_ok!(register(Ed25519Keyring::Bob, 43, 0));
		finalize(2, 42);
		finalize(3, 42);
		finalize(4, 42);
		let validator = split_subsidy(block_subsidy(0)).1 as u64;
		assert_noop!(
            release(
                1,
                justification(0, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
            ),
			Error::<Test>::TargetMismatch
		);
        assert_ok!(release(
            1,
            justification(3, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
        ));
		assert_eq!(ValidatorPaid::<Test>::get(), validator);
		assert!(ValidatorReleases::<Test>::get(1).is_some());
		assert_emission_invariant();
	});
}

#[test]
fn unregistered_signer_receives_credit_without_blocking_others() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		finalize(2, 42);
		finalize(3, 42);
		let validator = split_subsidy(block_subsidy(0)).1 as u64;
		let issuance_before = Balances::total_issuance();
        assert_ok!(release(
            1,
            justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
        ));
		assert_eq!(ValidatorPaid::<Test>::get(), 0);
		assert_eq!(ValidatorCreditTotal::<Test>::get(), validator);
		assert_eq!(Balances::total_issuance(), issuance_before);
		assert_noop!(
			MfcRewards::claim_validator_credit(
				RuntimeOrigin::signed(account(1)),
				1,
				authority(Ed25519Keyring::Alice)
			),
			Error::<Test>::NoValidatorPayout
		);
		assert!(ValidatorCredits::<Test>::get(1, authority(Ed25519Keyring::Alice)).is_some());
		assert_ok!(register(Ed25519Keyring::Alice, 42, 0));
		assert_ok!(MfcRewards::claim_validator_credit(
			RuntimeOrigin::signed(account(1)),
			1,
			authority(Ed25519Keyring::Alice)
		));
		assert_eq!(ValidatorPaid::<Test>::get(), validator / 2);
        assert_eq!(
            ValidatorCreditTotal::<Test>::get(),
            validator - validator / 2
        );
		assert!(ValidatorCredits::<Test>::get(1, authority(Ed25519Keyring::Bob)).is_some());
		assert_noop!(
			MfcRewards::claim_validator_credit(
				RuntimeOrigin::signed(account(1)),
				1,
				authority(Ed25519Keyring::Alice)
			),
			Error::<Test>::NoValidatorCredit
		);
		assert_emission_invariant();
	});
}

#[test]
fn forged_signature_and_noncanonical_target_are_rejected() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		finalize(2, 42);
		finalize(3, 42);
		let encoded = justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob]);
		assert_noop!(
			MfcRewards::release_validator_reward(
				RuntimeOrigin::signed(account(1)),
				1,
				encoded.clone(),
				1,
				0
			).map_err(|error| error.error),
			Error::<Test>::EvidenceWeightMismatch
		);
        let mut proof =
            GrandpaJustification::<HeaderOf<Test>>::decode_all(&mut &encoded[..]).unwrap();
		proof.round = 8;
        assert_noop!(
            release(1, proof.encode()),
            Error::<Test>::InvalidValidatorSignature
        );
		frame_system::BlockHash::<Test>::insert(1, H256::repeat_byte(0xff));
        assert_noop!(
            release(1, encoded.clone()),
            Error::<Test>::NonCanonicalTarget
        );
		assert!(ValidatorReleases::<Test>::get(1).is_none());
		assert_eq!(ValidatorPaid::<Test>::get(), 0);
		frame_system::BlockHash::<Test>::insert(1, target_hash(1));
		assert_ok!(release(1, encoded.clone()));
		assert_noop!(release(1, encoded), Error::<Test>::AlreadyReleased);
		assert_emission_invariant();
	});
}

#[test]
fn insufficient_quorum_unknown_and_duplicate_validators_are_rejected() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		finalize(2, 42);
		finalize(3, 42);
		assert_noop!(
			release(1, justification(1, 7, &[Ed25519Keyring::Alice])),
			Error::<Test>::InvalidJustification
		);
		assert_noop!(
			release(1, justification(1, 7, &[Ed25519Keyring::Charlie])),
			Error::<Test>::UnknownValidator
		);
		assert_noop!(
            release(
                1,
                justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Alice])
            ),
			Error::<Test>::DuplicateValidator
		);
	});
}

#[test]
fn reward_requires_maturation_and_payout_registration_is_replay_protected() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		assert_noop!(
            release(
                1,
                justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
            ),
			Error::<Test>::RewardNotMature
		);
		assert_ok!(register(Ed25519Keyring::Alice, 42, 0));
        assert_noop!(
            register(Ed25519Keyring::Alice, 43, 0),
            Error::<Test>::StalePayoutRegistration
        );
        assert_eq!(
            ValidatorPayouts::<Test>::get(0, authority(Ed25519Keyring::Alice)),
            Some(account(42))
        );
	});
}

#[test]
fn pruning_preserves_claimable_credit_and_blocks_replay() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		finalize(2, 42);
		finalize(3, 42);
        assert_ok!(release(
            1,
            justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
        ));
		assert!(ValidatorReleases::<Test>::get(1).is_some());
		finalize(4, 42);
		finalize(5, 42);
		assert!(ValidatorObligations::<Test>::get(1).is_none());
		assert!(ValidatorReleases::<Test>::get(1).is_none());
		assert!(ValidatorCredits::<Test>::get(1, authority(Ed25519Keyring::Alice)).is_some());
		assert_noop!(
            release(
                1,
                justification(1, 7, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
            ),
			Error::<Test>::UnknownValidatorObligation
		);
		assert_ok!(register(Ed25519Keyring::Alice, 42, 0));
		let before = ValidatorCreditTotal::<Test>::get();
		assert_ok!(MfcRewards::claim_validator_credit(
			RuntimeOrigin::signed(account(1)),
			1,
			authority(Ed25519Keyring::Alice)
		));
		assert!(ValidatorCreditTotal::<Test>::get() < before);
		assert_emission_invariant();
	});
}

#[test]
fn authority_transition_pays_old_set_then_rotates_to_new_set() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		assert_ok!(Grandpa::schedule_change(
			vec![(authority(Ed25519Keyring::Charlie), 1)],
			1,
			None
		));
		pallet_grandpa::CurrentSetId::<Test>::put(1);
		finalize(2, 42);
		finalize(3, 42);
		assert_eq!(ValidatorObligations::<Test>::get(2).unwrap().set_id, 0);
		assert_eq!(ValidatorObligations::<Test>::get(3).unwrap().set_id, 1);
		finalize(4, 42);
        assert_ok!(release(
			2,
            justification_for_set(2, 7, 0, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
        ));
		finalize(5, 42);
		assert_noop!(
            release(
                3,
                justification_for_set(3, 8, 0, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])
            ),
			Error::<Test>::UnknownValidator
		);
        assert_ok!(release(
            3,
            justification_for_set(3, 8, 1, &[Ed25519Keyring::Charlie])
        ));
        assert_eq!(
            ValidatorSets::<Test>::get(1).unwrap().to_vec(),
            vec![(authority(Ed25519Keyring::Charlie), 1)]
        );
		assert_emission_invariant();
	});
}

#[test]
fn expired_unreleased_obligation_is_accounted_without_minting() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 42);
		finalize(2, 42);
		finalize(3, 42);
		finalize(4, 42);
		finalize(5, 42);
		let validator = split_subsidy(block_subsidy(0)).1 as u64;
		assert_eq!(ValidatorExpiredTotal::<Test>::get(), validator);
		assert!(ValidatorObligations::<Test>::get(1).is_none());
		assert_eq!(ValidatorPaid::<Test>::get(), 0);
		assert_emission_invariant();
		let _ = <crate::migration::MigrateToV1<Test> as frame_support::traits::OnRuntimeUpgrade>::on_runtime_upgrade();
		assert_eq!(LegacyValidatorUnissuedTotal::<Test>::get(), validator);
	});
}

#[test]
fn disabled_rewards_do_not_require_a_digest_or_issue_anything() {
	new_test_ext(false).execute_with(|| {
		System::set_block_number(100);
		MfcRewards::on_finalize(100);
		assert_eq!(ScheduledTotal::<Test>::get(), 0);
		assert_eq!(MintedTotal::<Test>::get(), 0);
		assert_eq!(Balances::total_issuance(), 0);
	});
}

#[test]
#[should_panic(expected = "PoW payout digest is required")]
fn missing_payout_digest_is_rejected() {
	new_test_ext(true).execute_with(|| {
		System::set_block_number(1);
		MfcRewards::on_finalize(1);
	});
}

#[test]
#[should_panic(expected = "multiple PoW payout digests")]
fn duplicate_payout_digest_is_rejected() {
	new_test_ext(true).execute_with(|| {
		System::set_block_number(1);
		System::deposit_log(DigestItem::PreRuntime(POW_ENGINE_ID, payout_digest(42)));
		System::deposit_log(DigestItem::PreRuntime(POW_ENGINE_ID, payout_digest(42)));
		MfcRewards::on_finalize(1);
	});
}

#[test]
#[should_panic(expected = "invalid PoW payout digest")]
fn malformed_payout_digest_is_rejected() {
	new_test_ext(true).execute_with(|| {
		System::set_block_number(1);
		System::deposit_log(DigestItem::PreRuntime(POW_ENGINE_ID, vec![1, 2, 3]));
		MfcRewards::on_finalize(1);
	});
}

#[test]
fn payout_uses_canonical_block_state_only() {
	new_test_ext(true).execute_with(|| {
		finalize(1, 10);
		finalize(2, 20);
		assert_eq!(Obligations::<Test>::get(1).unwrap().pow_payout, account(10));
		assert_eq!(Obligations::<Test>::get(2).unwrap().pow_payout, account(20));
		finalize(3, 30);
		assert_eq!(
			Balances::free_balance(account(10)),
			split_subsidy(block_subsidy(0)).0 as u64
		);
		assert_eq!(Balances::free_balance(account(20)), 0);
		assert_eq!(Balances::free_balance(account(30)), 0);
	});
}

#[test]
fn compensation_constants_preserve_the_exact_cap() {
    assert_eq!(
        VALIDATOR_COMPENSATION_TRANCHE * VALIDATOR_COMPENSATION_TRANCHES as u128,
        VALIDATOR_COMPENSATION_CAP
    );
}

#[test]
fn compensation_pays_ten_exact_tranches_only_once() {
    new_test_ext(true).execute_with(|| {
        LegacyValidatorUnissuedTotal::<Test>::set(VALIDATOR_COMPENSATION_CAP as u64);
        System::set_block_number(5);
        assert_noop!(
            MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(1)), 10),
            Error::<Test>::UnauthorizedGovernance
        );
        assert_noop!(
            MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(42)), 5),
            Error::<Test>::CompensationNotReady
        );
        assert_ok!(MfcRewards::start_validator_compensation(
            RuntimeOrigin::signed(account(42)),
            10
        ));
        MfcRewards::on_initialize(9);
        assert_eq!(Balances::total_issuance(), 0);

        for tranche in 1..=VALIDATOR_COMPENSATION_TRANCHES {
            let block = 10 + u64::from(tranche - 1) * u64::from(VALIDATOR_COMPENSATION_INTERVAL);
            MfcRewards::on_initialize(block);
            let expected = VALIDATOR_COMPENSATION_TRANCHE * u128::from(tranche);
            assert_eq!(ValidatorCompensationPaid::<Test>::get(), expected as u64);
            assert_eq!(Balances::total_issuance(), expected as u64);
            assert_eq!(MintedTotal::<Test>::get(), expected as u64);
            assert_eq!(Balances::free_balance(account(99)), expected as u64);
            assert_eq!(
                LegacyValidatorUnissuedTotal::<Test>::get(),
                (VALIDATOR_COMPENSATION_CAP - expected) as u64
            );
            MfcRewards::on_initialize(block);
            assert_eq!(ValidatorCompensationPaid::<Test>::get(), expected as u64);
        }
        assert!(CompensationStopped::<Test>::get());
        assert_eq!(
            CompensationTranchesPaid::<Test>::get(),
            VALIDATOR_COMPENSATION_TRANCHES
        );
        MfcRewards::on_initialize(
            10 + u64::from(VALIDATOR_COMPENSATION_TRANCHES)
                * u64::from(VALIDATOR_COMPENSATION_INTERVAL),
        );
        assert_eq!(
            ValidatorCompensationPaid::<Test>::get(),
            VALIDATOR_COMPENSATION_CAP as u64
        );
        assert_noop!(
            MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(42)), 999_999),
            Error::<Test>::CompensationAlreadyStarted
        );
        assert_emission_invariant();
    });
}

#[test]
fn compensation_stop_blocks_all_future_tranches() {
    new_test_ext(true).execute_with(|| {
        LegacyValidatorUnissuedTotal::<Test>::set(VALIDATOR_COMPENSATION_CAP as u64);
        assert_ok!(MfcRewards::start_validator_compensation(
            RuntimeOrigin::signed(account(42)),
            10
        ));
        assert_ok!(MfcRewards::stop_validator_compensation(
            RuntimeOrigin::signed(account(42))
        ));
        MfcRewards::on_initialize(10);
        assert_eq!(ValidatorCompensationPaid::<Test>::get(), 0);
        assert_eq!(Balances::total_issuance(), 0);
        assert_eq!(
            LegacyValidatorUnissuedTotal::<Test>::get(),
            VALIDATOR_COMPENSATION_CAP as u64
        );
        assert_noop!(
            MfcRewards::stop_validator_compensation(RuntimeOrigin::signed(account(42))),
            Error::<Test>::CompensationNotReady
        );
    });
}

#[test]
fn compensation_requires_the_recorded_debt() {
    new_test_ext(true).execute_with(|| {
        assert_noop!(
            MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(42)), 10),
            Error::<Test>::InsufficientCompensationDebt
        );
    });
}

#[test]
fn debt_migration_is_idempotent_after_compensation_starts() {
    new_test_ext(true).execute_with(|| {
		let _ = <crate::migration::MigrateToV1<Test> as frame_support::traits::OnRuntimeUpgrade>::on_runtime_upgrade();
		LegacyValidatorUnissuedTotal::<Test>::set(VALIDATOR_COMPENSATION_CAP as u64);
		assert_ok!(MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(42)), 10));
		MfcRewards::on_initialize(10);
		let paid = ValidatorCompensationPaid::<Test>::get();
		let debt = LegacyValidatorUnissuedTotal::<Test>::get();
		let issuance = Balances::total_issuance();
		let _ = <crate::migration::MigrateToV1<Test> as frame_support::traits::OnRuntimeUpgrade>::on_runtime_upgrade();
		assert_eq!(ValidatorCompensationPaid::<Test>::get(), paid);
		assert_eq!(LegacyValidatorUnissuedTotal::<Test>::get(), debt);
		assert_eq!(Balances::total_issuance(), issuance);
	});
}

#[test]
fn mainnet_snapshot_migrates_to_the_exact_public_debt() {
    new_test_ext(true).execute_with(|| {
		ValidatorAccrued::<Test>::set(68_544_996_194_716_230);
		ValidatorPaid::<Test>::set(9_198_154_490_090_990);
		ValidatorCreditTotal::<Test>::set(0);
		ValidatorObligations::<Test>::insert(1, ValidatorObligation {
			amount: 79_908_675_798_960,
			set_id: 0,
		});
		let _ = <crate::migration::MigrateToV1<Test> as frame_support::traits::OnRuntimeUpgrade>::on_runtime_upgrade();
		assert_eq!(LegacyValidatorUnissuedTotal::<Test>::get(), VALIDATOR_COMPENSATION_CAP as u64);
		assert_ok!(MfcRewards::start_validator_compensation(RuntimeOrigin::signed(account(42)), 10));
		for tranche in 0..VALIDATOR_COMPENSATION_TRANCHES {
			MfcRewards::on_initialize(10 + u64::from(tranche) * u64::from(VALIDATOR_COMPENSATION_INTERVAL));
		}
		assert_eq!(Balances::total_issuance(), VALIDATOR_COMPENSATION_CAP as u64);
		assert_eq!(Balances::free_balance(account(99)), VALIDATOR_COMPENSATION_CAP as u64);
		assert_eq!(LegacyValidatorUnissuedTotal::<Test>::get(), 0);
		assert!(CompensationStopped::<Test>::get());
	});
}

const FOUR: [Ed25519Keyring; 4] = [
	Ed25519Keyring::Alice,
	Ed25519Keyring::Bob,
	Ed25519Keyring::Charlie,
	Ed25519Keyring::Dave,
];

/// A justification whose commit targets `target` while each signer precommits its own block,
/// with `ancestries` as the vote ancestry headers.
fn justification_with_votes(
	target: u64,
	round: u64,
	votes: &[(Ed25519Keyring, H256, u64)],
	ancestries: Vec<HeaderOf<Test>>,
) -> Vec<u8> {
	let precommits = votes
		.iter()
		.map(|(key, hash, number)| {
			let precommit = Precommit::new(*hash, *number);
			let payload = localized_payload(round, 0, &Message::Precommit(precommit.clone()));
			SignedPrecommit {
				precommit,
				signature: key.pair().sign(&payload).into(),
				id: authority(*key),
			}
		})
		.collect();
	let proof: GrandpaJustification<HeaderOf<Test>> = GrandpaJustification {
		round,
		commit: Commit { target_hash: target_hash(target), target_number: target, precommits },
		votes_ancestries: ancestries,
	};
	proof.encode()
}

/// A header on top of canonical block `parent`; `fork` makes sibling headers distinct.
fn child_header(parent: u64, fork: u8) -> HeaderOf<Test> {
	HeaderOf::<Test>::new(
		parent + 1,
		Default::default(),
		H256::repeat_byte(fork),
		target_hash(parent),
		Default::default(),
	)
}

fn register_four(payouts: [u64; 4]) {
	for (key, payout) in FOUR.iter().zip(payouts) {
		assert_ok!(register(*key, payout, 0));
	}
}

#[test]
fn shares_are_measured_against_the_whole_validator_set() {
	new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
		finalize(1, 42);
		register_four([50, 51, 52, 53]);
		finalize(2, 42);
		finalize(3, 42);
		let validator = split_subsidy(block_subsidy(0)).1 as u64;
		let treasury_before = Balances::free_balance(account(99));
		assert_ok!(release(1, justification(1, 7, &FOUR[..3])));
		for payout in [50, 51, 52] {
			assert_eq!(Balances::free_balance(account(payout)), validator / 4);
		}
		assert_eq!(Balances::free_balance(account(53)), 0);
		let release_info = ValidatorReleases::<Test>::get(1).unwrap();
		assert_eq!(release_info.paid, 3 * (validator / 4));
		assert_eq!(release_info.treasury_remainder, validator - 3 * (validator / 4));
		assert_eq!(
			Balances::free_balance(account(99)) - treasury_before,
			validator - 3 * (validator / 4)
		);
		assert_emission_invariant();
	});
}

#[test]
fn stripping_a_precommit_does_not_raise_any_share() {
	let paid_to = |signers: &[Ed25519Keyring]| {
		new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
			finalize(1, 42);
			register_four([50, 51, 52, 53]);
			finalize(2, 42);
			finalize(3, 42);
			assert_ok!(release(1, justification(1, 7, signers)));
			[50, 51, 52, 53].map(|payout| Balances::free_balance(account(payout)))
		})
	};
	let full = paid_to(&FOUR);
	let stripped = paid_to(&FOUR[..3]);
	assert_eq!(full[..3], stripped[..3]);
	assert_eq!(stripped[3], 0);
	assert!(full[3] > 0);
}

#[test]
fn precommits_above_the_commit_target_are_accepted() {
	new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
		finalize(1, 42);
		register_four([50, 51, 52, 53]);
		for block in 2..=4 {
			finalize(block, 42);
		}
		// One signer precommits the commit target, two precommit its child.
		let child = child_header(2, 1);
		let votes = [
			(Ed25519Keyring::Alice, target_hash(2), 2),
			(Ed25519Keyring::Bob, child.hash(), 3),
			(Ed25519Keyring::Charlie, child.hash(), 3),
		];
		assert_ok!(release(2, justification_with_votes(2, 7, &votes, vec![child])));
		assert_eq!(ValidatorReleases::<Test>::get(2).unwrap().signers, 3);
		assert_emission_invariant();
	});
}

#[test]
fn precommits_split_between_sibling_blocks_are_accepted() {
	new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
		finalize(1, 42);
		register_four([50, 51, 52, 53]);
		for block in 2..=4 {
			finalize(block, 42);
		}
		let left = child_header(2, 1);
		let right = child_header(2, 2);
		let votes = [
			(Ed25519Keyring::Alice, target_hash(2), 2),
			(Ed25519Keyring::Bob, left.hash(), 3),
			(Ed25519Keyring::Charlie, right.hash(), 3),
		];
		assert_ok!(release(2, justification_with_votes(2, 7, &votes, vec![left, right])));
		assert!(ValidatorReleases::<Test>::get(2).is_some());
	});
}

#[test]
fn a_commit_whose_votes_all_sit_above_its_target_is_rejected() {
	new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
		finalize(1, 42);
		register_four([50, 51, 52, 53]);
		for block in 2..=4 {
			finalize(block, 42);
		}
		// The precommit GHOST would be the child, not the named target.
		let child = child_header(2, 1);
		let votes: Vec<_> = FOUR[..3].iter().map(|key| (*key, child.hash(), 3)).collect();
		assert_noop!(
			release(2, justification_with_votes(2, 7, &votes, vec![child])),
			Error::<Test>::InvalidJustification
		);
	});
}

#[test]
fn repeated_and_unused_ancestry_headers_are_rejected() {
	new_test_ext_with_authorities(true, &FOUR).execute_with(|| {
		finalize(1, 42);
		register_four([50, 51, 52, 53]);
		for block in 2..=4 {
			finalize(block, 42);
		}
		let child = child_header(2, 1);
		let votes = [
			(Ed25519Keyring::Alice, target_hash(2), 2),
			(Ed25519Keyring::Bob, child.hash(), 3),
			(Ed25519Keyring::Charlie, child.hash(), 3),
		];
		assert_noop!(
			release(2, justification_with_votes(2, 7, &votes, vec![child.clone(), child.clone()])),
			Error::<Test>::UnusedAncestryHeaders
		);
		assert_noop!(
			release(
				2,
				justification_with_votes(2, 7, &votes, vec![child.clone(), child_header(2, 9)])
			),
			Error::<Test>::UnusedAncestryHeaders
		);
		assert_ok!(release(2, justification_with_votes(2, 7, &votes, vec![child])));
	});
}

fn governance_set(keys: &[Ed25519Keyring]) -> pallet_mfc_governance::GovernanceAuthorities {
	pallet_mfc_governance::GovernanceAuthorities::try_from(keys.iter().map(|key| (authority(*key), 1)).collect::<Vec<_>>()).unwrap()
}

// Audit H-02: the earlier transition test set CurrentSetId by hand. Here governance schedules the
// change, the runtime raises the set id itself, and the reward evidence follows the new set.
#[test]
fn h02_governance_rotation_moves_reward_evidence_to_the_new_set() {
	use Ed25519Keyring::*;
	new_test_ext(true).execute_with(|| {
		pallet_mfc_governance::GovernanceAccount::<Test>::put(account(42));
		finalize(1, 42);
		let next = governance_set(&[Charlie]);
		assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(account(42)), next.clone(), 1, None, 2));
		let id = pallet_mfc_governance::Proposal::<AccountId32, u64>::RotateGrandpa { next_authorities: next, in_blocks: 1, forced: None, execute_at: 2 }.id();
		finalize(2, 42);
		assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(account(7)), id));
		assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
		for block in 3..=6 {
			finalize(block, 42);
		}
		// Scheduled at 2, enacted at 3: block 3 is still finalized by the old set, 4 by the new one.
		assert_eq!(ValidatorObligations::<Test>::get(3).unwrap().set_id, 0);
		assert_eq!(ValidatorObligations::<Test>::get(4).unwrap().set_id, 1);
		assert_ok!(release(3, justification_for_set(3, 1, 0, &[Alice, Bob])));
		assert_noop!(release(4, justification_for_set(4, 1, 0, &[Alice, Bob])), Error::<Test>::UnknownValidator);
		assert_ok!(release(4, justification_for_set(4, 1, 1, &[Charlie])));
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(4));
		assert_emission_invariant();
	});
}

#[test]
fn emergency_recovery_follows_a_stall_seen_in_reward_evidence() {
	use Ed25519Keyring::*;
	new_test_ext_with_authorities(true, &[Alice, Bob, Charlie, Dave]).execute_with(|| {
		pallet_mfc_governance::GovernanceAccount::<Test>::put(account(42));
		let gov = || RuntimeOrigin::signed(account(42));
		for block in 1..=4 {
			finalize(block, 42);
		}
		assert_ok!(release(2, justification(2, 1, &[Alice, Bob, Charlie])));
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(2));
		// Two validators are gone: no new evidence. FinalityStallBlocks = 5 in the mock.
		for block in 5..=6 {
			finalize(block, 42);
		}
		assert_noop!(
			MfcGovernance::emergency_rotate_grandpa(gov(), governance_set(&[Alice, Bob]), 1, 2, 8),
			pallet_mfc_governance::Error::<Test>::FinalityNotStalled
		);
		finalize(7, 42);
		assert_ok!(MfcGovernance::emergency_rotate_grandpa(gov(), governance_set(&[Alice, Bob]), 1, 2, 8));
		let id = pallet_mfc_governance::Proposal::<AccountId32, u64>::EmergencyRotateGrandpa {
			next_authorities: governance_set(&[Alice, Bob]),
			delay: 1,
			best_finalized_block_number: 2,
			execute_at: 8,
		}.id();
		finalize(8, 42);
		assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(account(7)), id));
		let change = pallet_grandpa::PendingChange::<Test>::get().unwrap();
		assert_eq!(change.forced, Some(2));
		for block in 9..=12 {
			finalize(block, 42);
		}
		assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
		assert_eq!(pallet_grandpa::Authorities::<Test>::get().to_vec(), governance_set(&[Alice, Bob]).into_inner());
		// Enacted at 9; from block 10 the two remaining validators finalize alone with the new set id.
		assert_eq!(ValidatorObligations::<Test>::get(10).unwrap().set_id, 1);
		assert_ok!(release(10, justification_for_set(10, 1, 1, &[Alice, Bob])));
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(10));
		assert_emission_invariant();
	});
}

// A rotation whose block never became final is dropped by the nodes when a forced change comes: they go from
// set 0 to 1 once. Rewards must accept the forced set under id 1.
#[test]
fn recovery_from_a_rotation_that_never_became_final_keeps_rewards_going() {
	use Ed25519Keyring::*;
	new_test_ext_with_authorities(true, &[Alice, Bob, Charlie, Dave]).execute_with(|| {
		pallet_mfc_governance::GovernanceAccount::<Test>::put(account(42));
		let gov = || RuntimeOrigin::signed(account(42));
		for block in 1..=4 {
			finalize(block, 42);
		}
		assert_ok!(release(2, justification(2, 1, &[Alice, Bob, Charlie])));
		let next = governance_set(&[Alice, Bob, Eve, Ferdie]);
		assert_ok!(MfcGovernance::rotate_grandpa(gov(), next.clone(), 1, None, 5));
		let id = pallet_mfc_governance::Proposal::<AccountId32, u64>::RotateGrandpa { next_authorities: next.clone(), in_blocks: 1, forced: None, execute_at: 5 }.id();
		finalize(5, 42);
		assert_ok!(MfcGovernance::execute(gov(), id));
		// Eve and Ferdie never start: block 6 (the new set takes effect) and later ones are not final.
		for block in 6..=8 {
			finalize(block, 42);
		}
		assert_eq!(ValidatorSets::<Test>::get(1).unwrap().into_inner(), next.into_inner());
		let back = governance_set(&[Alice, Bob]);
		assert_ok!(MfcGovernance::emergency_rotate_grandpa(gov(), back.clone(), 1, 2, 9));
		let id = pallet_mfc_governance::Proposal::<AccountId32, u64>::EmergencyRotateGrandpa {
			next_authorities: back.clone(),
			delay: 1,
			best_finalized_block_number: 2,
			execute_at: 9,
		}.id();
		finalize(9, 42);
		assert_ok!(MfcGovernance::execute(gov(), id));
		for block in 10..=15 {
			finalize(block, 42);
		}
		assert_eq!(pallet_grandpa::CurrentSetId::<Test>::get(), 1);
		assert_eq!(ValidatorSets::<Test>::get(1).unwrap().into_inner(), back.into_inner());
		assert_eq!(ValidatorObligations::<Test>::get(12).unwrap().set_id, 1);
		assert_ok!(release(12, justification_for_set(12, 1, 1, &[Alice, Bob])));
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(12));
		assert_emission_invariant();
	});
}

#[test]
fn proven_finality_is_seeded_from_existing_releases() {
	use frame_support::traits::OnRuntimeUpgrade;
	new_test_ext(true).execute_with(|| {
		for block in 1..=4 {
			finalize(block, 42);
		}
		assert_ok!(release(2, justification(2, 1, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])));
		finalize(5, 42);
		assert_ok!(release(3, justification(3, 1, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob])));
		LatestProvenFinalized::<Test>::kill();
		let _ = crate::migration::SeedProvenFinality::<Test>::on_runtime_upgrade();
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(3));
		LatestProvenFinalized::<Test>::put(5);
		let _ = crate::migration::SeedProvenFinality::<Test>::on_runtime_upgrade();
		assert_eq!(LatestProvenFinalized::<Test>::get(), Some(5), "runs only once");
	});
}

// After the first GRANDPA rotation every reward used to wait as a credit until each validator
// registered its payout account again for the new set id.
#[test]
fn payout_carries_over_for_validators_staying_in_the_next_set() {
	use Ed25519Keyring::*;
	new_test_ext(true).execute_with(|| {
		pallet_mfc_governance::GovernanceAccount::<Test>::put(account(42));
		finalize(1, 42);
		assert_ok!(register(Alice, 100, 0));
		assert_ok!(register(Bob, 101, 0));
		let next = governance_set(&[Alice, Charlie]);
		assert_ok!(MfcGovernance::rotate_grandpa(RuntimeOrigin::signed(account(42)), next.clone(), 1, None, 2));
		let id = pallet_mfc_governance::Proposal::<AccountId32, u64>::RotateGrandpa { next_authorities: next, in_blocks: 1, forced: None, execute_at: 2 }.id();
		finalize(2, 42);
		assert_ok!(MfcGovernance::execute(RuntimeOrigin::signed(account(7)), id));
		for block in 3..=6 {
			finalize(block, 42);
		}
		assert_eq!(ValidatorPayouts::<Test>::get(1, authority(Alice)), Some(account(100)));
		assert_eq!(ValidatorPayouts::<Test>::get(1, authority(Bob)), None, "Bob left the set");
		assert_eq!(ValidatorPayouts::<Test>::get(1, authority(Charlie)), None, "Charlie never registered");
		assert!(System::events().iter().any(|record| matches!(
			&record.event,
			RuntimeEvent::MfcRewards(Event::ValidatorPayoutCarried { set_id: 1, authority: who, payout })
				if *who == authority(Alice) && *payout == account(100)
		)));
		let before = Balances::free_balance(account(100));
		assert_ok!(release(4, justification_for_set(4, 1, 1, &[Alice, Charlie])));
		assert!(Balances::free_balance(account(100)) > before, "Alice is paid without registering again");
		assert!(ValidatorCredits::<Test>::get(4, authority(Charlie)).is_some());
		assert!(ValidatorCredits::<Test>::get(4, authority(Alice)).is_none());
		assert_emission_invariant();
	});
}

// Audit I-02: a share below the existential deposit for a new account mints nothing. It goes to the
// Treasury instead of being counted as paid; a credit that cannot be paid stays claimable.
#[test]
fn shares_below_existential_deposit_are_not_counted_as_paid() {
	use Ed25519Keyring::*;
	new_test_ext(true).execute_with(|| {
		for block in 1..=4 {
			finalize(block, 42);
		}
		assert_ok!(register(Alice, 200, 0));
		let obligation = ValidatorObligations::<Test>::get(2).unwrap();
		let treasury_before = TreasuryPaid::<Test>::get();
		ExistentialDeposit::set(obligation.amount);
		assert_ok!(release(2, justification(2, 1, &[Alice, Bob])));
		assert_eq!(Balances::free_balance(account(200)), 0);
		assert_eq!(ValidatorPaid::<Test>::get(), 0);
		let bob_credit = ValidatorCredits::<Test>::get(2, authority(Bob)).unwrap().amount;
		assert_eq!(TreasuryPaid::<Test>::get() - treasury_before, obligation.amount - bob_credit);
		assert_emission_invariant();

		assert_ok!(register(Bob, 201, 0));
		assert_noop!(
			MfcRewards::claim_validator_credit(RuntimeOrigin::signed(account(1)), 2, authority(Bob)),
			Error::<Test>::PayoutBelowExistentialDeposit
		);
		ExistentialDeposit::set(1);
		assert_ok!(MfcRewards::claim_validator_credit(RuntimeOrigin::signed(account(1)), 2, authority(Bob)));
		assert_eq!(Balances::free_balance(account(201)), bob_credit);
		assert_emission_invariant();
	});
}

// Audit L-02: junk evidence with inflated counts used to be charged (and to occupy) the declared
// weight of 32 signature checks. Rejected before any signature check, it now costs only the work done.
#[test]
fn junk_release_is_charged_only_the_work_done() {
	new_test_ext(true).execute_with(|| {
		for block in 1..=4 {
			finalize(block, 42);
		}
		let declared = <crate::weights::SubstrateWeight<Test> as crate::weights::WeightInfo>::release_validator_reward(32, 64);
		let junk = vec![0u8; 200];
		let error = MfcRewards::release_validator_reward(RuntimeOrigin::signed(account(1)), 2, junk, 32, 64)
			.unwrap_err();
		assert_eq!(error.error, Error::<Test>::InvalidEvidenceEncoding.into());
		let actual = error.post_info.actual_weight.expect("refunded weight");
		assert_eq!(actual, <crate::weights::SubstrateWeight<Test> as crate::weights::WeightInfo>::release_validator_reward(0, 2));
		assert!(actual.ref_time() * 10 < declared.ref_time(), "{actual:?} vs {declared:?}");
		assert_eq!(error.post_info.pays_fee, frame_support::dispatch::Pays::Yes);

		// Valid encoding, wrong counts: also rejected before signature checks.
		let proof = justification(2, 1, &[Ed25519Keyring::Alice, Ed25519Keyring::Bob]);
		let error = MfcRewards::release_validator_reward(RuntimeOrigin::signed(account(1)), 2, proof.clone(), 32, 64)
			.unwrap_err();
		assert_eq!(error.error, Error::<Test>::EvidenceWeightMismatch.into());
		assert!(error.post_info.actual_weight.unwrap().ref_time() * 10 < declared.ref_time());

		// The honest release still succeeds and is free.
		assert_ok!(release(2, proof));
	});
}
