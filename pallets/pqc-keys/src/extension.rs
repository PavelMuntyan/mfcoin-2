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
//!
//! `VerifyPqcSignature` performs the ML-DSA verification (H02). It wraps the fee payment
//! extension and keeps its identifier, encoding and metadata, so clients see no change. Its
//! `validate` runs the wrapped extension first, then verifies the check that `CheckPqcSignature`
//! recorded in [`PendingPqcVerification`]. An invalid hybrid transaction with a stale nonce, a
//! wrong era or genesis, or an account that cannot pay the fee is therefore rejected before the
//! expensive verification. If the runtime omits the wrapper, `CheckPqcSignature::prepare` finds
//! the check still pending and refuses the transaction.

use crate::{transaction_message, verify, Call, Config, OuterSigner, Pallet, PendingPqcVerification, PqcKeys, PqcSignature, WeightInfo, CONTEXT_TX};
use alloc::boxed::Box;
use codec::{Decode, DecodeWithMemTracking, Encode};
use core::marker::PhantomData;
use frame_support::{
	pallet_prelude::TransactionSource,
	traits::{Get, IsSubType, OriginTrait},
};
use scale_info::{StaticTypeInfo, TypeInfo};
use sp_runtime::{
	traits::{
		DispatchInfoOf, DispatchOriginOf, Implication, PostDispatchInfoOf, TransactionExtension,
		TransactionExtensionMetadata, ValidateResult,
	},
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
		// Plus writing and clearing `OuterSigner`, and the check for a stale
		// `PendingPqcVerification` at the start of `validate` (V11-05).
		let outer = T::DbWeight::get().reads_writes(1, 2);
		if self.0.is_some() {
			// `check_hybrid` measures both halves: this extension and `VerifyPqcSignature`. The
			// whitelisted `PendingPqcVerification` put and take are added like `OuterSigner`.
			T::WeightInfo::check_hybrid().saturating_add(outer).saturating_add(T::DbWeight::get().writes(2))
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
		// Never inherit a check left by an earlier transaction validated in the same overlay
		// without a rollback: `VerifyPqcSignature` must only see this transaction's (V11-05).
		if PendingPqcVerification::<T>::exists() {
			PendingPqcVerification::<T>::kill();
		}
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
			// The message is computed here, where the implication covers every later extension;
			// `VerifyPqcSignature` verifies it after the cheap checks (H02).
			(Some(record), Some(sig)) => {
				let msg = transaction_message(&who, inherited_implication);
				PendingPqcVerification::<T>::put((who.clone(), record.public, msg, sig.as_ref().clone()));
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
		// Every validated hybrid transaction must have been verified by `VerifyPqcSignature`.
		if PendingPqcVerification::<T>::exists() {
			PendingPqcVerification::<T>::kill();
			return Err(InvalidTransaction::BadProof.into());
		}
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

/// Wraps the fee payment extension `S` and verifies the deferred ML-DSA check of
/// [`CheckPqcSignature`] after `S` has validated (H02). Invisible to clients: same identifier,
/// encoding, implicit data and metadata as `S`.
#[derive(Encode, Decode, DecodeWithMemTracking, Clone, Eq, PartialEq)]
pub struct VerifyPqcSignature<T, S>(pub S, PhantomData<T>);

impl<T, S: StaticTypeInfo> TypeInfo for VerifyPqcSignature<T, S> {
	type Identity = S;
	fn type_info() -> scale_info::Type {
		S::type_info()
	}
}

impl<T, S> From<S> for VerifyPqcSignature<T, S> {
	fn from(inner: S) -> Self {
		Self(inner, PhantomData)
	}
}

impl<T, S: core::fmt::Debug> core::fmt::Debug for VerifyPqcSignature<T, S> {
	fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
		write!(f, "VerifyPqcSignature<{:?}>", self.0)
	}
}

impl<T: Config + Send + Sync, S: TransactionExtension<T::RuntimeCall>> TransactionExtension<T::RuntimeCall>
	for VerifyPqcSignature<T, S>
{
	const IDENTIFIER: &'static str = S::IDENTIFIER;
	type Implicit = S::Implicit;
	type Val = S::Val;
	type Pre = S::Pre;

	fn metadata() -> alloc::vec::Vec<TransactionExtensionMetadata> {
		S::metadata()
	}

	fn implicit(&self) -> Result<Self::Implicit, TransactionValidityError> {
		self.0.implicit()
	}

	fn weight(&self, call: &T::RuntimeCall) -> Weight {
		// The verification is accounted in `CheckPqcSignature::weight` (`check_hybrid`).
		self.0.weight(call)
	}

	fn validate(
		&self,
		origin: DispatchOriginOf<T::RuntimeCall>,
		call: &T::RuntimeCall,
		info: &DispatchInfoOf<T::RuntimeCall>,
		len: usize,
		self_implicit: S::Implicit,
		inherited_implication: &impl Implication,
		source: TransactionSource,
	) -> ValidateResult<Self::Val, T::RuntimeCall> {
		// Take the pending check first, so that an error of the payment check below cannot leave
		// it behind for the next transaction (V11-05). It is still verified only after `S`.
		let pending = PendingPqcVerification::<T>::take();
		let (valid, val, origin) =
			self.0.validate(origin, call, info, len, self_implicit, inherited_implication, source)?;
		if let Some((who, public, msg, sig)) = pending {
			if origin.as_signer() != Some(&who) || !verify(&public, CONTEXT_TX, &msg, &sig) {
				return Err(InvalidTransaction::BadProof.into());
			}
		}
		Ok((valid, val, origin))
	}

	fn prepare(
		self,
		val: Self::Val,
		origin: &DispatchOriginOf<T::RuntimeCall>,
		call: &T::RuntimeCall,
		info: &DispatchInfoOf<T::RuntimeCall>,
		len: usize,
	) -> Result<Self::Pre, TransactionValidityError> {
		self.0.prepare(val, origin, call, info, len)
	}

	fn post_dispatch_details(
		pre: Self::Pre,
		info: &DispatchInfoOf<T::RuntimeCall>,
		post_info: &PostDispatchInfoOf<T::RuntimeCall>,
		len: usize,
		result: &DispatchResult,
	) -> Result<Weight, TransactionValidityError> {
		S::post_dispatch_details(pre, info, post_info, len, result)
	}

	fn bare_validate(
		call: &T::RuntimeCall,
		info: &DispatchInfoOf<T::RuntimeCall>,
		len: usize,
	) -> frame_support::pallet_prelude::TransactionValidity {
		S::bare_validate(call, info, len)
	}

	fn bare_validate_and_prepare(
		call: &T::RuntimeCall,
		info: &DispatchInfoOf<T::RuntimeCall>,
		len: usize,
	) -> Result<(), TransactionValidityError> {
		S::bare_validate_and_prepare(call, info, len)
	}

	fn bare_post_dispatch(
		info: &DispatchInfoOf<T::RuntimeCall>,
		post_info: &mut PostDispatchInfoOf<T::RuntimeCall>,
		len: usize,
		result: &DispatchResult,
	) -> Result<(), TransactionValidityError> {
		S::bare_post_dispatch(info, post_info, len, result)
	}
}
