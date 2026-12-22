use crate::{
    Config, LatestProvenFinalized, LegacyValidatorUnissuedTotal, Pallet, ValidatorAccrued, ValidatorCreditTotal,
    ValidatorObligations, ValidatorPaid, ValidatorReleases,
};
use core::marker::PhantomData;
use frame_support::{
    pallet_prelude::StorageVersion,
    traits::{Get, OnRuntimeUpgrade},
    weights::Weight,
};
use sp_runtime::SaturatedConversion;

pub struct MigrateToV1<T>(PhantomData<T>);

impl<T: Config> OnRuntimeUpgrade for MigrateToV1<T> {
	fn on_runtime_upgrade() -> Weight {
        if StorageVersion::get::<Pallet<T>>() >= StorageVersion::new(1) {
            return Weight::zero();
        }
		let mut live_unreleased = 0u128;
		let mut reads = 4u64;
		for (block, obligation) in ValidatorObligations::<T>::iter() {
			reads = reads.saturating_add(2);
			if !ValidatorReleases::<T>::contains_key(block) {
                live_unreleased =
                    live_unreleased.saturating_add(obligation.amount.saturated_into::<u128>());
			}
		}
		let legacy = ValidatorAccrued::<T>::get()
			.saturated_into::<u128>()
			.saturating_sub(ValidatorPaid::<T>::get().saturated_into::<u128>())
			.saturating_sub(ValidatorCreditTotal::<T>::get().saturated_into::<u128>())
			.saturating_sub(live_unreleased);
		LegacyValidatorUnissuedTotal::<T>::mutate(|total| *total = legacy.saturated_into());
		StorageVersion::new(1).put::<Pallet<T>>();
		T::DbWeight::get().reads_writes(reads, 2)
	}
}

/// Runtime 127: starts `LatestProvenFinalized` from the releases still in storage, so emergency
/// finality recovery does not have to wait for the first release after the upgrade. Every released
/// target was proven final by a GRANDPA commit at or above it. Idempotent.
pub struct SeedProvenFinality<T>(PhantomData<T>);

impl<T: Config> OnRuntimeUpgrade for SeedProvenFinality<T> {
	fn on_runtime_upgrade() -> Weight {
		if LatestProvenFinalized::<T>::exists() {
			return T::DbWeight::get().reads(1);
		}
		let mut reads = 1u64;
		let mut latest = None;
		for block in ValidatorReleases::<T>::iter_keys() {
			reads = reads.saturating_add(1);
			if latest.map_or(true, |known| block > known) {
				latest = Some(block);
			}
		}
		if let Some(block) = latest {
			LatestProvenFinalized::<T>::put(block);
		}
		T::DbWeight::get().reads_writes(reads, 1)
	}
}
