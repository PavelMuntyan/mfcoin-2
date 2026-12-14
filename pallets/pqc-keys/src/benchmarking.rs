//! Benchmarks for the PQC key pallet and the `CheckPqcSignature` extension.

use super::*;
#[allow(unused)]
use crate::Pallet as PqcKeysPallet;
use alloc::{boxed::Box, vec};
use fips204::{
	ml_dsa_65,
	traits::{KeyGen, SerDes, Signer},
};
use frame_benchmarking::v2::*;
use frame_support::pallet_prelude::TransactionSource;
use frame_support::{
	dispatch::DispatchInfo,
	traits::fungible::{Inspect, Mutate},
};
use frame_system::RawOrigin;
use sp_runtime::traits::{DispatchTransaction, Dispatchable, Saturating, TxBaseImplication};

fn keypair(n: u8) -> (PqcPublicKey, ml_dsa_65::PrivateKey) {
	let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&[n; 32]);
	(PqcPublicKey::ml_dsa_65(&pk.into_bytes()).unwrap(), sk)
}

fn sign(sk: &ml_dsa_65::PrivateKey, ctx: &[u8], msg: &[u8]) -> PqcSignature {
	PqcSignature::ml_dsa_65(&sk.try_sign_with_seed(&[7; 32], msg, ctx).expect("ctx is short")).expect("exact length")
}

fn funded<T: Config>() -> T::AccountId
where
	T::Currency: Mutate<T::AccountId>,
{
	let caller: T::AccountId = whitelisted_caller();
	let amount = T::Currency::minimum_balance()
		.saturating_add(Pallet::<T>::deposit_for())
		.saturating_mul(10u32.into());
	T::Currency::set_balance(&caller, amount);
	// The calls run as if the caller had signed the transaction (see `OuterSigner`).
	OuterSigner::<T>::put(caller.clone());
	caller
}

fn bind_for<T: Config>(who: &T::AccountId, n: u8) -> ml_dsa_65::PrivateKey
where
	T::Currency: Mutate<T::AccountId>,
{
	let (public, sk) = keypair(n);
	let proof = sign(&sk, CONTEXT_BIND, &Pallet::<T>::bind_message(who, &public));
	Pallet::<T>::bind_pqc_key(RawOrigin::Signed(who.clone()).into(), Box::new(public), Box::new(proof))
		.expect("bind works");
	sk
}

#[benchmarks(where T::Currency: Mutate<T::AccountId>, T::RuntimeCall: Dispatchable<Info = DispatchInfo> + frame_support::traits::IsSubType<Call<T>>)]
mod benchmarks {
	use super::*;

	#[benchmark]
	fn bind_pqc_key() {
		let caller = funded::<T>();
		let (public, sk) = keypair(1);
		let proof = sign(&sk, CONTEXT_BIND, &Pallet::<T>::bind_message(&caller, &public));
		#[extrinsic_call]
		bind_pqc_key(RawOrigin::Signed(caller.clone()), Box::new(public), Box::new(proof));
		assert!(pallet::PqcKeys::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn rotate_pqc_key() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		// Worst case (M05): a pending recovery request, which the rotation cancels.
		Pallet::<T>::request_unbind(RawOrigin::Signed(caller.clone()).into()).expect("request works");
		let (public, sk) = keypair(2);
		let proof = sign(&sk, CONTEXT_BIND, &Pallet::<T>::bind_message(&caller, &public));
		#[extrinsic_call]
		rotate_pqc_key(RawOrigin::Signed(caller.clone()), Box::new(public.clone()), Box::new(proof));
		assert_eq!(pallet::PqcKeys::<T>::get(&caller).map(|r| r.public), Some(public));
		assert!(!PendingUnbind::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn unbind_pqc_key() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		// Worst case (M05): a pending recovery request, which the unbind cancels.
		Pallet::<T>::request_unbind(RawOrigin::Signed(caller.clone()).into()).expect("request works");
		#[extrinsic_call]
		unbind_pqc_key(RawOrigin::Signed(caller.clone()));
		assert!(!pallet::PqcKeys::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn set_binding_closed() {
		// As on Main Net (M05): the signed governance account, which costs a storage read; Root
		// only where a runtime has no governance account.
		let origin = match <T::GovernanceAccount as frame_support::traits::Get<_>>::get() {
			Some(governance) => RawOrigin::Signed(governance),
			None => RawOrigin::Root,
		};
		#[extrinsic_call]
		set_binding_closed(origin, true);
		assert!(BindingClosed::<T>::get());
	}

	#[benchmark]
	fn request_unbind() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		#[extrinsic_call]
		request_unbind(RawOrigin::Signed(caller.clone()));
		assert!(PendingUnbind::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn cancel_unbind() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		Pallet::<T>::request_unbind(RawOrigin::Signed(caller.clone()).into()).expect("request works");
		#[extrinsic_call]
		cancel_unbind(RawOrigin::Signed(caller.clone()));
		assert!(!PendingUnbind::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn finish_unbind() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		Pallet::<T>::request_unbind(RawOrigin::Signed(caller.clone()).into()).expect("request works");
		let at = frame_system::Pallet::<T>::block_number().saturating_add(<T::UnbindDelay as frame_support::traits::Get<_>>::get());
		frame_system::Pallet::<T>::set_block_number(at);
		#[extrinsic_call]
		finish_unbind(RawOrigin::Signed(caller.clone()));
		assert!(!pallet::PqcKeys::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn set_recovery_allowed() {
		let caller = funded::<T>();
		bind_for::<T>(&caller, 1);
		Pallet::<T>::request_unbind(RawOrigin::Signed(caller.clone()).into()).expect("request works");
		#[extrinsic_call]
		set_recovery_allowed(RawOrigin::Signed(caller.clone()), false);
		assert!(RecoveryDisabled::<T>::contains_key(&caller));
		assert!(!PendingUnbind::<T>::contains_key(&caller));
	}

	#[benchmark]
	fn check_legacy() {
		let caller = funded::<T>();
		let call: T::RuntimeCall = frame_system::Call::<T>::remark { remark: vec![0; 32] }.into();
		let ext = CheckPqcSignature::<T>::legacy();
		let info = DispatchInfo::default();
		#[block]
		{
			ext.validate_only(RawOrigin::Signed(caller).into(), &call, &info, 0, TransactionSource::External, 0)
				.expect("legacy account, no signature");
		}
	}

	#[benchmark]
	fn check_hybrid() {
		let caller = funded::<T>();
		let sk = bind_for::<T>(&caller, 1);
		let call: T::RuntimeCall = frame_system::Call::<T>::remark { remark: vec![0; 32] }.into();
		let msg = transaction_message(&caller, &TxBaseImplication((0u8, &call)));
		// Both halves (H02): the message and the pending record, then the verification.
		let ext = (CheckPqcSignature::<T>::hybrid(sign(&sk, CONTEXT_TX, &msg)), VerifyPqcSignature::<T, ()>::from(()));
		let info = DispatchInfo::default();
		#[block]
		{
			ext.validate_only(RawOrigin::Signed(caller).into(), &call, &info, 0, TransactionSource::External, 0)
				.expect("valid hybrid signature");
		}
	}

	impl_benchmark_test_suite!(PqcKeysPallet, crate::mock::new_test_ext(), crate::mock::Test);
}
