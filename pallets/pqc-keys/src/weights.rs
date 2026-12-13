//! Weights for `pallet_pqc_keys`, measured on 2026-12-08 with the Substrate benchmark CLI 53.0.0.
//! Measurements: 50 steps and 20 repeats, compiled Wasm, `--chain dev`, on two machines. Each
//! weight below is the slower of the two:
//! - Apple M2 Pro laptop: check_hybrid 204 µs, bind 265 µs; Sr25519 baseline 34.6 µs.
//! - GitHub runner, AMD EPYC 9V74 (4 vCPU): check_hybrid 352 µs, bind 438 µs; Sr25519 38 µs.
//!   This is workflow `.github/workflows/pqc-weights.yml`, run 48138619546.
//! - Recovery calls (`request_unbind`, `cancel_unbind`, `finish_unbind`): run 48217104406 landed on
//!   an Intel Xeon 6975P-C runner, where bind took 333 µs instead of 438 µs. Their weights are the
//!   Xeon times multiplied by 438.3 / 332.7 = 1.317, to stay on the EPYC scale. Proof sizes add
//!   `PendingUnbind` (2,527) and `Balances::Holds` (2,542) to the 988-byte base.
//! Neither is the reference validator machine: rerun there before any Testnet use.
//!
//! Sr25519 verification runs as a native host function; ML-DSA-65 runs inside the Wasm runtime,
//! about 6 to 9 times slower.
//!
//! Storage proof sizes: a `PqcKeys` entry is at most 2,021 bytes, which adds 4,496 to the estimate.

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
	/// Reads `BindingClosed`, `PqcKeys`, `System::BlockHash` and `Balances::Holds`.
	/// Writes `PqcKeys` and `Balances::Holds`. EPYC 438 µs, M2 265 µs.
	fn bind_pqc_key() -> Weight {
		Weight::from_parts(438_300_000, 5486).saturating_add(T::DbWeight::get().reads_writes(4, 2))
	}
	/// Reads `PqcKeys`, `System::BlockHash`, `Balances::Holds` and `PendingUnbind`; writes `PqcKeys`,
	/// `Balances::Holds`, `PendingUnbind` and `NextUnbindRequest`. EPYC 381 µs, M2 221 µs, measured
	/// before spec 1.1 (finding M05): storage counted from the code until the rerun.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(380_800_000, 10555).saturating_add(T::DbWeight::get().reads_writes(4, 4))
	}
	/// Reads `PqcKeys`, `Balances::Holds` and `PendingUnbind`; writes them and removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. EPYC 56 µs, M2 41 µs, measured before spec 1.1.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(56_400_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 6))
	}
	/// Reads `GovernanceAccount` (signed origin), writes `BindingClosed`.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(6_000_000, 1500).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	/// Reads `PqcKeys`, `RecoveryDisabled`, `PendingUnbind` and `NextUnbindRequest`; writes
	/// `PendingUnbind`. Xeon 16.1 µs, scaled 21.2 µs, measured before spec 1.1.
	fn request_unbind() -> Weight {
		Weight::from_parts(21_200_000, 8013).saturating_add(T::DbWeight::get().reads_writes(4, 1))
	}
	/// Reads and writes `PendingUnbind`; writes `NextUnbindRequest`. Xeon 14.0 µs, scaled 18.5 µs.
	fn cancel_unbind() -> Weight {
		Weight::from_parts(18_500_000, 3515).saturating_add(T::DbWeight::get().reads_writes(1, 2))
	}
	/// Reads and writes `PendingUnbind`, `PqcKeys` and `Balances::Holds`; removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. Xeon 53.3 µs, scaled 70.2 µs.
	fn finish_unbind() -> Weight {
		Weight::from_parts(70_200_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 5))
	}
	/// Reads `PqcKeys`; writes `RecoveryDisabled` and `PendingUnbind`. Not measured yet: set to
	/// the `finish_unbind` time, which does more work.
	fn set_recovery_allowed() -> Weight {
		Weight::from_parts(70_200_000, 8013).saturating_add(T::DbWeight::get().reads_writes(2, 2))
	}
	/// Reads `PqcKeys`, which is empty for a legacy account.
	fn check_legacy() -> Weight {
		Weight::from_parts(4_100_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
	/// Reads `PqcKeys` and verifies ML-DSA-65. EPYC 352 µs, M2 204 µs.
	fn check_hybrid() -> Weight {
		Weight::from_parts(351_900_000, 5486).saturating_add(T::DbWeight::get().reads(1))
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
