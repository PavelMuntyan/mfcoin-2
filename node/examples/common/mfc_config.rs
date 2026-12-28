//! Chain configuration shared by the operator examples: Polkadot's, plus the stage 11.3
//! `CheckPqcSignature` extension. Without it, subxt refuses to build any transaction for a runtime
//! that has the extension (`UnknownTransactionExtension`). On a runtime without the extension it is
//! not used. Included with `#[path = "common/mfc_config.rs"] mod mfc_config;`.
#![allow(dead_code)]

use subxt::{
    client::ClientState,
    config::{
        polkadot::MultiAddress,
        transaction_extensions::{self, AnyOf},
        Config, ExtrinsicParams, ExtrinsicParamsEncoder, ExtrinsicParamsError, PolkadotConfig,
        TransactionExtension,
    },
    ext::{codec::Encode, scale_value},
};

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
pub enum MfcConfig {}

impl Config for MfcConfig {
    type AccountId = <PolkadotConfig as Config>::AccountId;
    type Signature = <PolkadotConfig as Config>::Signature;
    type Hasher = <PolkadotConfig as Config>::Hasher;
    type Header = <PolkadotConfig as Config>::Header;
    type AssetId = <PolkadotConfig as Config>::AssetId;
    type Address = MultiAddress<Self::AccountId, ()>;
    type ExtrinsicParams = AnyOf<
        Self,
        (
            transaction_extensions::VerifySignature<Self>,
            transaction_extensions::CheckSpecVersion,
            transaction_extensions::CheckTxVersion,
            transaction_extensions::CheckNonce,
            transaction_extensions::CheckGenesis<Self>,
            transaction_extensions::CheckMortality<Self>,
            transaction_extensions::ChargeAssetTxPayment<Self>,
            transaction_extensions::ChargeTransactionPayment,
            transaction_extensions::CheckMetadataHash,
            CheckPqcSignature,
        ),
    >;
}

/// The relayer's account is legacy (Sr25519 only), so it always sends `None`: one 0x00 byte
/// and no implicit data.
pub struct CheckPqcSignature;

impl<T: Config> ExtrinsicParams<T> for CheckPqcSignature {
    type Params = ();
    fn new(_client: &ClientState<T>, _params: ()) -> Result<Self, ExtrinsicParamsError> {
        Ok(CheckPqcSignature)
    }
}

impl ExtrinsicParamsEncoder for CheckPqcSignature {
    fn encode_value_to(&self, v: &mut Vec<u8>) {
        None::<()>.encode_to(v);
    }
}

impl<T: Config> TransactionExtension<T> for CheckPqcSignature {
    type Decoded = scale_value::Value;
    fn matches(identifier: &str, _type_id: u32, _types: &scale_info::PortableRegistry) -> bool {
        identifier == "CheckPqcSignature"
    }
}

/// Default parameters with an explicit nonce.
pub fn params(
    nonce: u64,
) -> <<MfcConfig as Config>::ExtrinsicParams as ExtrinsicParams<MfcConfig>>::Params {
    let (a, b, c, d, e, f, g, h, i) =
        subxt::config::DefaultExtrinsicParamsBuilder::<MfcConfig>::default().nonce(nonce).build();
    (a, b, c, d, e, f, g, h, i, ())
}

/// Like [`params`], but the transaction does not expire. The default lifetime is 32 blocks counted
/// from the newest finalized block, so while finality stands still for longer than that every
/// default transaction is already expired when it is signed (`Invalid Transaction (1010)`). Only
/// for calls that cannot do harm later: the nonce still allows one inclusion.
pub fn immortal_params(
    nonce: u64,
) -> <<MfcConfig as Config>::ExtrinsicParams as ExtrinsicParams<MfcConfig>>::Params {
    let (a, b, c, d, e, f, g, h, i) =
        subxt::config::DefaultExtrinsicParamsBuilder::<MfcConfig>::default()
            .nonce(nonce)
            .immortal()
            .build();
    (a, b, c, d, e, f, g, h, i, ())
}
