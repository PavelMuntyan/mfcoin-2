use crate::{mock::*, *};
use fips204::{
	ml_dsa_65,
	traits::{KeyGen, SerDes, Signer},
};
use frame_support::{assert_noop, assert_ok, dispatch::DispatchInfo, traits::fungible::InspectHold};
use sp_runtime::{
	traits::{DispatchTransaction, TxBaseImplication},
	transaction_validity::{
		InvalidTransaction,
		TransactionSource::{External, InBlock},
		TransactionValidityError,
	},
};

fn keypair(n: u8) -> (PqcPublicKey, ml_dsa_65::PrivateKey) {
	let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&[n; 32]);
	(PqcPublicKey::ml_dsa_65(&pk.into_bytes()).unwrap(), sk)
}

fn sign(sk: &ml_dsa_65::PrivateKey, ctx: &[u8], msg: &[u8]) -> PqcSignature {
	PqcSignature::ml_dsa_65(&sk.try_sign_with_seed(&[7; 32], msg, ctx).unwrap()).unwrap()
}

fn proof(who: u64, public: &PqcPublicKey, sk: &ml_dsa_65::PrivateKey) -> Box<PqcSignature> {
	Box::new(sign(sk, CONTEXT_BIND, &Pallet::<Test>::bind_message(&who, public)))
}

fn bind(who: u64, n: u8) -> ml_dsa_65::PrivateKey {
	let (public, sk) = keypair(n);
	let p = proof(who, &public, &sk);
	assert_ok!(Pqc::bind_pqc_key(RuntimeOrigin::signed(who), Box::new(public), p));
	sk
}

fn remark() -> RuntimeCall {
	RuntimeCall::System(frame_system::Call::remark { remark: b"hello".to_vec() })
}

/// The ML-DSA message for `call` as `validate_only` presents it (extension version 0, no later
/// extensions).
fn tx_sig(who: u64, call: &RuntimeCall, sk: &ml_dsa_65::PrivateKey) -> PqcSignature {
	let msg = transaction_message(&who, &TxBaseImplication((0u8, call)));
	sign(sk, CONTEXT_TX, &msg)
}

fn check(ext: CheckPqcSignature<Test>, who: u64, call: &RuntimeCall) -> Result<(), TransactionValidityError> {
	ext.validate_only(Some(who).into(), call, &DispatchInfo::default(), 0, External, 0).map(|_| ())
}

const BAD: TransactionValidityError = TransactionValidityError::Invalid(InvalidTransaction::BadProof);

#[test]
fn bind_holds_deposit_and_stores_key() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		let record = pallet::PqcKeys::<Test>::get(ALICE).unwrap();
		let deposit = Pallet::<Test>::deposit_for();
		assert_eq!(record.deposit, deposit);
		assert_eq!(Balances::balance_on_hold(&HoldReason::PqcKey.into(), &ALICE), deposit);
		// 10 + 1 per byte of the record's maximum encoded length.
		assert!(deposit > 1952 && deposit < 2100, "{deposit}");
	});
}

#[test]
fn bind_rejects_bad_proof_and_double_binding() {
	new_test_ext().execute_with(|| {
		let (public, sk) = keypair(1);
		// Proof made for another account.
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(BOB, &public, &sk)),
			Error::<Test>::BadProof
		);
		// Proof by another key.
		let (_, other) = keypair(2);
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &other)),
			Error::<Test>::BadProof
		);
		bind(ALICE, 1);
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::AlreadyBound
		);
	});
}

#[test]
fn bind_needs_funds_and_open_binding() {
	new_test_ext().execute_with(|| {
		let (public, sk) = keypair(1);
		assert!(Pqc::bind_pqc_key(RuntimeOrigin::signed(POOR), Box::new(public.clone()), proof(POOR, &public, &sk)).is_err());
		assert_noop!(Pqc::set_binding_closed(RuntimeOrigin::signed(ALICE), true), sp_runtime::DispatchError::BadOrigin);
		assert_ok!(Pqc::set_binding_closed(RuntimeOrigin::root(), true));
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::BindingClosed
		);
		// The governance account can switch it directly.
		assert_ok!(Pqc::set_binding_closed(RuntimeOrigin::signed(GOVERNANCE), false));
		assert_ok!(Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)));
		assert_ok!(Pqc::set_binding_closed(RuntimeOrigin::signed(GOVERNANCE), true));
		assert!(BindingClosed::<Test>::get());
	});
}

#[test]
fn binding_starts_closed_when_a_runtime_upgrade_adds_the_pallet() {
	// No pallet genesis: the state a live network has right after the upgrade that adds it.
	use sp_runtime::BuildStorage;
	let mut t = frame_system::GenesisConfig::<Test>::default().build_storage().unwrap();
	pallet_balances::GenesisConfig::<Test> { balances: vec![(ALICE, 1_000_000)], ..Default::default() }
		.assimilate_storage(&mut t)
		.unwrap();
	sp_io::TestExternalities::new(t).execute_with(|| {
		System::set_block_number(1);
		use frame_support::traits::{BeforeAllRuntimeMigrations, GetStorageVersion, StorageVersion};
		// FRAME initialises the version of a newly added pallet before any runtime migration.
		assert_eq!(Pqc::on_chain_storage_version(), StorageVersion::new(0));
		<Pqc as BeforeAllRuntimeMigrations>::before_all_runtime_migrations();
		assert_eq!(Pqc::on_chain_storage_version(), StorageVersion::new(1));
		assert_eq!(Pqc::in_code_storage_version(), StorageVersion::new(1));

		assert!(BindingClosed::<Test>::get());
		let (public, sk) = keypair(1);
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::BindingClosed
		);
		assert_ok!(Pqc::set_binding_closed(RuntimeOrigin::signed(GOVERNANCE), false));
		assert!(!BindingClosed::<Test>::get());
		assert_ok!(Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)));
	});
}

#[test]
fn genesis_can_open_binding_for_development_chains() {
	use frame_support::traits::{GetStorageVersion, StorageVersion};
	use sp_runtime::BuildStorage;
	let build = |binding_open| {
		RuntimeGenesisConfig {
			pqc: crate::GenesisConfig { binding_open, ..Default::default() },
			..Default::default()
		}
		.build_storage()
		.unwrap()
	};
	sp_io::TestExternalities::new(build(true)).execute_with(|| {
		assert!(!BindingClosed::<Test>::get());
		assert_eq!(Pqc::on_chain_storage_version(), StorageVersion::new(1));
	});
	sp_io::TestExternalities::new(build(false)).execute_with(|| {
		assert!(BindingClosed::<Test>::get());
	});
}

#[test]
fn rotate_and_unbind() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		let (new_public, new_sk) = keypair(2);
		assert_ok!(Pqc::rotate_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(new_public.clone()), proof(ALICE, &new_public, &new_sk)));
		assert_eq!(pallet::PqcKeys::<Test>::get(ALICE).unwrap().public, new_public);
		assert_ok!(Pqc::unbind_pqc_key(RuntimeOrigin::signed(ALICE)));
		assert!(pallet::PqcKeys::<Test>::get(ALICE).is_none());
		assert_eq!(Balances::balance_on_hold(&HoldReason::PqcKey.into(), &ALICE), 0);
		assert_noop!(Pqc::unbind_pqc_key(RuntimeOrigin::signed(ALICE)), Error::<Test>::NotBound);
	});
}

#[test]
fn legacy_account_accepts_only_legacy_transactions() {
	new_test_ext().execute_with(|| {
		let call = remark();
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &call), Ok(()));
		let (_, sk) = keypair(1);
		let hybrid = || CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk));
		// In a block: invalid, the binding has to come first.
		let in_block = hybrid().validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, InBlock, 0);
		assert_eq!(in_block.map(|_| ()), Err(BAD));
		// In the pool: kept, waiting for the binding's tag.
		let (valid, ..) = hybrid().validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0).unwrap();
		assert_eq!(valid.requires, vec![extension::bound_tag(&ALICE)]);
	});
}

#[test]
fn bind_provides_the_tag_hybrid_requires() {
	new_test_ext().execute_with(|| {
		let (public, sk) = keypair(1);
		let call = RuntimeCall::Pqc(Call::bind_pqc_key { public: Box::new(public.clone()), proof: proof(ALICE, &public, &sk) });
		let (valid, ..) = CheckPqcSignature::<Test>::legacy()
			.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0)
			.unwrap();
		assert_eq!(valid.provides, vec![extension::bound_tag(&ALICE)]);
		// Other legacy transactions provide nothing extra.
		let (valid, ..) = CheckPqcSignature::<Test>::legacy()
			.validate_only(Some(ALICE).into(), &remark(), &DispatchInfo::default(), 0, External, 0)
			.unwrap();
		assert!(valid.provides.is_empty());
	});
}

#[test]
fn hybrid_account_needs_a_valid_pqc_signature() {
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		let call = remark();
		// Classical signature only.
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &call), Err(BAD));
		// Correct hybrid signature.
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &call, &sk)), ALICE, &call), Ok(()));
		// Signature over a different call.
		let other = RuntimeCall::System(frame_system::Call::remark { remark: b"bye".to_vec() });
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &other, &sk)), ALICE, &call), Err(BAD));
		// Signature for another account (BOB is legacy, so use the message for BOB with ALICE's key).
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(BOB, &call, &sk)), ALICE, &call), Err(BAD));
		// Signature by an unbound key.
		let (_, other_sk) = keypair(9);
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &call, &other_sk)), ALICE, &call), Err(BAD));
		// Wrong context: a proof-of-possession style signature over the same message.
		let msg = transaction_message(&ALICE, &TxBaseImplication((0u8, &call)));
		assert_eq!(check(CheckPqcSignature::hybrid(sign(&sk, CONTEXT_BIND, &msg)), ALICE, &call), Err(BAD));
		// Every single-bit flip of the signature is rejected (sampled).
		let PqcSignature::MlDsa65(good) = tx_sig(ALICE, &call, &sk);
		for i in (0..ML_DSA_65_SIGNATURE * 8).step_by(97) {
			let mut bad = good.clone();
			bad[i / 8] ^= 1 << (i % 8);
			assert_eq!(check(CheckPqcSignature::hybrid(PqcSignature::MlDsa65(bad)), ALICE, &call), Err(BAD), "bit {i}");
		}
		// A truncated signature decodes as a bounded vector but must not verify.
		let mut short = good.clone().into_inner();
		short.pop();
		assert_eq!(check(CheckPqcSignature::hybrid(PqcSignature::MlDsa65(short.try_into().unwrap())), ALICE, &call), Err(BAD));
	});
}

#[test]
fn unsigned_origin_is_not_affected() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		let call = remark();
		let r = CheckPqcSignature::<Test>::legacy().validate_only(None.into(), &call, &DispatchInfo::default(), 0, External, 0);
		// No signer: the extension passes; other extensions decide about unsigned transactions.
		assert!(!matches!(r, Err(TransactionValidityError::Invalid(InvalidTransaction::BadProof))));
	});
}

#[test]
fn encoding_sizes() {
	use codec::Encode;
	assert_eq!(CheckPqcSignature::<Test>::legacy().encode().len(), 1);
	let (_, sk) = keypair(1);
	// Option tag + enum variant + compact length (2 bytes for 3,309) + signature.
	assert_eq!(CheckPqcSignature::<Test>::hybrid(sign(&sk, CONTEXT_TX, b"x")).encode().len(), 1 + 1 + 2 + ML_DSA_65_SIGNATURE);
}

fn events() -> Vec<Event<Test>> {
	System::events()
		.into_iter()
		.filter_map(|r| if let RuntimeEvent::Pqc(e) = r.event { Some(e) } else { None })
		.collect()
}

#[test]
fn recovery_unbind_waits_for_the_delay_and_releases_the_deposit() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		let free = Balances::free_balance(ALICE);
		assert_noop!(Pqc::finish_unbind(RuntimeOrigin::signed(ALICE)), Error::<Test>::NoPendingUnbind);
		assert_ok!(Pqc::request_unbind(RuntimeOrigin::signed(ALICE)));
		assert_eq!(pallet::PendingUnbind::<Test>::get(ALICE), Some(1 + UNBIND_DELAY));
		assert!(events().contains(&Event::UnbindRequested { who: ALICE, executable_at: 1 + UNBIND_DELAY }));
		assert_noop!(Pqc::request_unbind(RuntimeOrigin::signed(ALICE)), Error::<Test>::UnbindPending);
		// Still hybrid during the delay.
		System::set_block_number(UNBIND_DELAY);
		assert_noop!(Pqc::finish_unbind(RuntimeOrigin::signed(ALICE)), Error::<Test>::UnbindTooEarly);
		assert!(pallet::PqcKeys::<Test>::contains_key(ALICE));
		System::set_block_number(1 + UNBIND_DELAY);
		assert_ok!(Pqc::finish_unbind(RuntimeOrigin::signed(ALICE)));
		assert!(!pallet::PqcKeys::<Test>::contains_key(ALICE));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		assert_eq!(Balances::balance_on_hold(&HoldReason::PqcKey.into(), &ALICE), 0);
		assert_eq!(Balances::free_balance(ALICE), free + Pallet::<Test>::deposit_for());
		assert!(events().contains(&Event::KeyUnbound { who: ALICE }));
	});
}

#[test]
fn recovery_unbind_needs_a_bound_key() {
	new_test_ext().execute_with(|| {
		assert_noop!(Pqc::request_unbind(RuntimeOrigin::signed(BOB)), Error::<Test>::NotBound);
		assert_noop!(Pqc::cancel_unbind(RuntimeOrigin::signed(BOB)), Error::<Test>::NoPendingUnbind);
	});
}

#[test]
fn the_owner_stops_a_recovery_unbind_with_the_pqc_key() {
	new_test_ext().execute_with(|| {
		// cancel_unbind
		bind(ALICE, 1);
		assert_ok!(Pqc::request_unbind(RuntimeOrigin::signed(ALICE)));
		assert_ok!(Pqc::cancel_unbind(RuntimeOrigin::signed(ALICE)));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		assert!(events().contains(&Event::UnbindCancelled { who: ALICE }));
		System::set_block_number(1 + UNBIND_DELAY);
		assert_noop!(Pqc::finish_unbind(RuntimeOrigin::signed(ALICE)), Error::<Test>::NoPendingUnbind);
		assert!(pallet::PqcKeys::<Test>::contains_key(ALICE));

		// A rotation also cancels: the attacker cannot finish against the new key.
		assert_ok!(Pqc::request_unbind(RuntimeOrigin::signed(ALICE)));
		let (public, sk) = keypair(2);
		let p = proof(ALICE, &public, &sk);
		assert_ok!(Pqc::rotate_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public), p));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));

		// And a normal unbind leaves no pending entry behind.
		assert_ok!(Pqc::request_unbind(RuntimeOrigin::signed(ALICE)));
		assert_ok!(Pqc::unbind_pqc_key(RuntimeOrigin::signed(ALICE)));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		bind(ALICE, 3);
		System::set_block_number(10 * UNBIND_DELAY);
		assert_noop!(Pqc::finish_unbind(RuntimeOrigin::signed(ALICE)), Error::<Test>::NoPendingUnbind);
	});
}

#[test]
fn only_the_recovery_calls_skip_the_pqc_signature() {
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		let request = RuntimeCall::Pqc(Call::request_unbind {});
		let finish = RuntimeCall::Pqc(Call::finish_unbind {});
		let cancel = RuntimeCall::Pqc(Call::cancel_unbind {});
		let unbind = RuntimeCall::Pqc(Call::unbind_pqc_key {});
		assert_ok!(check(CheckPqcSignature::legacy(), ALICE, &request));
		assert_ok!(check(CheckPqcSignature::legacy(), ALICE, &finish));
		// Cancelling proves the key is not lost, so it must be hybrid; so must everything else.
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &cancel), Err(BAD));
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &unbind), Err(BAD));
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &remark()), Err(BAD));
		assert_ok!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &cancel, &sk)), ALICE, &cancel));
		// A hybrid request is fine too, but a wrong signature is not.
		assert_ok!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &request, &sk)), ALICE, &request));
		let (_, other) = keypair(9);
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &request, &other)), ALICE, &request), Err(BAD));
		// Also inside a block.
		let in_block = |call: &RuntimeCall| {
			CheckPqcSignature::<Test>::legacy()
				.validate_only(Some(ALICE).into(), call, &DispatchInfo::default(), 0, InBlock, 0)
				.map(|_| ())
		};
		assert_ok!(in_block(&request));
		assert_eq!(in_block(&remark()), Err(BAD));
	});
}
