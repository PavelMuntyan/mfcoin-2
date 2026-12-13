//! One-off cleanup for a runtime that removes the stage 11.3 `pqc-keys` pallet, that is a rollback
//! from a PQC runtime to code without it.
//!
//! Without it, a rollback leaves every binding deposit reserved under a hold reason the runtime can
//! no longer decode, so it can never be released, and leaves the `PqcKeys` storage behind.
//!
//! For each account in `PqcKeys::PqcKeys` it:
//! 1. removes the PQC entries from the account's raw `Balances::Holds`;
//! 2. unreserves the same amount, through `pallet_balances`, so the consumer reference is dropped
//!    too.
//!
//! Then it clears every key under the `PqcKeys` pallet prefix.
//!
//! Assumptions, checked against the PQC runtime's metadata:
//! - every hold reason of the removed runtime encodes as two bytes, pallet index and variant;
//! - `pqc-keys` has `pallet_index(PALLET_INDEX)` and `HoldReason::PqcKey` is variant 0;
//! - the map uses `Blake2_128Concat` with a 32-byte account.
//!
//! The work is linear in the number of bound accounts and runs in one block: about 3 reads and
//! 3 writes per account. Count the bindings before a Main Net rollback; above a few thousand, use a
//! multi-block migration instead.
//!
//! Include it in exactly one runtime, the rollback, then remove it. A second run finds nothing.

use crate::{AccountId, Balance, Balances, Runtime};
use alloc::vec::Vec;
use codec::{Compact, Decode, Encode};
use frame_support::{
	storage::unhashed,
	traits::{OnRuntimeUpgrade, ReservableCurrency},
	weights::Weight,
	StorageHasher, Twox128,
};

/// Size of one encoded hold entry: two-byte reason and a `u128` amount.
const ENTRY: usize = 2 + 16;

pub struct ClearPqcKeys<const PALLET_INDEX: u8>;

/// What the migration did, for tests and logs.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
	pub accounts: u32,
	pub released: Balance,
	/// Accounts whose holds did not parse; their deposit stays reserved.
	pub skipped: u32,
	pub keys_removed: u32,
}

impl<const PALLET_INDEX: u8> ClearPqcKeys<PALLET_INDEX> {
	fn bound_accounts() -> Vec<AccountId> {
		let map_prefix = [Twox128::hash(b"PqcKeys"), Twox128::hash(b"PqcKeys")].concat();
		let mut accounts = Vec::new();
		let mut key = map_prefix.clone();
		while let Some(next) = sp_io::storage::next_key(&key) {
			if !next.starts_with(&map_prefix) {
				break;
			}
			// Blake2_128Concat: 16 bytes of hash, then the encoded account.
			if let Some(mut raw) = next.get(map_prefix.len() + 16..) {
				if let Ok(who) = AccountId::decode(&mut raw) {
					accounts.push(who);
				}
			}
			key = next;
		}
		accounts
	}

	/// Remove the PQC entries from the raw holds; returns the amount removed, or None if the holds
	/// do not parse (then nothing is changed).
	fn take_pqc_holds(who: &AccountId) -> Option<Balance> {
		let key = pallet_balances::Holds::<Runtime>::hashed_key_for(who);
		let Some(raw) = unhashed::get_raw(&key) else { return Some(0) };
		let mut input = &raw[..];
		let Compact(count) = Compact::<u32>::decode(&mut input).ok()?;
		if input.len() != count as usize * ENTRY {
			return None;
		}
		let mut released: Balance = 0;
		let mut kept = Vec::new();
		let mut kept_count = 0u32;
		for entry in input.chunks_exact(ENTRY) {
			let amount = Balance::decode(&mut &entry[2..]).ok()?;
			if entry[0] == PALLET_INDEX && entry[1] == 0 {
				released = released.saturating_add(amount);
			} else {
				kept.extend_from_slice(entry);
				kept_count += 1;
			}
		}
		if kept_count == 0 {
			unhashed::kill(&key);
		} else {
			let mut value = Compact(kept_count).encode();
			value.extend(kept);
			unhashed::put_raw(&key, &value);
		}
		Some(released)
	}

	pub fn run() -> Outcome {
		let mut outcome = Outcome::default();
		// Map entries of accounts whose holds did not parse: kept, so the record of the deposit
		// survives for a later, corrected cleanup (review finding M03).
		let mut kept_entries = Vec::new();
		let map_prefix = [Twox128::hash(b"PqcKeys"), Twox128::hash(b"PqcKeys")].concat();
		for who in Self::bound_accounts() {
			outcome.accounts += 1;
			match Self::take_pqc_holds(&who) {
				Some(amount) => {
					let not_released = Balances::unreserve(&who, amount);
					outcome.released = outcome.released.saturating_add(amount - not_released);
				},
				None => {
					outcome.skipped += 1;
					let key = [map_prefix.clone(), frame_support::Blake2_128Concat::hash(&who.encode())].concat();
					if let Some(value) = unhashed::get_raw(&key) {
						kept_entries.push((key, value));
					}
				},
			}
		}
		// Count first: `clear_prefix` reports only keys already in the backend, not in the overlay.
		let prefix = Twox128::hash(b"PqcKeys");
		let mut key = prefix.to_vec();
		while let Some(next) = sp_io::storage::next_key(&key) {
			if !next.starts_with(&prefix) {
				break;
			}
			outcome.keys_removed += 1;
			key = next;
		}
		let _ = unhashed::clear_prefix(&prefix, None, None);
		for (key, value) in kept_entries {
			unhashed::put_raw(&key, &value);
			outcome.keys_removed = outcome.keys_removed.saturating_sub(1);
		}
		if outcome.skipped > 0 {
			sp_runtime::print("ClearPqcKeys: accounts with unparsable holds kept their PqcKeys entry");
		}
		outcome
	}
}

impl<const PALLET_INDEX: u8> OnRuntimeUpgrade for ClearPqcKeys<PALLET_INDEX> {
	fn on_runtime_upgrade() -> Weight {
		let outcome = Self::run();
		let db = <Runtime as frame_system::Config>::DbWeight::get();
		db.reads_writes(
			3 * u64::from(outcome.accounts) + u64::from(outcome.keys_removed) + 1,
			3 * u64::from(outcome.accounts) + u64::from(outcome.keys_removed),
		)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::UNIT;
	use frame_support::traits::Currency;
	use frame_support::Blake2_128Concat;
	use sp_keyring::Sr25519Keyring;
	use sp_runtime::BuildStorage;

	const INDEX: u8 = 14;

	fn ext() -> sp_io::TestExternalities {
		let mut e = sp_io::TestExternalities::new(
			frame_system::GenesisConfig::<Runtime>::default().build_storage().unwrap(),
		);
		e.execute_with(|| frame_system::Pallet::<Runtime>::set_block_number(1));
		e
	}

	fn pqc_key(who: &AccountId) -> Vec<u8> {
		[Twox128::hash(b"PqcKeys").to_vec(), Twox128::hash(b"PqcKeys").to_vec(), Blake2_128Concat::hash(&who.encode())]
			.concat()
	}

	/// What runtime 123 leaves behind for a bound account with `deposit`.
	fn bind_as_123(who: &AccountId, deposit: Balance, other_hold: Option<(u8, Balance)>) {
		Balances::reserve(who, deposit + other_hold.map_or(0, |h| h.1)).unwrap();
		let mut entries = Vec::new();
		entries.extend([INDEX, 0]);
		entries.extend(deposit.encode());
		let mut count = 1u32;
		if let Some((index, amount)) = other_hold {
			entries.extend([index, 0]);
			entries.extend(amount.encode());
			count += 1;
		}
		let mut value = Compact(count).encode();
		value.extend(entries);
		unhashed::put_raw(&pallet_balances::Holds::<Runtime>::hashed_key_for(who), &value);
		unhashed::put_raw(&pqc_key(who), &[0xAA; 64]);
	}

	#[test]
	fn releases_deposits_and_clears_storage() {
		ext().execute_with(|| {
			let eve = Sr25519Keyring::Eve.to_account_id();
			let ferdie = Sr25519Keyring::Ferdie.to_account_id();
			let dave = Sr25519Keyring::Dave.to_account_id();
			for who in [&eve, &ferdie, &dave] {
				Balances::make_free_balance_be(who, 100 * UNIT);
			}
			let deposit = 207_500_000_000;
			bind_as_123(&eve, deposit, None);
			bind_as_123(&ferdie, deposit, Some((INDEX + 1, 5 * UNIT)));
			// BindingClosed and the storage version live under the same pallet prefix.
			unhashed::put_raw(&[Twox128::hash(b"PqcKeys"), Twox128::hash(b"BindingClosed")].concat(), &[1]);
			assert_eq!(frame_system::Pallet::<Runtime>::consumers(&eve), 1);

			let outcome = ClearPqcKeys::<INDEX>::run();
			assert_eq!(outcome, Outcome { accounts: 2, released: 2 * deposit, skipped: 0, keys_removed: 3 });

			// Eve: deposit back, no holds, no consumer reference left.
			assert_eq!(Balances::free_balance(&eve), 100 * UNIT);
			assert_eq!(Balances::reserved_balance(&eve), 0);
			assert!(unhashed::get_raw(&pallet_balances::Holds::<Runtime>::hashed_key_for(&eve)).is_none());
			assert_eq!(frame_system::Pallet::<Runtime>::consumers(&eve), 0);
			// Ferdie: only the PQC hold is released; the other hold stays.
			assert_eq!(Balances::reserved_balance(&ferdie), 5 * UNIT);
			let mut expected = Compact(1u32).encode();
			expected.extend([INDEX + 1, 0]);
			expected.extend((5 * UNIT).encode());
			assert_eq!(unhashed::get_raw(&pallet_balances::Holds::<Runtime>::hashed_key_for(&ferdie)), Some(expected));
			// Dave was never bound.
			assert_eq!(Balances::free_balance(&dave), 100 * UNIT);
			// Nothing is left under the pallet prefix.
			let prefix = Twox128::hash(b"PqcKeys");
			assert!(sp_io::storage::next_key(&prefix).map_or(true, |k| !k.starts_with(&prefix)));

			// A second run does nothing.
			assert_eq!(ClearPqcKeys::<INDEX>::run(), Outcome::default());
		});
	}

	#[test]
	fn unparsable_holds_are_left_alone() {
		ext().execute_with(|| {
			let eve = Sr25519Keyring::Eve.to_account_id();
			Balances::make_free_balance_be(&eve, 100 * UNIT);
			Balances::reserve(&eve, UNIT).unwrap();
			let key = pallet_balances::Holds::<Runtime>::hashed_key_for(&eve);
			// A three-byte reason: not the layout this migration knows.
			let mut value = Compact(1u32).encode();
			value.extend([INDEX, 0, 0]);
			value.extend(UNIT.encode());
			unhashed::put_raw(&key, &value);
			unhashed::put_raw(&pqc_key(&eve), &[0xAA; 64]);

			let outcome = ClearPqcKeys::<INDEX>::run();
			assert_eq!(outcome.skipped, 1);
			assert_eq!(Balances::reserved_balance(&eve), UNIT);
			assert_eq!(unhashed::get_raw(&key), Some(value));
			// Its PqcKeys entry stays as the record of the locked deposit.
			assert_eq!(unhashed::get_raw(&pqc_key(&eve)), Some(vec![0xAA; 64]));
		});
	}
}
