use crate::{Config, IssuerChange, IssuerChangeSequence, Pallet, PendingIssuerChanges, ScheduledIssuerChange};
use core::marker::PhantomData;
use frame_support::{
	pallet_prelude::StorageVersion,
	traits::{Get, OnRuntimeUpgrade},
	weights::Weight,
};

/// Runtime 127 (M-03): pending issuer changes get the current governance epoch, an expiry
/// `IssuerChangeWindow` after `execute_at`, and a sequence per (kind, issuer). None were pending on
/// Main Net or Testnet 2 when this was written; the migration keeps any that appear before the upgrade.
pub struct MigrateIssuerChangesToV1<T>(PhantomData<T>);

impl<T: Config> OnRuntimeUpgrade for MigrateIssuerChangesToV1<T> {
	fn on_runtime_upgrade() -> Weight {
		if StorageVersion::get::<Pallet<T>>() >= StorageVersion::new(1) {
			return T::DbWeight::get().reads(1);
		}
		let mut changes = 0u64;
		PendingIssuerChanges::<T>::translate::<IssuerChange<T::AccountId>, _>(|_, old| {
			changes = changes.saturating_add(1);
			let sequence = IssuerChangeSequence::<T>::get(old.kind, &old.issuer).saturating_add(1);
			IssuerChangeSequence::<T>::insert(old.kind, &old.issuer, sequence);
			Some(ScheduledIssuerChange {
				kind: old.kind,
				issuer: old.issuer,
				allowed: old.allowed,
				execute_at: old.execute_at,
				epoch: T::GovernanceEpoch::get(),
				expires_at: old.execute_at.saturating_add(T::IssuerChangeWindow::get()),
				sequence,
			})
		});
		StorageVersion::new(1).put::<Pallet<T>>();
		T::DbWeight::get().reads_writes(changes.saturating_mul(3).saturating_add(2), changes.saturating_mul(2).saturating_add(1))
	}
}
