//! Weights for `pallet_pqc_keys` (spec 1.1, finding M05), measured with the Substrate benchmark CLI
//! 53.0.0: 50 steps, 20 repeats, compiled Wasm, `--chain dev`. Each weight is the slowest of:
//! - AMD EPYC 7763 runner, run 49177318278 (2026-12-13), the slowest machine measured;
//! - AMD EPYC 9V45 runner, run 49182721017 (2026-12-13);
//! - AMD EPYC 9V74 runner, run 49206748171 (2026-12-14, commit 0d7bd0e), with the worst cases:
//!   `rotate_pqc_key` and `unbind_pqc_key` with a pending recovery request, `set_binding_closed` as
//!   the signed governance account, `check_hybrid` as `CheckPqcSignature` + `VerifyPqcSignature`.
//!   Those times are scaled to the 7763 by 1.206, the 7763/9V74 ratio of `bind_pqc_key`
//!   (499.2 / 413.8);
//! - the 2026-12-08 values (EPYC 9V74 run 48138619546, Apple M2 Pro).
//! None is the reference validator machine: rerun there before the Testnet (spec section 13).
//!
//! Sr25519 verification runs as a native host function; ML-DSA-65 runs inside the Wasm runtime,
//! about 6 to 10 times slower.
//!
//! Storage counts are the larger of the benchmark and a count from the code. Proof sizes: a
//! `PqcKeys` entry is at most 2,021 bytes, which adds 4,496 to the estimate.

use core::marker::PhantomData;
use frame_support::{traits::Get, weights::Weight};

pub trait WeightInfo {
	fn bind_pqc_key() -> Weight;
	fn rotate_pqc_key() -> Weight;
	fn unbind_pqc_key() -> Weight;
	fn set_binding_closed() -> Weight;
	fn request_unbind() -> Weight;
	fn cancel_unbind() -> Weight;
	fn finish_unbind() -> Weight;
	fn set_recovery_allowed() -> Weight;
	/// `CheckPqcSignature` on a transaction without a PQC signature.
	fn check_legacy() -> Weight;
	/// `CheckPqcSignature` on a hybrid transaction, including ML-DSA-65 verification.
	fn check_hybrid() -> Weight;
}

pub struct SubstrateWeight<T>(PhantomData<T>);
impl<T: frame_system::Config> WeightInfo for SubstrateWeight<T> {
	/// Reads `BindingClosed`, `PqcKeys`, `System::BlockHash` and `Balances::Holds`. Writes
	/// `PqcKeys` and `Balances::Holds`. 7763 499.2 µs, 9V74 413.8, 9V45 273.8.
	fn bind_pqc_key() -> Weight {
		Weight::from_parts(499_200_000, 5486).saturating_add(T::DbWeight::get().reads_writes(4, 2))
	}
	/// Reads `PqcKeys`, `System::BlockHash`, `Balances::Holds` and `PendingUnbind`; writes
	/// `PqcKeys`, `Balances::Holds`, `PendingUnbind` and `NextUnbindRequest`. 9V74 with a pending
	/// request 365.2 µs × 1.206; 7763 without 439.3.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(440_600_000, 10555).saturating_add(T::DbWeight::get().reads_writes(4, 4))
	}
	/// Reads `PqcKeys`, `Balances::Holds` and `PendingUnbind`; writes them and removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 9V74 with a pending request 71.7 µs × 1.206;
	/// 7763 without 77.5.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(86_500_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 6))
	}
	/// Reads `GovernanceAccount` (signed origin), writes `BindingClosed`. 9V74 as the governance
	/// account 9.1 µs × 1.206; 7763 from Root 10.1.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(11_000_000, 1500).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	/// Reads `PqcKeys`, `RecoveryDisabled`, `PendingUnbind` and `NextUnbindRequest`; writes
	/// `PendingUnbind`. 7763 29.5 µs, 9V74 23.1.
	fn request_unbind() -> Weight {
		Weight::from_parts(29_600_000, 8013).saturating_add(T::DbWeight::get().reads_writes(4, 1))
	}
	/// Reads and writes `PendingUnbind`; writes `NextUnbindRequest`. 7763 24.3 µs, 9V74 17.8.
	fn cancel_unbind() -> Weight {
		Weight::from_parts(24_300_000, 3515).saturating_add(T::DbWeight::get().reads_writes(1, 2))
	}
	/// Reads and writes `PendingUnbind`, `PqcKeys` and `Balances::Holds`; removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 7763 82.6 µs, 9V74 68.4 (× 1.206 = 82.4).
	fn finish_unbind() -> Weight {
		Weight::from_parts(82_600_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 5))
	}
	/// Reads `PqcKeys`; writes `RecoveryDisabled` and `PendingUnbind`. 7763 29.1 µs, 9V74 22.0.
	fn set_recovery_allowed() -> Weight {
		Weight::from_parts(29_200_000, 8013).saturating_add(T::DbWeight::get().reads_writes(2, 2))
	}
	/// Reads `PqcKeys`, which is empty for a legacy account. 7763 4.6 µs, 9V74 3.3.
	fn check_legacy() -> Weight {
		Weight::from_parts(4_700_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
	/// Reads `PqcKeys` and verifies ML-DSA-65. 9V74 both halves 323.2 µs × 1.206; 7763 389.3.
	fn check_hybrid() -> Weight {
		Weight::from_parts(389_800_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
}

impl WeightInfo for () {
	fn bind_pqc_key() -> Weight { Weight::zero() }
	fn rotate_pqc_key() -> Weight { Weight::zero() }
	fn unbind_pqc_key() -> Weight { Weight::zero() }
	fn set_binding_closed() -> Weight { Weight::zero() }
	fn request_unbind() -> Weight { Weight::zero() }
	fn cancel_unbind() -> Weight { Weight::zero() }
	fn finish_unbind() -> Weight { Weight::zero() }
	fn set_recovery_allowed() -> Weight { Weight::zero() }
	fn check_legacy() -> Weight { Weight::zero() }
	fn check_hybrid() -> Weight { Weight::zero() }
}
