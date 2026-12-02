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

fn dimensions_valid(width: u32, height: u32) -> bool {
	width > 0 && height > 0 && width <= 800 && height <= 800
}

fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
	if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
		return None;
	}
	Some((
		u32::from_be_bytes(data[16..20].try_into().ok()?),
		u32::from_be_bytes(data[20..24].try_into().ok()?),
	))
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
	if data.len() < 4 || data[..3] != [0xff, 0xd8, 0xff] {
		return None;
	}
	let mut offset = 2usize;
	while offset + 4 <= data.len() {
		if data[offset] != 0xff {
			offset += 1;
			continue;
		}
		while offset < data.len() && data[offset] == 0xff {
			offset += 1;
		}
		if offset >= data.len() {
			return None;
		}
		let marker = data[offset];
		offset += 1;
		if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
			continue;
		}
		if marker == 0xd9 || offset + 2 > data.len() {
			return None;
		}
		let length = u16::from_be_bytes([data[offset], data[offset + 1]]) as usize;
		if length < 2 || offset + length > data.len() {
			return None;
		}
		if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
			if length < 7 {
				return None;
			}
			let height = u16::from_be_bytes([data[offset + 3], data[offset + 4]]) as u32;
			let width = u16::from_be_bytes([data[offset + 5], data[offset + 6]]) as u32;
			return Some((width, height));
		}
		offset += length;
	}
	None
}

fn image_valid(mime: &[u8], data: &[u8]) -> bool {
	let dimensions = if mime == b"image/png" {
		png_dimensions(data)
	} else if mime == b"image/jpeg" {
		jpeg_dimensions(data)
	} else {
		return false;
	};
	dimensions.map(|(width, height)| dimensions_valid(width, height)).unwrap_or(false)
}

fn website_valid(website: &[u8]) -> bool {
	if website.is_empty() {
		return true;
	}
	if !website.starts_with(b"https://") || website.iter().any(|byte| !(0x21..=0x7e).contains(byte)) {
		return false;
	}
	let remainder = &website[8..];
	let authority_end = remainder.iter().position(|byte| matches!(byte, b'/' | b'?' | b'#')).unwrap_or(remainder.len());
	let authority = &remainder[..authority_end];
	!authority.is_empty() && !authority.contains(&b'@') && !authority.contains(&b'\\')
}

fn x_handle_valid(handle: &[u8]) -> bool {
	handle.is_empty() || (2..=16).contains(&handle.len())
		&& handle[0] == b'@'
		&& handle[1..].iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

#[frame_support::pallet]
pub mod pallet {
	use super::*;
	use frame_support::{pallet_prelude::*, traits::ReservableCurrency};
	use frame_system::pallet_prelude::*;
	use frame_support::sp_runtime::traits::{SaturatedConversion, Saturating};

	#[pallet::pallet]
	pub struct Pallet<T>(_);

	type BalanceOf<T> = <<T as pallet_assets::Config>::Currency as frame_support::traits::Currency<
		<T as frame_system::Config>::AccountId
	>>::Balance;

	#[pallet::config]
	pub trait Config: frame_system::Config + pallet_assets::Config {
		#[allow(deprecated)]
		type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
		type MetadataDepositPerByte: Get<BalanceOf<Self>>;
		type WeightInfo: WeightInfo;
	}

	#[pallet::storage]
	pub type ProjectMetadataOf<T: Config> = StorageMap<_, Blake2_128Concat, T::AssetId, ProjectMetadata, OptionQuery>;

	#[pallet::storage]
	pub type ProjectMetadataDepositOf<T: Config> = StorageMap<_, Blake2_128Concat, T::AssetId, BalanceOf<T>, ValueQuery>;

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
		InvalidImage,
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
			if !image_valid(&logo_mime, &logo_data) {
				return Err(Error::<T>::InvalidImage.into());
			}
			if !website_valid(&website) {
				return Err(Error::<T>::InvalidWebsite.into());
			}
			if !x_handle_valid(&x_handle) {
				return Err(Error::<T>::InvalidXHandle.into());
			}
			let logo_size: BalanceOf<T> = (logo_data.len() as u32).saturated_into();
			let metadata = ProjectMetadata {
				logo_mime: logo_mime.try_into().map_err(|_| Error::<T>::InvalidMime)?,
				logo_data: logo_data.try_into().map_err(|_| Error::<T>::LogoTooLarge)?,
				website: website.try_into().map_err(|_| Error::<T>::InvalidWebsite)?,
				x_handle: x_handle.try_into().map_err(|_| Error::<T>::InvalidXHandle)?,
			};
			let deposit = <T as pallet::Config>::MetadataDepositPerByte::get().saturating_mul(logo_size);
			let previous = ProjectMetadataDepositOf::<T>::get(asset_id.clone());
			if deposit > previous {
				<T as pallet_assets::Config>::Currency::reserve(&who, deposit.saturating_sub(previous))?;
			} else if previous > deposit {
				let _ = <T as pallet_assets::Config>::Currency::unreserve(&who, previous.saturating_sub(deposit));
			}
			ProjectMetadataDepositOf::<T>::set(asset_id.clone(), deposit);
			ProjectMetadataOf::<T>::insert(asset_id.clone(), metadata);
			Self::deposit_event(Event::ProjectMetadataSet { asset_id, who });
			Ok(())
		}

		#[pallet::call_index(1)]
		#[pallet::weight(<T as pallet::Config>::WeightInfo::clear_project_metadata())]
		pub fn clear_project_metadata(origin: OriginFor<T>, asset_id: T::AssetId) -> DispatchResult {
			let who = Self::assert_issuer(origin, asset_id.clone())?;
			let previous = ProjectMetadataDepositOf::<T>::get(asset_id.clone());
			if !previous.is_zero() {
				let _ = <T as pallet_assets::Config>::Currency::unreserve(&who, previous);
			}
			ProjectMetadataDepositOf::<T>::remove(asset_id.clone());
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
