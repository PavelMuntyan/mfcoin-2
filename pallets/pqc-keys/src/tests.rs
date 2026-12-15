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
	assert_ok!(Pqc::bind_pqc_key(signed(who), Box::new(public), p));
	sk
}

/// A signed origin for a direct call, as if `who` had signed the transaction: sets
/// `OuterSigner` the way `CheckPqcSignature::prepare` does.
fn signed(who: u64) -> RuntimeOrigin {
	pallet::OuterSigner::<Test>::put(who);
	RuntimeOrigin::signed(who)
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

/// The two halves as a runtime places them: `CheckPqcSignature` records the check and
/// `VerifyPqcSignature` (here around an empty extension) verifies it.
type Pair = (CheckPqcSignature<Test>, VerifyPqcSignature<Test, ()>);

fn pair(ext: CheckPqcSignature<Test>) -> Pair {
	(ext, ().into())
}

fn check(ext: CheckPqcSignature<Test>, who: u64, call: &RuntimeCall) -> Result<(), TransactionValidityError> {
	pair(ext).validate_only(Some(who).into(), call, &DispatchInfo::default(), 0, External, 0).map(|_| ())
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
		let o = signed(ALICE);
		assert_noop!(
			Pqc::bind_pqc_key(o, Box::new(public.clone()), proof(BOB, &public, &sk)),
			Error::<Test>::BadProof
		);
		// Proof by another key.
		let (_, other) = keypair(2);
		let o = signed(ALICE);
		assert_noop!(
			Pqc::bind_pqc_key(o, Box::new(public.clone()), proof(ALICE, &public, &other)),
			Error::<Test>::BadProof
		);
		bind(ALICE, 1);
		let o = signed(ALICE);
		assert_noop!(
			Pqc::bind_pqc_key(o, Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::AlreadyBound
		);
	});
}

#[test]
fn bind_needs_funds_and_open_binding() {
	new_test_ext().execute_with(|| {
		let (public, sk) = keypair(1);
		assert!(Pqc::bind_pqc_key(signed(POOR), Box::new(public.clone()), proof(POOR, &public, &sk)).is_err());
		let o = signed(ALICE);
		assert_noop!(Pqc::set_binding_closed(o, true), sp_runtime::DispatchError::BadOrigin);
		assert_ok!(Pqc::set_binding_closed(RuntimeOrigin::root(), true));
		let o = signed(ALICE);
		assert_noop!(
			Pqc::bind_pqc_key(o, Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::BindingClosed
		);
		// The governance account can switch it directly.
		assert_ok!(Pqc::set_binding_closed(signed(GOVERNANCE), false));
		assert_ok!(Pqc::bind_pqc_key(signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)));
		assert_ok!(Pqc::set_binding_closed(signed(GOVERNANCE), true));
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
		let o = signed(ALICE);
		assert_noop!(
			Pqc::bind_pqc_key(o, Box::new(public.clone()), proof(ALICE, &public, &sk)),
			Error::<Test>::BindingClosed
		);
		assert_ok!(Pqc::set_binding_closed(signed(GOVERNANCE), false));
		assert!(!BindingClosed::<Test>::get());
		assert_ok!(Pqc::bind_pqc_key(signed(ALICE), Box::new(public.clone()), proof(ALICE, &public, &sk)));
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
		assert_ok!(Pqc::rotate_pqc_key(signed(ALICE), Box::new(new_public.clone()), proof(ALICE, &new_public, &new_sk)));
		assert_eq!(pallet::PqcKeys::<Test>::get(ALICE).unwrap().public, new_public);
		assert_ok!(Pqc::unbind_pqc_key(signed(ALICE)));
		assert!(pallet::PqcKeys::<Test>::get(ALICE).is_none());
		assert_eq!(Balances::balance_on_hold(&HoldReason::PqcKey.into(), &ALICE), 0);
		let o = signed(ALICE);
		assert_noop!(Pqc::unbind_pqc_key(o), Error::<Test>::NotBound);
	});
}

#[test]
fn legacy_account_accepts_only_legacy_transactions() {
	new_test_ext().execute_with(|| {
		let call = remark();
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &call), Ok(()));
		let (_, sk) = keypair(1);
		// Spec 1.1 (H01): a hybrid transaction before the binding is invalid everywhere, in the
		// pool as well as in a block, and nothing waits on a tag.
		for source in [External, InBlock] {
			let r = pair(CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk)))
				.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, source, 0);
			assert_eq!(r.map(|_| ()), Err(BAD));
		}
		let (public, sk) = keypair(1);
		let bind = RuntimeCall::Pqc(Call::bind_pqc_key { public: Box::new(public.clone()), proof: proof(ALICE, &public, &sk) });
		let (valid, ..) = CheckPqcSignature::<Test>::legacy()
			.validate_only(Some(ALICE).into(), &bind, &DispatchInfo::default(), 0, External, 0)
			.unwrap();
		assert!(valid.provides.is_empty() && valid.requires.is_empty());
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
		let o = signed(ALICE);
		assert_noop!(Pqc::finish_unbind(o), Error::<Test>::NoPendingUnbind);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		assert_eq!(pallet::PendingUnbind::<Test>::get(ALICE), Some(1 + UNBIND_DELAY));
		assert!(events().contains(&Event::UnbindRequested { who: ALICE, executable_at: 1 + UNBIND_DELAY }));
		let o = signed(ALICE);
		assert_noop!(Pqc::request_unbind(o), Error::<Test>::UnbindPending);
		// Still hybrid during the delay.
		System::set_block_number(UNBIND_DELAY);
		let o = signed(ALICE);
		assert_noop!(Pqc::finish_unbind(o), Error::<Test>::UnbindTooEarly);
		assert!(pallet::PqcKeys::<Test>::contains_key(ALICE));
		System::set_block_number(1 + UNBIND_DELAY);
		assert_ok!(Pqc::finish_unbind(signed(ALICE)));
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
		let o = signed(BOB);
		assert_noop!(Pqc::request_unbind(o), Error::<Test>::NotBound);
		let o = signed(BOB);
		assert_noop!(Pqc::cancel_unbind(o), Error::<Test>::NoPendingUnbind);
	});
}

#[test]
fn the_owner_stops_a_recovery_unbind_with_the_pqc_key() {
	new_test_ext().execute_with(|| {
		// cancel_unbind
		bind(ALICE, 1);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		assert_ok!(Pqc::cancel_unbind(signed(ALICE)));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		assert!(events().contains(&Event::UnbindCancelled { who: ALICE }));
		System::set_block_number(1 + UNBIND_DELAY);
		let o = signed(ALICE);
		assert_noop!(Pqc::finish_unbind(o), Error::<Test>::NoPendingUnbind);
		assert!(pallet::PqcKeys::<Test>::contains_key(ALICE));

		// A rotation also cancels: the attacker cannot finish against the new key.
		System::set_block_number(2 * UNBIND_DELAY);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		let (public, sk) = keypair(2);
		let p = proof(ALICE, &public, &sk);
		assert_ok!(Pqc::rotate_pqc_key(signed(ALICE), Box::new(public), p));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));

		// And a normal unbind leaves no pending entry behind.
		System::set_block_number(3 * UNBIND_DELAY);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		assert_ok!(Pqc::unbind_pqc_key(signed(ALICE)));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		bind(ALICE, 3);
		System::set_block_number(10 * UNBIND_DELAY);
		let o = signed(ALICE);
		assert_noop!(Pqc::finish_unbind(o), Error::<Test>::NoPendingUnbind);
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
		let recovery_off = RuntimeCall::Pqc(Call::set_recovery_allowed { allowed: false });
		assert_ok!(check(CheckPqcSignature::legacy(), ALICE, &request));
		// Cancelling proves the key is not lost, so it must be hybrid; so must everything else.
		for call in [&cancel, &unbind, &recovery_off, &remark()] {
			assert_eq!(check(CheckPqcSignature::legacy(), ALICE, call), Err(BAD));
		}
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
		// Nothing pending: a classical finish would fail, so it is not valid at all.
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &finish), Err(BAD));
	});
}

/// C01: the Sr25519 key alone gets exactly one valid transaction per recovery step. Every other
/// classical transaction is invalid, so it can never be included and never pay a fee or tip.
#[test]
fn classical_recovery_calls_are_valid_only_when_they_would_succeed() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		let request = RuntimeCall::Pqc(Call::request_unbind {});
		let finish = RuntimeCall::Pqc(Call::finish_unbind {});
		let legacy = |call: &RuntimeCall| check(CheckPqcSignature::legacy(), ALICE, call);
		assert_ok!(legacy(&request));
		assert_eq!(legacy(&finish), Err(BAD));
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		// During the whole delay neither call is valid: no repeated request, no early finish.
		for n in [1, 2, UNBIND_DELAY / 2, UNBIND_DELAY] {
			System::set_block_number(n);
			assert_eq!(legacy(&request), Err(BAD), "block {n}");
			assert_eq!(legacy(&finish), Err(BAD), "block {n}");
		}
		System::set_block_number(1 + UNBIND_DELAY);
		assert_ok!(legacy(&finish));
		assert_eq!(legacy(&request), Err(BAD));
	});
}

#[test]
fn recovery_calls_are_feeless_only_when_valid() {
	use frame_support::dispatch::CheckIfFeeless;
	new_test_ext().execute_with(|| {
		let request = RuntimeCall::Pqc(Call::request_unbind {});
		let finish = RuntimeCall::Pqc(Call::finish_unbind {});
		let o = RuntimeOrigin::signed(ALICE);
		// Not bound: a request would fail, so it pays like any failing transaction.
		assert!(!request.is_feeless(&o));
		bind(ALICE, 1);
		assert!(request.is_feeless(&o));
		assert!(!finish.is_feeless(&o));
		assert!(!remark().is_feeless(&o));
		assert!(!RuntimeCall::Pqc(Call::cancel_unbind {}).is_feeless(&o));
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		assert!(!request.is_feeless(&o));
		assert!(!finish.is_feeless(&o));
		System::set_block_number(1 + UNBIND_DELAY);
		assert!(finish.is_feeless(&o));
		// Another account's state does not make BOB's call free.
		assert!(!finish.is_feeless(&RuntimeOrigin::signed(BOB)));
	});
}

#[test]
fn a_cancelled_request_starts_a_cooldown() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		System::set_block_number(5);
		assert_ok!(Pqc::cancel_unbind(signed(ALICE)));
		assert_eq!(pallet::NextUnbindRequest::<Test>::get(ALICE), Some(5 + UNBIND_COOLDOWN));
		System::set_block_number(4 + UNBIND_COOLDOWN);
		let o = signed(ALICE);
		assert_noop!(Pqc::request_unbind(o), Error::<Test>::UnbindCooldown);
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &RuntimeCall::Pqc(Call::request_unbind {})), Err(BAD));
		System::set_block_number(5 + UNBIND_COOLDOWN);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		// Unbinding clears the cooldown with the rest of the account's state.
		assert_ok!(Pqc::unbind_pqc_key(signed(ALICE)));
		assert!(!pallet::NextUnbindRequest::<Test>::contains_key(ALICE));
	});
}

#[test]
fn the_owner_can_switch_recovery_off() {
	new_test_ext().execute_with(|| {
		let o = signed(ALICE);
		assert_noop!(Pqc::set_recovery_allowed(o, false), Error::<Test>::NotBound);
		bind(ALICE, 1);
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		// Switching off cancels the pending request.
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), false));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		assert!(events().contains(&Event::UnbindCancelled { who: ALICE }));
		assert!(events().contains(&Event::RecoveryAllowedSet { who: ALICE, allowed: false }));
		// Long after any cooldown, a classical request is still neither valid nor possible.
		System::set_block_number(10 * UNBIND_DELAY);
		let request = RuntimeCall::Pqc(Call::request_unbind {});
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &request), Err(BAD));
		let o = signed(ALICE);
		assert_noop!(Pqc::request_unbind(o), Error::<Test>::RecoveryDisabled);
		// Back on.
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), true));
		assert_ok!(check(CheckPqcSignature::legacy(), ALICE, &request));
		// Off again, then unbind: a later binding starts with recovery on.
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), false));
		assert_ok!(Pqc::unbind_pqc_key(signed(ALICE)));
		assert!(!pallet::RecoveryDisabled::<Test>::contains_key(ALICE));
	});
}

/// H03: the pallet's calls act only for the account that signed the transaction.
#[test]
fn calls_must_come_from_the_transaction_signer() {
	use sp_runtime::traits::DispatchTransaction;
	new_test_ext().execute_with(|| {
		let (public, sk) = keypair(1);
		let p = proof(ALICE, &public, &sk);
		// No signer recorded (a call dispatched by something other than a transaction).
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), p.clone()),
			Error::<Test>::MustBeDirectSigner
		);
		// BOB signed, the call runs as ALICE: a multisig, proxy or derivative account.
		pallet::OuterSigner::<Test>::put(BOB);
		assert_noop!(
			Pqc::bind_pqc_key(RuntimeOrigin::signed(ALICE), Box::new(public.clone()), p.clone()),
			Error::<Test>::MustBeDirectSigner
		);
		pallet::OuterSigner::<Test>::kill();

		// Through the extension: prepare records the signer, post_dispatch clears it.
		let call = RuntimeCall::Pqc(Call::bind_pqc_key { public: Box::new(public), proof: p });
		let r = CheckPqcSignature::<Test>::legacy().dispatch_transaction(Some(ALICE).into(), call, &DispatchInfo::default(), 0, 0);
		assert_ok!(r.expect("valid").map(|_| ()).map_err(|e| e.error));
		assert!(pallet::PqcKeys::<Test>::contains_key(ALICE));
		assert!(pallet::OuterSigner::<Test>::get().is_none());

		// Also cleared when the call fails.
		let call = RuntimeCall::Pqc(Call::cancel_unbind {});
		let ext = pair(CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk)));
		let r = ext.dispatch_transaction(Some(ALICE).into(), call, &DispatchInfo::default(), 0, 0);
		assert!(r.expect("valid").is_err());
		assert!(pallet::OuterSigner::<Test>::get().is_none());
	});
}

/// L04: the bind and rotate events carry the hash of the new key, so monitors can tell which
/// key an account holds without reading storage.
#[test]
fn key_events_carry_the_key_hash() {
	use codec::Encode;
	new_test_ext().execute_with(|| {
		let (public, _) = keypair(1);
		bind(ALICE, 1);
		let hash = sp_io::hashing::blake2_256(&public.encode());
		assert!(events().iter().any(|e| matches!(e, Event::KeyBound { who: ALICE, public_key_hash, .. } if *public_key_hash == hash)));
		let (next, sk) = keypair(2);
		let p = proof(ALICE, &next, &sk);
		assert_ok!(Pqc::rotate_pqc_key(signed(ALICE), Box::new(next.clone()), p));
		let hash = sp_io::hashing::blake2_256(&next.encode());
		assert!(events().contains(&Event::KeyRotated { who: ALICE, public_key_hash: hash }));
	});
}

/// An extension that rejects every transaction as stale, like `CheckNonce` with an old nonce.
#[derive(codec::Encode, codec::Decode, codec::DecodeWithMemTracking, Clone, Eq, PartialEq, scale_info::TypeInfo, Debug)]
struct RejectStale;

impl sp_runtime::traits::TransactionExtension<RuntimeCall> for RejectStale {
	const IDENTIFIER: &'static str = "RejectStale";
	type Implicit = ();
	type Val = ();
	type Pre = ();
	fn weight(&self, _: &RuntimeCall) -> frame_support::weights::Weight {
		frame_support::weights::Weight::zero()
	}
	fn validate(
		&self,
		_: RuntimeOrigin,
		_: &RuntimeCall,
		_: &DispatchInfo,
		_: usize,
		_: (),
		_: &impl sp_runtime::traits::Implication,
		_: frame_support::pallet_prelude::TransactionSource,
	) -> sp_runtime::traits::ValidateResult<(), RuntimeCall> {
		Err(InvalidTransaction::Stale.into())
	}
	sp_runtime::impl_tx_ext_default!(RuntimeCall; prepare);
}

/// H02: the ML-DSA verification runs after the wrapped extension. A hybrid transaction that the
/// cheap checks reject (here: stale) is refused with their error, whatever its ML-DSA signature,
/// so a forged or garbage signature costs the node no verification.
#[test]
fn h02_ml_dsa_is_verified_after_the_wrapped_check() {
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		let call = remark();
		let (_, other) = keypair(9);
		for sig in [tx_sig(ALICE, &call, &sk), tx_sig(ALICE, &call, &other)] {
			let ext: (CheckPqcSignature<Test>, VerifyPqcSignature<Test, RejectStale>) =
				(CheckPqcSignature::hybrid(sig), RejectStale.into());
			let r = ext.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0);
			assert_eq!(r.map(|_| ()), Err(InvalidTransaction::Stale.into()));
		}
		// With a wrapped check that passes, the bad signature is refused and nothing stays pending.
		assert_eq!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &call, &other)), ALICE, &call), Err(BAD));
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
		assert_ok!(check(CheckPqcSignature::hybrid(tx_sig(ALICE, &call, &sk)), ALICE, &call));
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
	});
}

/// H02 fail-safe: a runtime that places `CheckPqcSignature` without `VerifyPqcSignature` cannot
/// apply a hybrid transaction, even one with a valid signature: `prepare` finds the check still
/// pending and refuses it.
#[test]
fn h02_a_runtime_without_the_verifier_applies_no_hybrid_transaction() {
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		pallet::OuterSigner::<Test>::kill(); // left by the test helper
		let call = remark();
		let r = CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk))
			.dispatch_transaction(Some(ALICE).into(), call, &DispatchInfo::default(), 0, 0);
		assert_eq!(r.map(|_| ()), Err(BAD));
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
		assert!(pallet::OuterSigner::<Test>::get().is_none());
	});
}

/// H02: `on_finalize` removes a check left by a transaction whose validation stopped early.
#[test]
fn h02_on_finalize_clears_a_pending_check() {
	use frame_support::traits::Hooks;
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		let call = remark();
		let ext: (CheckPqcSignature<Test>, VerifyPqcSignature<Test, RejectStale>) =
			(CheckPqcSignature::hybrid(tx_sig(ALICE, &call, &sk)), RejectStale.into());
		assert!(ext.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0).is_err());
		// V11-05: `VerifyPqcSignature` takes the check before the payment check refuses.
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
		// A check left by a validation that stopped before `VerifyPqcSignature` is cleared at the
		// end of the block.
		assert!(CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk))
			.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0)
			.is_ok());
		assert!(pallet::PendingPqcVerification::<Test>::get().is_some());
		Pqc::on_finalize(1);
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
	});
}

/// V11-05: a check left behind in the same overlay, without a rollback, never reaches the next
/// transaction: `CheckPqcSignature` clears it first, so a legacy transaction of another account is
/// not refused because of it.
#[test]
fn v11_05_a_leftover_check_does_not_reach_the_next_transaction() {
	new_test_ext().execute_with(|| {
		let sk = bind(ALICE, 1);
		let call = remark();
		// Validation of Alice's hybrid transaction stops after `CheckPqcSignature`.
		assert!(CheckPqcSignature::<Test>::hybrid(tx_sig(ALICE, &call, &sk))
			.validate_only(Some(ALICE).into(), &call, &DispatchInfo::default(), 0, External, 0)
			.is_ok());
		assert!(pallet::PendingPqcVerification::<Test>::get().is_some());
		// Bob's legacy transaction through both halves is valid, and nothing is left over.
		let ext: (CheckPqcSignature<Test>, VerifyPqcSignature<Test, ()>) = (CheckPqcSignature::legacy(), ().into());
		assert!(ext.validate_only(Some(BOB).into(), &call, &DispatchInfo::default(), 0, External, 0).is_ok());
		assert!(pallet::PendingPqcVerification::<Test>::get().is_none());
	});
}

/// V11-02 / M01: switching recovery off cancels a pending request like every other cancellation,
/// so the cooldown also holds if recovery is switched back on.
#[test]
fn v11_02_switching_recovery_off_starts_the_cooldown() {
	new_test_ext().execute_with(|| {
		bind(ALICE, 1);
		// Without a pending request, switching off starts no cooldown.
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), false));
		assert!(!pallet::NextUnbindRequest::<Test>::contains_key(ALICE));
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), true));
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		System::set_block_number(7);
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), false));
		assert!(!pallet::PendingUnbind::<Test>::contains_key(ALICE));
		assert_eq!(pallet::NextUnbindRequest::<Test>::get(ALICE), Some(7 + UNBIND_COOLDOWN));
		assert!(events().contains(&Event::UnbindCancelled { who: ALICE }));
		// Back on at once: a classical request is refused until the cooldown ends, then works.
		assert_ok!(Pqc::set_recovery_allowed(signed(ALICE), true));
		let request = RuntimeCall::Pqc(Call::request_unbind {});
		System::set_block_number(6 + UNBIND_COOLDOWN);
		assert_eq!(check(CheckPqcSignature::legacy(), ALICE, &request), Err(BAD));
		let o = signed(ALICE);
		assert_noop!(Pqc::request_unbind(o), Error::<Test>::UnbindCooldown);
		System::set_block_number(7 + UNBIND_COOLDOWN);
		assert_ok!(check(CheckPqcSignature::legacy(), ALICE, &request));
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
	});
}

/// L06: the configuration passes `integrity_test`, and the storage invariants of `try_state` hold
/// through bind, recovery request, rotation and unbind.
#[test]
fn integrity_and_storage_invariants_hold() {
	use frame_support::traits::Hooks;
	new_test_ext().execute_with(|| {
		Pqc::integrity_test();
		let check = || {
			pallet::OuterSigner::<Test>::kill(); // left by the test helper
			#[cfg(feature = "try-runtime")]
			Pqc::try_state(System::block_number()).expect("invariants hold");
		};
		bind(ALICE, 1);
		check();
		assert_ok!(Pqc::request_unbind(signed(ALICE)));
		check();
		let (next, sk) = keypair(2);
		let p = proof(ALICE, &next, &sk);
		assert_ok!(Pqc::rotate_pqc_key(signed(ALICE), Box::new(next), p));
		check();
		assert_ok!(Pqc::unbind_pqc_key(signed(ALICE)));
		check();
	});
}
