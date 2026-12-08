use crate::{
    Config, LegacyValidatorUnissuedTotal, Pallet, ValidatorAccrued, ValidatorCreditTotal,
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
