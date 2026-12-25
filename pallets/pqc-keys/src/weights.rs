//! Weights for `pallet_pqc_keys` (spec 1.1, finding M05), measured with the Substrate benchmark CLI
//! 53.0.0: 50 steps, 20 repeats, compiled Wasm, `--chain dev`.
//!
//! Reference machine: Node 1 (Intel Xeon E3-1240 v3, 3.4 GHz, Ubuntu 22.04), the Main Net
//! validator 1 host, measured on 2026-12-14 with the node built by CI from commit f3b20bc
//! (binary sha256 22959fe9…cd32), on one core at the lowest priority, with the worst cases:
//! `rotate_pqc_key` and `unbind_pqc_key` with a pending recovery request, `set_binding_closed` as
//! the signed governance account, `check_hybrid` as `CheckPqcSignature` + `VerifyPqcSignature`.
//! It is slower than every CI CPU on every call, so it sets each weight.
//!
//! 2026-12-15, fips204 0.5.1 (commit 666c01d, bench binary sha256 e83aab1c…1804, CI run 49627016257):
//! three more Node 1 runs, same settings. Repeated runs on the live validator differ by up to 9 %
//! (`rotate_pqc_key` 511.3 to 545.0 µs) and the 0.5.0 run of the same day already exceeded several
//! weights, so the spread is measurement noise, not a 0.5.1 slowdown (`check_hybrid` median 455.4 µs
//! against 452.0 and 455.9 on 0.5.0). Each weight is now the largest of the five Node 1 runs
//! (2026-12-14, 2026-12-15 on 0.5.0, three on 0.5.1) plus 10 %, rounded up to 0.1 µs; the five
//! values are listed in each comment in that order.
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
	/// `PqcKeys` and `Balances::Holds`. 7763 499.2 µs, 9V74 413.8, 9V45 273.8. Node 1 runs: 579.9, 550.9, 554.7, 556.2, 573.1 µs.
	fn bind_pqc_key() -> Weight {
		Weight::from_parts(638_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(4, 2))
	}
	/// Reads `PqcKeys`, `System::BlockHash`, `Balances::Holds` and `PendingUnbind`; writes
	/// `PqcKeys`, `Balances::Holds`, `PendingUnbind` and `NextUnbindRequest`. 9V74 with a pending
	/// request 365.2 µs × 1.206; 7763 without 439.3. Node 1 runs: 501.6, 507.1, 516.9, 545.0, 511.3 µs.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(599_500_000, 10555).saturating_add(T::DbWeight::get().reads_writes(4, 4))
	}
	/// Reads `PqcKeys`, `Balances::Holds` and `PendingUnbind`; writes them and removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 9V74 with a pending request 71.7 µs × 1.206;
	/// 7763 without 77.5. Node 1 runs: 95.84, 100.2, 99.24, 97.07, 97.06 µs.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(110_300_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 6))
	}
	/// Reads `GovernanceAccount` (signed origin), writes `BindingClosed`. 9V74 as the governance
	/// account 9.1 µs × 1.206; 7763 from Root 10.1. Node 1 runs: 18.77, 18.97, 19.4, 18.52, 18.11 µs.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(21_400_000, 1500).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	/// Reads `PqcKeys`, `RecoveryDisabled`, `PendingUnbind` and `NextUnbindRequest`; writes
	/// `PendingUnbind`. 7763 29.5 µs, 9V74 23.1. Node 1 runs: 34.48, 36.1, 35.03, 34.63, 34.64 µs.
	fn request_unbind() -> Weight {
		Weight::from_parts(39_800_000, 8013).saturating_add(T::DbWeight::get().reads_writes(4, 1))
	}
	/// Reads and writes `PendingUnbind`; writes `NextUnbindRequest`. 7763 24.3 µs, 9V74 17.8. Node 1 runs: 28.95, 30.46, 29.64, 28.66, 28.93 µs.
	fn cancel_unbind() -> Weight {
		Weight::from_parts(33_600_000, 3515).saturating_add(T::DbWeight::get().reads_writes(1, 2))
	}
	/// Reads and writes `PendingUnbind`, `PqcKeys` and `Balances::Holds`; removes
	/// `NextUnbindRequest` and `RecoveryDisabled`. 7763 82.6 µs, 9V74 68.4 (× 1.206 = 82.4). Node 1 runs: 115.5, 95.63, 93.84, 91.52, 92.87 µs.
	fn finish_unbind() -> Weight {
		Weight::from_parts(127_100_000, 10555).saturating_add(T::DbWeight::get().reads_writes(3, 5))
	}
	/// Reads `PqcKeys`; writes `RecoveryDisabled` and `PendingUnbind`. 7763 29.1 µs, 9V74 22.0. Node 1 runs: 35.16, 39.71, 39.69, 38.26, 38.23 µs.
	fn set_recovery_allowed() -> Weight {
		// V11-02: switching off also writes `NextUnbindRequest`; the runs from 2026-12-15 on measure
		// that path.
		Weight::from_parts(43_700_000, 8013).saturating_add(T::DbWeight::get().reads_writes(2, 3))
	}
	/// Reads `PqcKeys`, which is empty for a legacy account. 7763 4.6 µs, 9V74 3.3. Node 1 runs: 5.574, 7.021, 6.6, 6.603, 6.744 µs.
	fn check_legacy() -> Weight {
		Weight::from_parts(7_800_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
	/// Reads `PqcKeys` and verifies ML-DSA-65. 9V74 both halves 323.2 µs × 1.206; 7763 389.3. Node 1 runs: 452.0, 455.9, 483.5, 454.8, 455.4 µs.
	fn check_hybrid() -> Weight {
		Weight::from_parts(531_900_000, 5486).saturating_add(T::DbWeight::get().reads(1))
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
