pub fn keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let (pk, sk) = m::KG::keygen_from_seed(seed);
    (pk.into_bytes().to_vec(), sk.into_bytes().to_vec())
}
pub fn sign(sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
    let sk = m::PrivateKey::try_from_bytes(sk.try_into().ok()?).ok()?;
    sk.try_sign_with_seed(rnd, msg, ctx).ok().map(|s| s.to_vec())
}
pub fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    let Ok(pk) = pk.try_into() else { return false };
    let Ok(pk) = m::PublicKey::try_from_bytes(pk) else { return false };
    let Ok(sig) = sig.try_into() else { return false };
    pk.verify(msg, &sig, ctx)
}
