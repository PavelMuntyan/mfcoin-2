//! Weights for `pallet_pqc_keys`, measured on 2026-12-08 with the Substrate benchmark CLI 53.0.0.
//! Measurements: 50 steps and 20 repeats, compiled Wasm, `--chain dev`, on two machines. Each
//! weight below is the slower of the two:
//! - Apple M2 Pro laptop: check_hybrid 204 µs, bind 265 µs; Sr25519 baseline 34.6 µs.
//! - GitHub runner, AMD EPYC 9V74 (4 vCPU): check_hybrid 352 µs, bind 438 µs; Sr25519 38 µs.
//!   This is workflow `.github/workflows/pqc-weights.yml`, run 48138619546.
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
	/// Reads `PqcKeys` and `System::BlockHash`; writes `PqcKeys`. EPYC 381 µs, M2 221 µs.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(380_800_000, 5486).saturating_add(T::DbWeight::get().reads_writes(2, 1))
	}
	/// Reads and writes `PqcKeys` and `Balances::Holds`. EPYC 56 µs, M2 41 µs.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(56_400_000, 5486).saturating_add(T::DbWeight::get().reads_writes(2, 2))
	}
	/// Writes `BindingClosed`.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(6_000_000, 0).saturating_add(T::DbWeight::get().writes(1))
	}
	/// Reads `PqcKeys` and `PendingUnbind`; writes `PendingUnbind`. Not measured yet: set from
	/// `set_binding_closed`-like storage work with a 4× margin.
	fn request_unbind() -> Weight {
		Weight::from_parts(25_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(2, 1))
	}
	/// Reads and writes `PendingUnbind`. Not measured yet.
	fn cancel_unbind() -> Weight {
		Weight::from_parts(20_000_000, 3000).saturating_add(T::DbWeight::get().reads_writes(1, 1))
	}
	/// Like `unbind_pqc_key` plus `PendingUnbind`. Not measured yet: `unbind_pqc_key` with a margin.
	fn finish_unbind() -> Weight {
		Weight::from_parts(80_000_000, 8486).saturating_add(T::DbWeight::get().reads_writes(3, 3))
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
	fn check_legacy() -> Weight { Weight::zero() }
	fn check_hybrid() -> Weight { Weight::zero() }
}
