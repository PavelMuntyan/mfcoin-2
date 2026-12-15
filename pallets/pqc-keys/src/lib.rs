//! # PQC key binding (prototype for stage 11.3)
//!
//! Binds one ML-DSA-65 public key to an existing account. Once bound, every signed transaction
//! from that account must also carry an ML-DSA-65 signature in the [`CheckPqcSignature`]
//! transaction extension (hybrid state). See `docs/PQC-SPEC-11.3.md`.
//!
//! Recovery for a lost PQC key: `request_unbind` (Sr25519 alone), then `finish_unbind` after
//! `UnbindDelay` blocks. The owner, who still holds the PQC key, stops a request with a hybrid
//! `cancel_unbind`, `rotate_pqc_key` or `unbind_pqc_key`, and can switch recovery off for the
//! account with `set_recovery_allowed(false)` (spec 1.1).
//!
//! Spec 1.1 (review 2026-12-12):
//! - The two Sr25519-only recovery calls are feeless and valid only when they would succeed, so a
//!   holder of the classical key alone cannot spend the account's balance on fees or tips (C01).
//! - After a cancelled request the next one waits `UnbindCooldown` blocks (M01).
//! - Every call of this pallet except `set_binding_closed` must come from the transaction's own
//!   signer, not through a multisig, proxy or derivative account (H03).

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub use pallet::*;

pub mod extension;
pub mod weights;
pub use extension::{CheckPqcSignature, VerifyPqcSignature};
pub use weights::WeightInfo;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

#[cfg(feature = "runtime-benchmarks")]
mod benchmarking;

use codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use scale_info::TypeInfo;
use sp_runtime::RuntimeDebug;

/// ML-DSA-65 public key length (FIPS 204).
pub const ML_DSA_65_PUBLIC_KEY: usize = 1952;
/// ML-DSA-65 signature length (FIPS 204).
pub const ML_DSA_65_SIGNATURE: usize = 3309;

/// ML-DSA context for transaction signatures.
pub const CONTEXT_TX: &[u8] = b"mfcoin/tx/v1";
/// ML-DSA context for the proof of possession in `bind_pqc_key` and `rotate_pqc_key`.
pub const CONTEXT_BIND: &[u8] = b"mfcoin/pqc-bind/v1";

/// Bytes of a PQC key or signature.
///
/// Not a fixed-size array on purpose: polkadot.js refuses to initialise against metadata that
/// contains an array longer than 2,048 elements ("Only support for [Type; <length>], where
/// length <= 2048"), and an ML-DSA-65 signature is 3,309 bytes. A bounded vector costs a 2-byte
/// length prefix; `verify` accepts only the exact FIPS 204 length, so the encoding of a valid
/// key or signature stays unique.
pub type PqcBytes<const N: u32> = sp_runtime::BoundedVec<u8, frame_support::traits::ConstU32<N>>;

/// A PQC public key. New schemes are new variants; variants are never reused.
#[derive(Clone, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen, RuntimeDebug)]
pub enum PqcPublicKey {
	MlDsa65(PqcBytes<{ ML_DSA_65_PUBLIC_KEY as u32 }>),
}

/// A PQC signature. Same versioning rule as [`PqcPublicKey`].
#[derive(Clone, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen, RuntimeDebug)]
pub enum PqcSignature {
	MlDsa65(PqcBytes<{ ML_DSA_65_SIGNATURE as u32 }>),
}

impl PqcPublicKey {
	/// An ML-DSA-65 key; `None` unless `bytes` has exactly the FIPS 204 length.
	pub fn ml_dsa_65(bytes: &[u8]) -> Option<Self> {
		(bytes.len() == ML_DSA_65_PUBLIC_KEY).then(|| Self::MlDsa65(bytes.to_vec().try_into().expect("length checked")))
	}
}

impl PqcSignature {
	/// An ML-DSA-65 signature; `None` unless `bytes` has exactly the FIPS 204 length.
	pub fn ml_dsa_65(bytes: &[u8]) -> Option<Self> {
		(bytes.len() == ML_DSA_65_SIGNATURE).then(|| Self::MlDsa65(bytes.to_vec().try_into().expect("length checked")))
	}
}

/// Verify `sig` over `msg` with the external, pure ML-DSA interface and context `ctx`.
/// Never panics. A scheme mismatch or a malformed key is a failed verification.
pub fn verify(public: &PqcPublicKey, ctx: &[u8], msg: &[u8], sig: &PqcSignature) -> bool {
	match (public, sig) {
		(PqcPublicKey::MlDsa65(pk), PqcSignature::MlDsa65(sig)) => {
			use fips204::{
				ml_dsa_65,
				traits::{SerDes, Verifier},
			};
			// Exact lengths only: a shorter or longer encoding is never a valid key or signature.
			let Ok(pk) = <[u8; ML_DSA_65_PUBLIC_KEY]>::try_from(pk.as_slice()) else { return false };
			let Ok(sig) = <[u8; ML_DSA_65_SIGNATURE]>::try_from(sig.as_slice()) else { return false };
			let Ok(pk) = ml_dsa_65::PublicKey::try_from_bytes(pk) else { return false };
			pk.verify(msg, &sig, ctx)
		},
	}
}

/// The message signed by a hybrid transaction's ML-DSA signature:
/// `blake2_256(SCALE(account, inherited_implication))`.
pub fn transaction_message(account: &impl Encode, implication: &impl Encode) -> [u8; 32] {
	sp_io::hashing::blake2_256(&(account, implication).encode())
}

#[frame_support::pallet]
pub mod pallet {
	use super::*;
	use alloc::boxed::Box;
	use frame_support::{
		pallet_prelude::*,
		traits::{
			fungible::{Inspect, MutateHold},
			tokens::Precision,
		},
	};
	use frame_system::pallet_prelude::*;
	use sp_runtime::traits::{Saturating, Zero};

	pub type BalanceOf<T> =
		<<T as Config>::Currency as Inspect<<T as frame_system::Config>::AccountId>>::Balance;

	#[derive(Clone, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen, RuntimeDebug)]
	#[scale_info(skip_type_params(T))]
	pub struct PqcKeyRecord<T: Config> {
		pub public: PqcPublicKey,
		pub bound_at: BlockNumberFor<T>,
		pub deposit: BalanceOf<T>,
	}

	/// Version 1 is the first released storage layout. Devnet prototypes before it were
	/// unversioned (0). FRAME writes this version when a runtime upgrade adds the pallet.
	const STORAGE_VERSION: StorageVersion = StorageVersion::new(1);

	#[pallet::pallet]
	#[pallet::storage_version(STORAGE_VERSION)]
	pub struct Pallet<T>(_);

	#[pallet::composite_enum]
	pub enum HoldReason {
		/// Deposit for a stored PQC public key.
		PqcKey,
	}

	#[pallet::config]
	pub trait Config: frame_system::Config + Send + Sync {
		type RuntimeHoldReason: From<HoldReason>;
		type Currency: MutateHold<Self::AccountId, Reason = Self::RuntimeHoldReason>;
		/// Fixed part of the deposit.
		#[pallet::constant]
		type DepositBase: Get<BalanceOf<Self>>;
		/// Deposit per byte of the stored record.
		#[pallet::constant]
		type DepositPerByte: Get<BalanceOf<Self>>;
		/// The governance account (the multisig on Main Net). It can close and reopen new bindings
		/// at once, without a runtime upgrade: closing is the first response to a verifier bug.
		type GovernanceAccount: Get<Option<Self::AccountId>>;
		/// Blocks between `request_unbind` and the earliest `finish_unbind`. Long, because an
		/// attacker with only the Sr25519 key can also request: the delay gives the owner time to
		/// see the event and cancel with the PQC key.
		#[pallet::constant]
		type UnbindDelay: Get<BlockNumberFor<Self>>;
		/// Blocks after a cancelled recovery request before the next `request_unbind` is valid.
		#[pallet::constant]
		type UnbindCooldown: Get<BlockNumberFor<Self>>;
		type WeightInfo: WeightInfo;
	}

	/// Bound PQC keys. An entry means the account is in the hybrid state.
	#[pallet::storage]
	pub type PqcKeys<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, PqcKeyRecord<T>>;

	#[pallet::type_value]
	pub fn DefaultBindingClosed() -> bool {
		true
	}

	/// Governance switch: when `true`, no new keys can be bound. Existing bindings keep working.
	///
	/// Closed by default, so a runtime upgrade that adds the pallet to a live network only changes
	/// the transaction format; accounts can become hybrid only after governance calls
	/// `set_binding_closed(false)` (spec 11.3, section 9). A migration could not do this: FRAME
	/// sets the storage version of a newly added pallet before any runtime migration runs.
	#[pallet::storage]
	pub type BindingClosed<T: Config> = StorageValue<_, bool, ValueQuery, DefaultBindingClosed>;

	#[pallet::genesis_config]
	#[derive(frame_support::DefaultNoBound)]
	pub struct GenesisConfig<T: Config> {
		/// Open binding from genesis. Development and test chains only; live networks add the
		/// pallet by runtime upgrade, where binding starts closed.
		#[serde(default)]
		pub binding_open: bool,
		#[serde(skip)]
		pub _phantom: core::marker::PhantomData<T>,
	}

	#[pallet::genesis_build]
	impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
		fn build(&self) {
			if self.binding_open {
				BindingClosed::<T>::put(false);
			}
		}
	}

	/// Pending recovery unbinds: the first block at which `finish_unbind` succeeds. The account
	/// stays hybrid until then.
	#[pallet::storage]
	pub type PendingUnbind<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>>;

	/// Accounts whose owner has switched off recovery by the Sr25519 key: for them
	/// `request_unbind` is never valid. Cleared when the key is unbound.
	#[pallet::storage]
	pub type RecoveryDisabled<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, ()>;

	/// The first block at which `request_unbind` is valid again after a cancelled request.
	#[pallet::storage]
	pub type NextUnbindRequest<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>>;

	/// The signer of the transaction being dispatched. Set by [`CheckPqcSignature`] in `prepare`
	/// and removed in `post_dispatch`, so it is empty between transactions; `on_finalize` removes
	/// it as well. The calls of this pallet compare it with their origin: a multisig, proxy or
	/// `as_derivative` origin is a different account and is refused.
	#[pallet::storage]
	#[pallet::whitelist_storage]
	pub type OuterSigner<T: Config> = StorageValue<_, T::AccountId>;

	/// A hybrid transaction's ML-DSA check, deferred (H02). [`CheckPqcSignature`] computes the
	/// message over the call and every later extension and records it here; [`VerifyPqcSignature`],
	/// which wraps the fee payment, verifies it after the cheap checks (versions, genesis, era,
	/// nonce, weight, fee) have passed. Taken in the same validation, so it is empty between
	/// transactions; `CheckPqcSignature::prepare` refuses a transaction that left it set, and
	/// `on_finalize` removes it as well.
	#[pallet::storage]
	#[pallet::whitelist_storage]
	pub type PendingPqcVerification<T: Config> =
		StorageValue<_, (T::AccountId, PqcPublicKey, [u8; 32], PqcSignature)>;

	#[pallet::hooks]
	impl<T: Config> Hooks<BlockNumberFor<T>> for Pallet<T> {
		fn on_initialize(_: BlockNumberFor<T>) -> Weight {
			T::DbWeight::get().writes(2)
		}
		/// L06: the configuration the pallet relies on.
		fn integrity_test() {
			assert!(!T::UnbindDelay::get().is_zero(), "UnbindDelay must not be zero");
			assert!(!T::UnbindCooldown::get().is_zero(), "UnbindCooldown must not be zero");
			assert!(!Pallet::<T>::deposit_for().is_zero(), "the binding deposit must not be zero");
		}

		/// L06: storage invariants. Every bound key's deposit is held; recovery state belongs to a
		/// bound key; the transient values are empty between blocks.
		#[cfg(feature = "try-runtime")]
		fn try_state(_: BlockNumberFor<T>) -> Result<(), sp_runtime::TryRuntimeError> {
			use frame_support::traits::fungible::InspectHold;
			let reason = HoldReason::PqcKey.into();
			for (who, record) in PqcKeys::<T>::iter() {
				ensure!(
					T::Currency::balance_on_hold(&reason, &who) >= record.deposit,
					"a PQC key deposit is not fully held"
				);
			}
			for who in PendingUnbind::<T>::iter_keys() {
				ensure!(PqcKeys::<T>::contains_key(&who), "a recovery request without a bound key");
			}
			for who in RecoveryDisabled::<T>::iter_keys() {
				ensure!(PqcKeys::<T>::contains_key(&who), "recovery switched off without a bound key");
			}
			for who in NextUnbindRequest::<T>::iter_keys() {
				ensure!(PqcKeys::<T>::contains_key(&who), "a recovery cooldown without a bound key");
			}
			ensure!(OuterSigner::<T>::get().is_none(), "OuterSigner is set between transactions");
			ensure!(PendingPqcVerification::<T>::get().is_none(), "a PQC check is pending between transactions");
			Ok(())
		}

		fn on_finalize(_: BlockNumberFor<T>) {
			OuterSigner::<T>::kill();
			PendingPqcVerification::<T>::kill();
		}
	}

	#[pallet::event]
	#[pallet::generate_deposit(pub(super) fn deposit_event)]
	pub enum Event<T: Config> {
		/// `public_key_hash` is `blake2_256` of the SCALE-encoded `PqcPublicKey` (finding L04).
		KeyBound { who: T::AccountId, deposit: BalanceOf<T>, public_key_hash: [u8; 32] },
		KeyRotated { who: T::AccountId, public_key_hash: [u8; 32] },
		KeyUnbound { who: T::AccountId },
		BindingClosedSet { closed: bool },
		/// A recovery unbind was requested with the Sr25519 key alone. Wallets must warn the owner:
		/// unless it is cancelled with the PQC key, the binding ends at `executable_at`.
		UnbindRequested { who: T::AccountId, executable_at: BlockNumberFor<T> },
		/// A pending recovery unbind was cancelled, by `cancel_unbind`, a rotation or an unbind.
		UnbindCancelled { who: T::AccountId },
		/// The owner switched recovery by the Sr25519 key on or off.
		RecoveryAllowedSet { who: T::AccountId, allowed: bool },
	}

	#[pallet::error]
	pub enum Error<T> {
		/// The account already has a bound key. Use `rotate_pqc_key`.
		AlreadyBound,
		/// The account has no bound key.
		NotBound,
		/// The proof of possession does not verify.
		BadProof,
		/// Governance has closed new bindings.
		BindingClosed,
		/// A recovery unbind is already pending for this account.
		UnbindPending,
		/// No recovery unbind is pending for this account.
		NoPendingUnbind,
		/// The unbind delay has not passed yet.
		UnbindTooEarly,
		/// The call must be signed by the account itself, not dispatched for it by a multisig,
		/// proxy or derivative account.
		MustBeDirectSigner,
		/// The owner has switched off recovery for this account.
		RecoveryDisabled,
		/// A recovery request was cancelled recently; the next one is not valid yet.
		UnbindCooldown,
	}

	#[pallet::call]
	impl<T: Config> Pallet<T> {
		/// Bind `public` to the signer. `proof` is an ML-DSA signature with the new key over
		/// `SCALE(genesis_hash, account, public)` in context `mfcoin/pqc-bind/v1`.
		#[pallet::call_index(0)]
		#[pallet::weight(T::WeightInfo::bind_pqc_key())]
		pub fn bind_pqc_key(
			origin: OriginFor<T>,
			public: Box<PqcPublicKey>,
			proof: Box<PqcSignature>,
		) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			ensure!(!BindingClosed::<T>::get(), Error::<T>::BindingClosed);
			ensure!(!PqcKeys::<T>::contains_key(&who), Error::<T>::AlreadyBound);
			ensure!(Self::check_proof(&who, &public, &proof), Error::<T>::BadProof);
			let deposit = Self::deposit_for();
			T::Currency::hold(&HoldReason::PqcKey.into(), &who, deposit)?;
			let bound_at = frame_system::Pallet::<T>::block_number();
			let public_key_hash = public.using_encoded(sp_io::hashing::blake2_256);
			PqcKeys::<T>::insert(&who, PqcKeyRecord { public: *public, bound_at, deposit });
			Self::deposit_event(Event::KeyBound { who, deposit, public_key_hash });
			Ok(())
		}

		/// Replace the bound key. The transaction itself is hybrid, so it is signed by the old
		/// key; `proof` shows possession of the new one.
		#[pallet::call_index(1)]
		#[pallet::weight(T::WeightInfo::rotate_pqc_key())]
		pub fn rotate_pqc_key(
			origin: OriginFor<T>,
			public: Box<PqcPublicKey>,
			proof: Box<PqcSignature>,
		) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			let mut record = PqcKeys::<T>::get(&who).ok_or(Error::<T>::NotBound)?;
			ensure!(Self::check_proof(&who, &public, &proof), Error::<T>::BadProof);
			let deposit = Self::deposit_for();
			let reason = HoldReason::PqcKey.into();
			if deposit > record.deposit {
				T::Currency::hold(&reason, &who, deposit.saturating_sub(record.deposit))?;
				record.deposit = deposit;
			} else if deposit < record.deposit {
				// Record what is actually still held (L06): a best-effort release may free less.
				let released = T::Currency::release(&reason, &who, record.deposit.saturating_sub(deposit), Precision::BestEffort)?;
				record.deposit = record.deposit.saturating_sub(released);
			}
			let public_key_hash = public.using_encoded(sp_io::hashing::blake2_256);
			record.public = *public;
			record.bound_at = frame_system::Pallet::<T>::block_number();
			PqcKeys::<T>::insert(&who, record);
			Self::cancel_pending(&who);
			Self::deposit_event(Event::KeyRotated { who, public_key_hash });
			Ok(())
		}

		/// Remove the bound key and release the deposit. Hybrid, so signed by the current key.
		#[pallet::call_index(2)]
		#[pallet::weight(T::WeightInfo::unbind_pqc_key())]
		pub fn unbind_pqc_key(origin: OriginFor<T>) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			Self::cancel_pending(&who);
			Self::remove_key(who)
		}

		/// Open or close new bindings. Root, or the governance account directly: the governance
		/// pallet on Main Net cannot dispatch arbitrary Root calls, so a Root-only switch would
		/// need a runtime upgrade with its two-day delay.
		#[pallet::call_index(3)]
		#[pallet::weight(T::WeightInfo::set_binding_closed())]
		pub fn set_binding_closed(origin: OriginFor<T>, closed: bool) -> DispatchResult {
			match ensure_signed_or_root(origin)? {
				None => {},
				Some(who) => ensure!(T::GovernanceAccount::get() == Some(who), sp_runtime::DispatchError::BadOrigin),
			}
			BindingClosed::<T>::put(closed);
			Self::deposit_event(Event::BindingClosedSet { closed });
			Ok(())
		}

		/// Start the recovery for a lost PQC key. Valid with the Sr25519 signature alone: this and
		/// `finish_unbind` are the only calls a hybrid account may send without a PQC signature,
		/// and only as top-level calls (see [`CheckPqcSignature`]).
		///
		/// Feeless when it would succeed, and invalid without a PQC signature otherwise (see
		/// [`Pallet::request_allowed`]).
		#[pallet::call_index(4)]
		#[pallet::weight(T::WeightInfo::request_unbind())]
		#[pallet::feeless_if(|origin: &OriginFor<T>| -> bool {
			ensure_signed(origin.clone()).is_ok_and(|who| Pallet::<T>::request_allowed(&who))
		})]
		pub fn request_unbind(origin: OriginFor<T>) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			ensure!(PqcKeys::<T>::contains_key(&who), Error::<T>::NotBound);
			ensure!(!RecoveryDisabled::<T>::contains_key(&who), Error::<T>::RecoveryDisabled);
			ensure!(!PendingUnbind::<T>::contains_key(&who), Error::<T>::UnbindPending);
			let now = frame_system::Pallet::<T>::block_number();
			ensure!(NextUnbindRequest::<T>::get(&who).is_none_or(|at| now >= at), Error::<T>::UnbindCooldown);
			let executable_at = frame_system::Pallet::<T>::block_number().saturating_add(T::UnbindDelay::get());
			PendingUnbind::<T>::insert(&who, executable_at);
			Self::deposit_event(Event::UnbindRequested { who, executable_at });
			Ok(())
		}

		/// Cancel a pending recovery unbind. Hybrid: proves the PQC key is not lost.
		#[pallet::call_index(5)]
		#[pallet::weight(T::WeightInfo::cancel_unbind())]
		pub fn cancel_unbind(origin: OriginFor<T>) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			ensure!(PendingUnbind::<T>::contains_key(&who), Error::<T>::NoPendingUnbind);
			Self::cancel_pending(&who);
			Ok(())
		}

		/// Finish a recovery unbind once `UnbindDelay` has passed: removes the key and releases the
		/// deposit. Valid with the Sr25519 signature alone, and feeless, once it is due.
		#[pallet::call_index(6)]
		#[pallet::weight(T::WeightInfo::finish_unbind())]
		#[pallet::feeless_if(|origin: &OriginFor<T>| -> bool {
			ensure_signed(origin.clone()).is_ok_and(|who| Pallet::<T>::finish_due(&who))
		})]
		pub fn finish_unbind(origin: OriginFor<T>) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			let executable_at = PendingUnbind::<T>::get(&who).ok_or(Error::<T>::NoPendingUnbind)?;
			ensure!(frame_system::Pallet::<T>::block_number() >= executable_at, Error::<T>::UnbindTooEarly);
			PendingUnbind::<T>::remove(&who);
			Self::remove_key(who)
		}

		/// Switch recovery by the Sr25519 key on or off for the signer. Hybrid, like every call
		/// except the two recovery calls. Switching it off also cancels a pending request and, like
		/// every cancellation, starts the cooldown before the next one (§4). Meant for cold storage
		/// and exchanges: without recovery a lost PQC key cannot be replaced. Governance signers
		/// keep recovery on (§14).
		#[pallet::call_index(7)]
		#[pallet::weight(T::WeightInfo::set_recovery_allowed())]
		pub fn set_recovery_allowed(origin: OriginFor<T>, allowed: bool) -> DispatchResult {
			let who = Self::ensure_direct(origin)?;
			ensure!(PqcKeys::<T>::contains_key(&who), Error::<T>::NotBound);
			if allowed {
				RecoveryDisabled::<T>::remove(&who);
			} else {
				RecoveryDisabled::<T>::insert(&who, ());
				Self::cancel_pending(&who);
			}
			Self::deposit_event(Event::RecoveryAllowedSet { who, allowed });
			Ok(())
		}
	}

	impl<T: Config> Pallet<T> {
		/// The proof-of-possession message: `SCALE(genesis_hash, account, public)`.
		pub fn bind_message(who: &T::AccountId, public: &PqcPublicKey) -> alloc::vec::Vec<u8> {
			let genesis = frame_system::Pallet::<T>::block_hash(BlockNumberFor::<T>::zero());
			(genesis, who, public).encode()
		}

		/// The signer of a signed origin, if it also signed the transaction (H03).
		fn ensure_direct(origin: OriginFor<T>) -> Result<T::AccountId, DispatchError> {
			let who = ensure_signed(origin)?;
			ensure!(OuterSigner::<T>::get().as_ref() == Some(&who), Error::<T>::MustBeDirectSigner);
			Ok(who)
		}

		/// Whether `request_unbind` from `who` would succeed now. The transaction extension and the
		/// fee waiver both use it: a request that would fail is not valid without a PQC signature.
		pub fn request_allowed(who: &T::AccountId) -> bool {
			let now = frame_system::Pallet::<T>::block_number();
			PqcKeys::<T>::contains_key(who) &&
				!RecoveryDisabled::<T>::contains_key(who) &&
				!PendingUnbind::<T>::contains_key(who) &&
				NextUnbindRequest::<T>::get(who).is_none_or(|at| now >= at)
		}

		/// Whether `finish_unbind` from `who` would succeed now.
		pub fn finish_due(who: &T::AccountId) -> bool {
			PendingUnbind::<T>::get(who).is_some_and(|at| frame_system::Pallet::<T>::block_number() >= at)
		}

		/// Remove a pending recovery unbind, if any, say so, and start the cooldown before the
		/// next request.
		fn cancel_pending(who: &T::AccountId) {
			if PendingUnbind::<T>::take(who).is_some() {
				let next = frame_system::Pallet::<T>::block_number().saturating_add(T::UnbindCooldown::get());
				NextUnbindRequest::<T>::insert(who, next);
				Self::deposit_event(Event::UnbindCancelled { who: who.clone() });
			}
		}

		fn remove_key(who: T::AccountId) -> DispatchResult {
			let record = PqcKeys::<T>::take(&who).ok_or(Error::<T>::NotBound)?;
			RecoveryDisabled::<T>::remove(&who);
			NextUnbindRequest::<T>::remove(&who);
			if !record.deposit.is_zero() {
				T::Currency::release(&HoldReason::PqcKey.into(), &who, record.deposit, Precision::BestEffort)?;
			}
			Self::deposit_event(Event::KeyUnbound { who });
			Ok(())
		}

		fn check_proof(who: &T::AccountId, public: &PqcPublicKey, proof: &PqcSignature) -> bool {
			verify(public, CONTEXT_BIND, &Self::bind_message(who, public), proof)
		}

		/// Deposit for one record, sized by its maximum encoded length.
		pub fn deposit_for() -> BalanceOf<T> {
			let bytes: BalanceOf<T> = (PqcKeyRecord::<T>::max_encoded_len() as u32).into();
			T::DepositBase::get().saturating_add(T::DepositPerByte::get().saturating_mul(bytes))
		}
	}
}
