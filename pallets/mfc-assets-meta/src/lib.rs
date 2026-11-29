#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

use alloc::vec::Vec;
use codec::{Decode, Encode, MaxEncodedLen};
use frame_support::pallet_prelude::{BoundedVec, RuntimeDebug, TypeInfo};
use frame_support::traits::tokens::{fungibles::Mutate, Fortitude, Precision, Preservation};
pub use pallet::*;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;
pub mod weights;
pub use weights::*;

pub type LogoMime = BoundedVec<u8, frame_support::traits::ConstU32<16>>;
pub type LogoData = BoundedVec<u8, frame_support::traits::ConstU32<65_536>>;
pub type Website = BoundedVec<u8, frame_support::traits::ConstU32<256>>;
pub type XHandle = BoundedVec<u8, frame_support::traits::ConstU32<64>>;

#[derive(Clone, Decode, Encode, Eq, MaxEncodedLen, PartialEq, RuntimeDebug, TypeInfo)]
pub struct ProjectMetadata {
	pub logo_mime: LogoMime,
	pub logo_data: LogoData,
	pub website: Website,
	pub x_handle: XHandle,
}

#[frame_support::pallet]
pub mod pallet {
	use super::*;
	use frame_support::pallet_prelude::*;
	use frame_system::pallet_prelude::*;

	#[pallet::pallet]
	pub struct Pallet<T>(_);

	#[pallet::config]
	pub trait Config: frame_system::Config + pallet_assets::Config {
		#[allow(deprecated)]
		type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
		type WeightInfo: WeightInfo;
	}

	#[pallet::storage]
	pub type ProjectMetadataOf<T: Config> = StorageMap<_, Blake2_128Concat, T::AssetId, ProjectMetadata, OptionQuery>;

	#[pallet::event]
	#[pallet::generate_deposit(pub(super) fn deposit_event)]
	pub enum Event<T: Config> {
		ProjectMetadataSet { asset_id: T::AssetId, who: T::AccountId },
		ProjectMetadataCleared { asset_id: T::AssetId, who: T::AccountId },
	}

	#[pallet::error]
	pub enum Error<T> {
		AssetNotFound,
		NotIssuer,
		InvalidMime,
		EmptyLogo,
		LogoTooLarge,
		InvalidWebsite,
		InvalidXHandle,
		ZeroAmount,
	}

	#[pallet::call]
	impl<T: Config> Pallet<T> {
		#[pallet::call_index(0)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::set_project_metadata(logo_data.len() as u32))]
		pub fn set_project_metadata(origin: OriginFor<T>, asset_id: T::AssetId, logo_mime: Vec<u8>, logo_data: Vec<u8>, website: Vec<u8>, x_handle: Vec<u8>) -> DispatchResult {
			let who = Self::assert_issuer(origin, asset_id.clone())?;
			if logo_mime != b"image/png" && logo_mime != b"image/jpeg" {
				return Err(Error::<T>::InvalidMime.into());
			}
			if logo_data.is_empty() {
				return Err(Error::<T>::EmptyLogo.into());
			}
			if logo_data.len() > 65_536 {
				return Err(Error::<T>::LogoTooLarge.into());
			}
			if !website.is_empty() && !website.starts_with(b"https://") {
				return Err(Error::<T>::InvalidWebsite.into());
			}
			if !x_handle.is_empty() && (x_handle.len() < 2 || !x_handle.starts_with(b"@")) {
				return Err(Error::<T>::InvalidXHandle.into());
			}
			let metadata = ProjectMetadata {
				logo_mime: logo_mime.try_into().map_err(|_| Error::<T>::InvalidMime)?,
				logo_data: logo_data.try_into().map_err(|_| Error::<T>::LogoTooLarge)?,
				website: website.try_into().map_err(|_| Error::<T>::InvalidWebsite)?,
				x_handle: x_handle.try_into().map_err(|_| Error::<T>::InvalidXHandle)?,
			};
			ProjectMetadataOf::<T>::insert(asset_id.clone(), metadata);
			Self::deposit_event(Event::ProjectMetadataSet { asset_id, who });
			Ok(())
		}

		#[pallet::call_index(1)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::clear_project_metadata())]
		pub fn clear_project_metadata(origin: OriginFor<T>, asset_id: T::AssetId) -> DispatchResult {
			let who = Self::assert_issuer(origin, asset_id.clone())?;
			ProjectMetadataOf::<T>::remove(asset_id.clone());
			Self::deposit_event(Event::ProjectMetadataCleared { asset_id, who });
			Ok(())
		}

		#[pallet::call_index(2)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::burn_owned())]
		pub fn burn_owned(origin: OriginFor<T>, asset_id: T::AssetId, amount: T::Balance) -> DispatchResult {
			let who = ensure_signed(origin)?;
			if amount == T::Balance::default() {
				return Err(Error::<T>::ZeroAmount.into());
			}
			pallet_assets::Pallet::<T>::burn_from(asset_id, &who, amount, Preservation::Expendable, Precision::Exact, Fortitude::Polite)?;
			Ok(())
		}
	}

	impl<T: Config> Pallet<T> {
		fn assert_issuer(origin: OriginFor<T>, asset_id: T::AssetId) -> Result<T::AccountId, DispatchError> {
			let who: T::AccountId = ensure_signed(origin)?;
			let details = pallet_assets::Asset::<T>::get(asset_id).ok_or(Error::<T>::AssetNotFound)?;
			if details.issuer != who {
				return Err(Error::<T>::NotIssuer.into());
			}
			Ok(who)
		}
	}
}
