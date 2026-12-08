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
