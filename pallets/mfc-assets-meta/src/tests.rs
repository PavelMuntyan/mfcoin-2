use crate as pallet_mfc_assets_meta;
use frame_support::{assert_noop, assert_ok};
use crate::mock::*;
use pallet_mfc_assets_meta::{Error, ProjectMetadataOf};

fn create_asset() {
	assert_ok!(pallet_assets::Pallet::<Test>::create(RuntimeOrigin::signed(1), 1, 1, 1));
}

#[test]
fn stores_project_metadata_for_the_issuer() {
	new_test_ext().execute_with(|| {
		create_asset();
		assert_ok!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/png".to_vec(), vec![1, 2, 3], b"https://example.org".to_vec(), b"@example".to_vec()));
		let metadata = ProjectMetadataOf::<Test>::get(1).unwrap();
		assert_eq!(metadata.logo_mime.as_slice(), b"image/png");
		assert_eq!(metadata.logo_data.as_slice(), &[1, 2, 3]);
		assert_eq!(metadata.website.as_slice(), b"https://example.org");
		assert_eq!(metadata.x_handle.as_slice(), b"@example");
	});
}

#[test]
fn rejects_other_accounts_and_invalid_fields() {
	new_test_ext().execute_with(|| {
		create_asset();
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(2), 1, b"image/png".to_vec(), vec![1], vec![], vec![]), Error::<Test>::NotIssuer);
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"text/plain".to_vec(), vec![1], vec![], vec![]), Error::<Test>::InvalidMime);
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/png".to_vec(), vec![], vec![], vec![]), Error::<Test>::EmptyLogo);
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/png".to_vec(), vec![1], b"http://example.org".to_vec(), vec![]), Error::<Test>::InvalidWebsite);
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/png".to_vec(), vec![1], vec![], b"example".to_vec()), Error::<Test>::InvalidXHandle);
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/png".to_vec(), vec![1], vec![], b"@".to_vec()), Error::<Test>::InvalidXHandle);
	});
}

#[test]
fn enforces_logo_size_and_clears_metadata() {
	new_test_ext().execute_with(|| {
		create_asset();
		assert_noop!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/jpeg".to_vec(), vec![0; 65_537], vec![], vec![]), Error::<Test>::LogoTooLarge);
		assert_ok!(MfcAssetsMeta::set_project_metadata(RuntimeOrigin::signed(1), 1, b"image/jpeg".to_vec(), vec![7; 65_536], vec![], vec![]));
		assert_ok!(MfcAssetsMeta::clear_project_metadata(RuntimeOrigin::signed(1), 1));
		assert!(ProjectMetadataOf::<Test>::get(1).is_none());
	});
}

use frame_support::traits::fungibles::Inspect;

#[test]
fn burns_only_the_signers_balance_and_reduces_supply() {
	new_test_ext().execute_with(|| {
		create_asset();
		assert_ok!(pallet_assets::Pallet::<Test>::mint(RuntimeOrigin::signed(1), 1, 2, 100));
		assert_ok!(pallet_assets::Pallet::<Test>::mint(RuntimeOrigin::signed(1), 1, 1, 50));
		assert_ok!(MfcAssetsMeta::burn_owned(RuntimeOrigin::signed(2), 1, 40));
		assert_eq!(pallet_assets::Pallet::<Test>::balance(1, 2), 60);
		assert_eq!(pallet_assets::Pallet::<Test>::balance(1, 1), 50);
		assert_eq!(pallet_assets::Pallet::<Test>::total_issuance(1), 110);
	});
}

#[test]
fn rejects_zero_excess_and_unowned_burns() {
	new_test_ext().execute_with(|| {
		create_asset();
		assert_ok!(pallet_assets::Pallet::<Test>::mint(RuntimeOrigin::signed(1), 1, 2, 100));
		assert_noop!(MfcAssetsMeta::burn_owned(RuntimeOrigin::signed(2), 1, 0), Error::<Test>::ZeroAmount);
		assert_noop!(MfcAssetsMeta::burn_owned(RuntimeOrigin::signed(2), 1, 101), sp_runtime::TokenError::FundsUnavailable);
		assert_noop!(MfcAssetsMeta::burn_owned(RuntimeOrigin::signed(3), 1, 1), sp_runtime::TokenError::FundsUnavailable);
		assert_eq!(pallet_assets::Pallet::<Test>::balance(1, 2), 100);
		assert_eq!(pallet_assets::Pallet::<Test>::total_issuance(1), 100);
	});
}
