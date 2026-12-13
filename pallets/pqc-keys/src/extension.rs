//! `CheckPqcSignature`: carries the ML-DSA signature of a hybrid transaction.
//!
//! Place it directly after `AuthorizeCall` in the runtime's `TxExtension`. Its inherited
//! implication then contains the call and the explicit and implicit data of every later
//! extension: spec and transaction version, genesis hash, era and its block hash, nonce, tip and
//! metadata hash. The ML-DSA signature covers all of that; the Sr25519 signature covers the
//! ML-DSA signature, because it signs this extension's explicit data.
//!
//! It also records the transaction's signer in [`OuterSigner`] for the duration of the dispatch,
//! so the pallet's calls can refuse origins that did not sign the transaction (H03).

use crate::{transaction_message, verify, Call, Config, OuterSigner, Pallet, PqcKeys, PqcSignature, WeightInfo, CONTEXT_TX};
use alloc::boxed::Box;
use codec::{Decode, DecodeWithMemTracking, Encode};
use core::marker::PhantomData;
use frame_support::{
	pallet_prelude::TransactionSource,
	traits::{Get, IsSubType, OriginTrait},
};
use scale_info::TypeInfo;
use sp_runtime::{
	traits::{DispatchInfoOf, DispatchOriginOf, Implication, PostDispatchInfoOf, TransactionExtension, ValidateResult},
	transaction_validity::{InvalidTransaction, TransactionValidityError, ValidTransaction},
	DispatchResult, Weight,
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

impl<T: Config> TransactionExtension<T::RuntimeCall> for CheckPqcSignature<T>
where
	T::RuntimeCall: IsSubType<Call<T>>,
{
	const IDENTIFIER: &'static str = "CheckPqcSignature";
	type Implicit = ();
	/// The signer, recorded in `prepare`.
	type Val = Option<T::AccountId>;
	/// Whether `prepare` recorded a signer that `post_dispatch` must clear.
	type Pre = bool;

	fn weight(&self, _: &T::RuntimeCall) -> Weight {
		// Plus writing and clearing `OuterSigner`.
		let outer = T::DbWeight::get().writes(2);
		if self.0.is_some() {
			T::WeightInfo::check_hybrid().saturating_add(outer)
		} else {
			T::WeightInfo::check_legacy().saturating_add(outer)
		}
	}

	fn validate(
		&self,
		origin: T::RuntimeOrigin,
		call: &T::RuntimeCall,
		_info: &DispatchInfoOf<T::RuntimeCall>,
		_len: usize,
		_self_implicit: (),
		inherited_implication: &impl Implication,
		_source: TransactionSource,
	) -> ValidateResult<Self::Val, T::RuntimeCall> {
		// Unsigned transactions and inherents are not affected.
		let Some(who) = origin.as_signer().cloned() else { return Ok((Default::default(), None, origin)) };
		match (PqcKeys::<T>::get(&who), &self.0) {
			(None, None) => {},
			// No key yet, so the signature cannot be checked: invalid in the pool and in a block
			// alike. A wallet switches to hybrid transactions after its binding is final (H01).
			(None, Some(_)) => return Err(InvalidTransaction::BadProof.into()),
			// The account is hybrid: a classical signature alone is not enough, except for the two
			// recovery calls for a lost PQC key, and only when they would succeed: both are feeless
			// then, and nothing else from the account is valid without the PQC key (C01). Only as
			// the top-level call: inside a batch, proxy or multisig they need the PQC signature.
			(Some(_), None) => {
				let allowed = match call.is_sub_type() {
					Some(Call::request_unbind {}) => Pallet::<T>::request_allowed(&who),
					Some(Call::finish_unbind {}) => Pallet::<T>::finish_due(&who),
					_ => false,
				};
				if !allowed {
					return Err(InvalidTransaction::BadProof.into());
				}
			},
			(Some(record), Some(sig)) => {
				let msg = transaction_message(&who, inherited_implication);
				if !verify(&record.public, CONTEXT_TX, &msg, sig) {
					return Err(InvalidTransaction::BadProof.into());
				}
			},
		}
		Ok((ValidTransaction::default(), Some(who), origin))
	}

	fn prepare(
		self,
		val: Self::Val,
		_origin: &DispatchOriginOf<T::RuntimeCall>,
		_call: &T::RuntimeCall,
		_info: &DispatchInfoOf<T::RuntimeCall>,
		_len: usize,
	) -> Result<Self::Pre, TransactionValidityError> {
		Ok(match val {
			Some(who) => {
				OuterSigner::<T>::put(who);
				true
			},
			None => false,
		})
	}

	fn post_dispatch_details(
		pre: Self::Pre,
		_info: &DispatchInfoOf<T::RuntimeCall>,
		_post_info: &PostDispatchInfoOf<T::RuntimeCall>,
		_len: usize,
		_result: &DispatchResult,
	) -> Result<Weight, TransactionValidityError> {
		if pre {
			OuterSigner::<T>::kill();
		}
		Ok(Weight::zero())
	}
}
