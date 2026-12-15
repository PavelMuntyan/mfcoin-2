//! Weights for `pallet_pqc_keys` (spec 1.1, finding M05), measured with the Substrate benchmark CLI
//! 53.0.0: 50 steps, 20 repeats, compiled Wasm, `--chain dev`.
//!
//! Reference machine: Node 1 (Intel Xeon E3-1240 v3, 3.4 GHz, Ubuntu 22.04), the Main Net
//! validator 1 host, measured on 2026-12-14 with the node built by CI from commit f3b20bc
//! (binary sha256 22959fe9…cd32), on one core at the lowest priority, with the worst cases:
//! `rotate_pqc_key` and `unbind_pqc_key` with a pending recovery request, `set_binding_closed` as
//! the signed governance account, `check_hybrid` as `CheckPqcSignature` + `VerifyPqcSignature`.
//! It is slower than every CI CPU on every call, so it sets each weight (rounded up to 0.1 µs).
//! The earlier CI maxima (AMD EPYC 7763 run 49177318278, 9V45 run 49182721017, 9V74 run
//! 49206748171 scaled by 1.206) are kept in each comment for comparison.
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
	/// `PqcKeys` and `Balances::Holds`. 7763 499.2 µs, 9V74 413.8, 9V45 273.8. Node 1: 579.9 µs.
	fn bind_pqc_key() -> Weight {
		Weight::from_parts(580_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(4, 2))
	}
	/// Reads `PqcKeys`, `System::BlockHash`, `Balances::Holds` and `PendingUnbind`; writes
	/// `PqcKeys`, `Balances::Holds`, `PendingUnbind` and `NextUnbindRequest`. 9V74 with a pending
	/// request 365.2 µs × 1.206; 7763 without 439.3. Node 1: 501.6 µs.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(501_600_000, 10555).saturating_add(T::DbWeight::get().reads_writes(4, 4))
	}
	/// Reads `PqcKeys`, `Balances::Holds` and `PendingUnbind`; writes them and removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 9V74 with a pending request 71.7 µs × 1.206;
	/// 7763 without 77.5. Node 1: 95.84 µs.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(95_900_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 6))
	}
	/// Reads `GovernanceAccount` (signed origin), writes `BindingClosed`. 9V74 as the governance
	/// account 9.1 µs × 1.206; 7763 from Root 10.1. Node 1: 18.77 µs.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(18_800_000, 1500).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	/// Reads `PqcKeys`, `RecoveryDisabled`, `PendingUnbind` and `NextUnbindRequest`; writes
	/// `PendingUnbind`. 7763 29.5 µs, 9V74 23.1. Node 1: 34.48 µs.
	fn request_unbind() -> Weight {
		Weight::from_parts(34_500_000, 8013).saturating_add(T::DbWeight::get().reads_writes(4, 1))
	}
	/// Reads and writes `PendingUnbind`; writes `NextUnbindRequest`. 7763 24.3 µs, 9V74 17.8. Node 1: 28.95 µs.
	fn cancel_unbind() -> Weight {
		Weight::from_parts(29_000_000, 3515).saturating_add(T::DbWeight::get().reads_writes(1, 2))
	}
	/// Reads and writes `PendingUnbind`, `PqcKeys` and `Balances::Holds`; removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 7763 82.6 µs, 9V74 68.4 (× 1.206 = 82.4). Node 1: 115.5 µs.
	fn finish_unbind() -> Weight {
		Weight::from_parts(115_500_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 5))
	}
	/// Reads `PqcKeys`; writes `RecoveryDisabled` and `PendingUnbind`. 7763 29.1 µs, 9V74 22.0. Node 1: 35.16 µs.
	fn set_recovery_allowed() -> Weight {
		// V11-02: switching off also writes `NextUnbindRequest`. The base time keeps a margin
		// over the Node 1 measurement of the previous path until it is measured again.
		Weight::from_parts(40_000_000, 8013).saturating_add(T::DbWeight::get().reads_writes(2, 3))
	}
	/// Reads `PqcKeys`, which is empty for a legacy account. 7763 4.6 µs, 9V74 3.3. Node 1: 5.574 µs.
	fn check_legacy() -> Weight {
		Weight::from_parts(5_600_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
	/// Reads `PqcKeys` and verifies ML-DSA-65. 9V74 both halves 323.2 µs × 1.206; 7763 389.3. Node 1: 452.0 µs.
	fn check_hybrid() -> Weight {
		Weight::from_parts(452_000_000, 5486).saturating_add(T::DbWeight::get().reads(1))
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
