//! `CheckPqcSignature`: carries the ML-DSA signature of a hybrid transaction.
//!
//! Place it directly after `AuthorizeCall` in the runtime's `TxExtension`. Its inherited
//! implication then contains the call and the explicit and implicit data of every later
//! extension: spec and transaction version, genesis hash, era and its block hash, nonce, tip and
//! metadata hash. The ML-DSA signature covers all of that; the Sr25519 signature covers the
//! ML-DSA signature, because it signs this extension's explicit data.

use crate::{transaction_message, verify, Call, Config, PqcKeys, PqcSignature, WeightInfo, CONTEXT_TX};
use alloc::boxed::Box;
use codec::{Decode, DecodeWithMemTracking, Encode};
use core::marker::PhantomData;
use frame_support::{
	pallet_prelude::TransactionSource,
	traits::{IsSubType, OriginTrait},
};
use scale_info::TypeInfo;
use sp_runtime::{
	impl_tx_ext_default,
	traits::{DispatchInfoOf, Implication, TransactionExtension, ValidateResult},
	transaction_validity::{InvalidTransaction, ValidTransaction},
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

/// Pool tag provided by a `bind_pqc_key` transaction and required by a hybrid transaction from an
/// account that has no key yet. The pool then keeps the hybrid transaction in its future queue
/// until the binding is in a block, instead of dropping it: this covers both a wallet that sends
/// its first hybrid transaction right after the bind, and a reorg that retracts the binding.
pub fn bound_tag<AccountId: Encode>(who: &AccountId) -> alloc::vec::Vec<u8> {
	(b"pqc-bound", who).encode()
}

impl<T: Config> TransactionExtension<T::RuntimeCall> for CheckPqcSignature<T>
where
	T::RuntimeCall: IsSubType<Call<T>>,
{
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
		call: &T::RuntimeCall,
		_info: &DispatchInfoOf<T::RuntimeCall>,
		_len: usize,
		_self_implicit: (),
		inherited_implication: &impl Implication,
		source: TransactionSource,
	) -> ValidateResult<(), T::RuntimeCall> {
		// Unsigned transactions and inherents are not affected.
		let Some(who) = origin.as_signer() else { return Ok((Default::default(), (), origin)) };
		let mut valid = ValidTransaction::default();
		match (PqcKeys::<T>::get(who), &self.0) {
			(None, None) => {
				if matches!(call.is_sub_type(), Some(Call::bind_pqc_key { .. })) {
					valid.provides.push(bound_tag(who));
				}
			},
			// No key yet, so the signature cannot be checked. Inside a block this is invalid: the
			// binding must come first. In the pool it is not, because the binding may be waiting
			// in the pool or be re-included after a reorg; the transaction waits for it in the
			// future queue. `requires` has no effect in a block, hence the explicit InBlock check.
			(None, Some(_)) if source == TransactionSource::InBlock =>
				return Err(InvalidTransaction::BadProof.into()),
			(None, Some(_)) => valid.requires.push(bound_tag(who)),
			// The account is hybrid: a classical signature alone is not enough, except for the two
			// recovery calls for a lost PQC key. Only as the top-level call: wrapped in a batch,
			// proxy or multisig they need the PQC signature like everything else.
			(Some(_), None)
				if matches!(call.is_sub_type(), Some(Call::request_unbind {} | Call::finish_unbind {})) => {},
			(Some(_), None) => return Err(InvalidTransaction::BadProof.into()),
			(Some(record), Some(sig)) => {
				let msg = transaction_message(who, inherited_implication);
				if !verify(&record.public, CONTEXT_TX, &msg, sig) {
					return Err(InvalidTransaction::BadProof.into());
				}
			},
		}
		Ok((valid, (), origin))
	}

	impl_tx_ext_default!(T::RuntimeCall; prepare);
}
