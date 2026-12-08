use pqcrypto_traits::sign::{DetachedSignature as _, PublicKey as _};
pub fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    let Ok(pk) = m::PublicKey::from_bytes(pk) else { return false };
    let Ok(sig) = m::DetachedSignature::from_bytes(sig) else { return false };
    m::verify_detached_signature_ctx(&sig, msg, ctx, &pk).is_ok()
}
