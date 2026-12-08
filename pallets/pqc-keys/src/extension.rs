//! `CheckPqcSignature`: carries the ML-DSA signature of a hybrid transaction.
//!
//! Place it directly after `AuthorizeCall` in the runtime's `TxExtension`. Its inherited
//! implication then contains the call and the explicit and implicit data of every later
//! extension: spec and transaction version, genesis hash, era and its block hash, nonce, tip and
//! metadata hash. The ML-DSA signature covers all of that; the Sr25519 signature covers the
//! ML-DSA signature, because it signs this extension's explicit data.

use crate::{transaction_message, verify, Config, PqcKeys, PqcSignature, WeightInfo, CONTEXT_TX};
use alloc::boxed::Box;
use codec::{Decode, DecodeWithMemTracking, Encode};
use core::marker::PhantomData;
use frame_support::{pallet_prelude::TransactionSource, traits::OriginTrait};
use scale_info::TypeInfo;
use sp_runtime::{
	impl_tx_ext_default,
	traits::{DispatchInfoOf, Implication, TransactionExtension, ValidateResult},
	transaction_validity::InvalidTransaction,
	Weight,
};

#[derive(Encode, Decode, DecodeWithMemTracking, Clone, Eq, PartialEq, TypeInfo)]
#[scale_info(skip_type_params(T))]
pub struct CheckPqcSignature<T: Config>(pub Option<Box<PqcSignature>>, PhantomData<T>);

impl<T: Config> CheckPqcSignature<T> {
	/// A legacy transaction: no PQC signature.
	pub fn legacy() -> Self {
		Self(None, PhantomData)
	}
	/// A hybrid transaction.
	pub fn hybrid(sig: PqcSignature) -> Self {
		Self(Some(Box::new(sig)), PhantomData)
	}
}

impl<T: Config> core::fmt::Debug for CheckPqcSignature<T> {
	fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
		write!(f, "CheckPqcSignature({})", if self.0.is_some() { "hybrid" } else { "legacy" })
	}
}

impl<T: Config> TransactionExtension<T::RuntimeCall> for CheckPqcSignature<T> {
	const IDENTIFIER: &'static str = "CheckPqcSignature";
	type Implicit = ();
	type Val = ();
	type Pre = ();

	fn weight(&self, _: &T::RuntimeCall) -> Weight {
		if self.0.is_some() {
			T::WeightInfo::check_hybrid()
		} else {
			T::WeightInfo::check_legacy()
		}
	}

	fn validate(
		&self,
		origin: T::RuntimeOrigin,
		_call: &T::RuntimeCall,
		_info: &DispatchInfoOf<T::RuntimeCall>,
		_len: usize,
		_self_implicit: (),
		inherited_implication: &impl Implication,
		_source: TransactionSource,
	) -> ValidateResult<(), T::RuntimeCall> {
		// Unsigned transactions and inherents are not affected.
		let Some(who) = origin.as_signer() else { return Ok((Default::default(), (), origin)) };
		match (PqcKeys::<T>::get(who), &self.0) {
			(None, None) => {},
			// Paying for a verification nobody asked for, or a client that believes it is
			// protected when it is not: both are rejected.
			(None, Some(_)) => return Err(InvalidTransaction::BadProof.into()),
			// The account is hybrid: a classical signature alone is not enough.
			(Some(_), None) => return Err(InvalidTransaction::BadProof.into()),
			(Some(record), Some(sig)) => {
				let msg = transaction_message(who, inherited_implication);
				if !verify(&record.public, CONTEXT_TX, &msg, sig) {
					return Err(InvalidTransaction::BadProof.into());
				}
			},
		}
		Ok((Default::default(), (), origin))
	}

	impl_tx_ext_default!(T::RuntimeCall; prepare);
}
