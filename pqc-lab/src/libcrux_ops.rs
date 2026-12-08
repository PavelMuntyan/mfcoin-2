pub fn keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
    let kp = m::generate_key_pair(*seed);
    (kp.verification_key.as_slice().to_vec(), kp.signing_key.as_slice().to_vec())
}
pub fn sign(sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
    let sk = libcrux_ml_dsa::MLDSASigningKey::new(sk.try_into().ok()?);
    m::sign(&sk, msg, ctx, *rnd).ok().map(|s| s.as_slice().to_vec())
}
pub fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    let Ok(pk) = pk.try_into() else { return false };
    let Ok(sig) = sig.try_into() else { return false };
    let pk = libcrux_ml_dsa::MLDSAVerificationKey::new(pk);
    let sig = libcrux_ml_dsa::MLDSASignature::new(sig);
    m::verify(&pk, msg, ctx, &sig).is_ok()
}
