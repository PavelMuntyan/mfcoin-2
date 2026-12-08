//! Weights for `pallet_pqc_keys`, measured on 2026-12-08 with the Substrate benchmark CLI 53.0.0.
//! Measurements: 50 steps and 20 repeats, compiled Wasm, `--chain dev`, on an Apple M2 Pro laptop.
//! The laptop is NOT the reference validator machine: rerun on the reference hardware before any
//! Testnet use. The raw CLI output is kept in `docs/PQC-SPEC-11.3.md`, section 11.
//!
//! For comparison, the same run measured `frame_benchmarking::sr25519_verification` at 34.6 µs
//! per signature. That check runs as a native host function; ML-DSA-65 runs inside the Wasm
//! runtime.
//!
//! Storage proof sizes: a `PqcKeys` entry is at most 2,021 bytes, which adds 4,496 to the estimate.

use core::marker::PhantomData;
use frame_support::{traits::Get, weights::Weight};

pub trait WeightInfo {
	fn bind_pqc_key() -> Weight;
	fn rotate_pqc_key() -> Weight;
	fn unbind_pqc_key() -> Weight;
	fn set_binding_closed() -> Weight;
	/// `CheckPqcSignature` on a transaction without a PQC signature.
	fn check_legacy() -> Weight;
	/// `CheckPqcSignature` on a hybrid transaction, including ML-DSA-65 verification.
	fn check_hybrid() -> Weight;
}

pub struct SubstrateWeight<T>(PhantomData<T>);
impl<T: frame_system::Config> WeightInfo for SubstrateWeight<T> {
	/// Reads `BindingClosed`, `PqcKeys`, `System::BlockHash` and `Balances::Holds`.
	/// Writes `PqcKeys` and `Balances::Holds`. Minimum 254 µs.
	fn bind_pqc_key() -> Weight {
		Weight::from_parts(265_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(4, 2))
	}
	/// Reads `PqcKeys` and `System::BlockHash`; writes `PqcKeys`. Minimum 219 µs.
	fn rotate_pqc_key() -> Weight {
		Weight::from_parts(221_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(2, 1))
	}
	/// Reads and writes `PqcKeys` and `Balances::Holds`. Minimum 40 µs.
	fn unbind_pqc_key() -> Weight {
		Weight::from_parts(41_000_000, 5486).saturating_add(T::DbWeight::get().reads_writes(2, 2))
	}
	/// Writes `BindingClosed`.
	fn set_binding_closed() -> Weight {
		Weight::from_parts(5_000_000, 0).saturating_add(T::DbWeight::get().writes(1))
	}
	/// Reads `PqcKeys`, which is empty for a legacy account.
	fn check_legacy() -> Weight {
		Weight::from_parts(3_000_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
	/// Reads `PqcKeys` and verifies ML-DSA-65. Minimum 203 µs.
	fn check_hybrid() -> Weight {
		Weight::from_parts(204_000_000, 5486).saturating_add(T::DbWeight::get().reads(1))
	}
}

impl WeightInfo for () {
	fn bind_pqc_key() -> Weight { Weight::zero() }
	fn rotate_pqc_key() -> Weight { Weight::zero() }
	fn unbind_pqc_key() -> Weight { Weight::zero() }
	fn set_binding_closed() -> Weight { Weight::zero() }
	fn check_legacy() -> Weight { Weight::zero() }
	fn check_hybrid() -> Weight { Weight::zero() }
}
