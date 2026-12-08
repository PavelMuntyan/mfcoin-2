//! Exposes `verify(pk, pk_len, msg, msg_len, ctx, ctx_len, sig, sig_len) -> i32` for ML-DSA-65.
#![no_std]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

unsafe fn slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    core::slice::from_raw_parts(ptr, len)
}

#[cfg(feature = "rustcrypto")]
fn verify_impl(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    use ml_dsa::{EncodedSignature, EncodedVerifyingKey, MlDsa65, Signature, VerifyingKey};
    let Ok(pk) = EncodedVerifyingKey::<MlDsa65>::try_from(pk) else { return false };
    let Ok(sig) = EncodedSignature::<MlDsa65>::try_from(sig) else { return false };
    let Some(sig) = Signature::<MlDsa65>::decode(&sig) else { return false };
    VerifyingKey::<MlDsa65>::decode(&pk).verify_with_context(msg, ctx, &sig)
}

#[cfg(feature = "fips204")]
fn verify_impl(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    use fips204::ml_dsa_65::PublicKey;
    use fips204::traits::{SerDes, Verifier};
    let Ok(pk) = pk.try_into() else { return false };
    let Ok(pk) = PublicKey::try_from_bytes(pk) else { return false };
    let Ok(sig) = sig.try_into() else { return false };
    pk.verify(msg, &sig, ctx)
}

#[cfg(feature = "libcrux")]
fn verify_impl(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    use libcrux_ml_dsa::{ml_dsa_65, MLDSASignature, MLDSAVerificationKey};
    let Ok(pk) = pk.try_into() else { return false };
    let Ok(sig) = sig.try_into() else { return false };
    ml_dsa_65::verify(&MLDSAVerificationKey::new(pk), msg, ctx, &MLDSASignature::new(sig)).is_ok()
}

#[no_mangle]
pub unsafe extern "C" fn verify(pk: *const u8, pk_len: usize, msg: *const u8, msg_len: usize, ctx: *const u8, ctx_len: usize, sig: *const u8, sig_len: usize) -> i32 {
    verify_impl(slice(pk, pk_len), slice(msg, msg_len), slice(ctx, ctx_len), slice(sig, sig_len)) as i32
}
