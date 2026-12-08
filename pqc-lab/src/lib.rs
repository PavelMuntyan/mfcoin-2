//! Adapters that give every ML-DSA implementation under test the same interface.


#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Param {
    P44,
    P65,
    P87,
}

impl Param {
    pub fn parse(name: &str) -> Self {
        match name {
            "ML-DSA-44" => Param::P44,
            "ML-DSA-65" => Param::P65,
            "ML-DSA-87" => Param::P87,
            other => panic!("unknown parameter set {other}"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Param::P44 => "ML-DSA-44",
            Param::P65 => "ML-DSA-65",
            Param::P87 => "ML-DSA-87",
        }
    }
}

/// One implementation under test. `None` means the operation is not exposed by that library.
pub trait Impl {
    fn name(&self) -> &'static str;
    fn keygen(&self, p: Param, seed: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)>;
    /// External ML-DSA.Sign with an explicit 32-byte `rnd` (all zero = deterministic variant).
    fn sign(&self, p: Param, sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>>;
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool>;
}

// ---------------------------------------------------------------- RustCrypto ml-dsa
pub struct RustCrypto;

macro_rules! rc {
    ($P:ty, $op:ident, $($args:expr),*) => {{
        use ml_dsa::*;
        rc_ops::<$P>::$op($($args),*)
    }};
}

#[allow(non_camel_case_types)]
struct rc_ops<P>(core::marker::PhantomData<P>);

#[allow(deprecated)]
impl<P: ml_dsa::MlDsaParams> rc_ops<P> {
    fn keygen(seed: &[u8; 32]) -> (Vec<u8>, Vec<u8>) {
        let seed = ml_dsa::B32::from(*seed);
        let sk = ml_dsa::SigningKey::<P>::from_seed(&seed);
        let vk = ml_dsa::signature::Keypair::verifying_key(&sk);
        (vk.encode().to_vec(), sk.expanded_key().to_expanded().to_vec())
    }
    fn sign(sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
        if ctx.len() > 255 {
            return None;
        }
        let enc = ml_dsa::ExpandedSigningKeyBytes::<P>::try_from(sk).ok()?;
        let sk = ml_dsa::ExpandedSigningKey::<P>::from_expanded(&enc);
        let prefix = [0u8, ctx.len() as u8];
        let sig = sk.sign_internal(&[&prefix, ctx, msg], &ml_dsa::B32::from(*rnd));
        Some(sig.encode().to_vec())
    }
    fn verify(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
        let Ok(pk) = ml_dsa::EncodedVerifyingKey::<P>::try_from(pk) else { return false };
        let vk = ml_dsa::VerifyingKey::<P>::decode(&pk);
        let Ok(sig) = ml_dsa::EncodedSignature::<P>::try_from(sig) else { return false };
        let Some(sig) = ml_dsa::Signature::<P>::decode(&sig) else { return false };
        vk.verify_with_context(msg, ctx, &sig)
    }
}

impl Impl for RustCrypto {
    fn name(&self) -> &'static str {
        "RustCrypto ml-dsa 0.1.2"
    }
    fn keygen(&self, p: Param, seed: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)> {
        Some(match p {
            Param::P44 => rc!(MlDsa44, keygen, seed),
            Param::P65 => rc!(MlDsa65, keygen, seed),
            Param::P87 => rc!(MlDsa87, keygen, seed),
        })
    }
    fn sign(&self, p: Param, sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
        match p {
            Param::P44 => rc!(MlDsa44, sign, sk, msg, ctx, rnd),
            Param::P65 => rc!(MlDsa65, sign, sk, msg, ctx, rnd),
            Param::P87 => rc!(MlDsa87, sign, sk, msg, ctx, rnd),
        }
    }
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool> {
        Some(match p {
            Param::P44 => rc!(MlDsa44, verify, pk, msg, ctx, sig),
            Param::P65 => rc!(MlDsa65, verify, pk, msg, ctx, sig),
            Param::P87 => rc!(MlDsa87, verify, pk, msg, ctx, sig),
        })
    }
}

// ---------------------------------------------------------------- fips204 (IntegrityChain)
pub struct Fips204;

mod f204_44 {
    use fips204::ml_dsa_44 as m;
    use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
    include!("fips204_ops.rs");
}
mod f204_65 {
    use fips204::ml_dsa_65 as m;
    use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
    include!("fips204_ops.rs");
}
mod f204_87 {
    use fips204::ml_dsa_87 as m;
    use fips204::traits::{KeyGen, SerDes, Signer, Verifier};
    include!("fips204_ops.rs");
}

impl Impl for Fips204 {
    fn name(&self) -> &'static str {
        "fips204 0.5.0"
    }
    fn keygen(&self, p: Param, seed: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)> {
        Some(match p {
            Param::P44 => f204_44::keygen(seed),
            Param::P65 => f204_65::keygen(seed),
            Param::P87 => f204_87::keygen(seed),
        })
    }
    fn sign(&self, p: Param, sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
        match p {
            Param::P44 => f204_44::sign(sk, msg, ctx, rnd),
            Param::P65 => f204_65::sign(sk, msg, ctx, rnd),
            Param::P87 => f204_87::sign(sk, msg, ctx, rnd),
        }
    }
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool> {
        Some(match p {
            Param::P44 => f204_44::verify(pk, msg, ctx, sig),
            Param::P65 => f204_65::verify(pk, msg, ctx, sig),
            Param::P87 => f204_87::verify(pk, msg, ctx, sig),
        })
    }
}

// ---------------------------------------------------------------- libcrux-ml-dsa (Cryspen)
pub struct Libcrux;

mod lc_44 {
    use libcrux_ml_dsa::ml_dsa_44 as m;
    include!("libcrux_ops.rs");
}
mod lc_65 {
    use libcrux_ml_dsa::ml_dsa_65 as m;
    include!("libcrux_ops.rs");
}
mod lc_87 {
    use libcrux_ml_dsa::ml_dsa_87 as m;
    include!("libcrux_ops.rs");
}

impl Impl for Libcrux {
    fn name(&self) -> &'static str {
        "libcrux-ml-dsa 0.0.12"
    }
    fn keygen(&self, p: Param, seed: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)> {
        Some(match p {
            Param::P44 => lc_44::keygen(seed),
            Param::P65 => lc_65::keygen(seed),
            Param::P87 => lc_87::keygen(seed),
        })
    }
    fn sign(&self, p: Param, sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>> {
        match p {
            Param::P44 => lc_44::sign(sk, msg, ctx, rnd),
            Param::P65 => lc_65::sign(sk, msg, ctx, rnd),
            Param::P87 => lc_87::sign(sk, msg, ctx, rnd),
        }
    }
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool> {
        Some(match p {
            Param::P44 => lc_44::verify(pk, msg, ctx, sig),
            Param::P65 => lc_65::verify(pk, msg, ctx, sig),
            Param::P87 => lc_87::verify(pk, msg, ctx, sig),
        })
    }
}

// ---------------------------------------------------------------- PQClean via pqcrypto-mldsa
// Reference C implementation: signing randomness is internal and keys come from the OS RNG, so
// only verification is checked against the vectors.
#[cfg(feature = "c-reference")]
pub struct PqClean;

#[cfg(feature = "c-reference")]
mod pq_44 {
    use pqcrypto_mldsa::mldsa44 as m;
    include!("pqclean_ops.rs");
}
#[cfg(feature = "c-reference")]
mod pq_65 {
    use pqcrypto_mldsa::mldsa65 as m;
    include!("pqclean_ops.rs");
}
#[cfg(feature = "c-reference")]
mod pq_87 {
    use pqcrypto_mldsa::mldsa87 as m;
    include!("pqclean_ops.rs");
}

#[cfg(feature = "c-reference")]
impl Impl for PqClean {
    fn name(&self) -> &'static str {
        "PQClean (pqcrypto-mldsa 0.1.2, C)"
    }
    fn keygen(&self, _: Param, _: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)> {
        None
    }
    fn sign(&self, _: Param, _: &[u8], _: &[u8], _: &[u8], _: &[u8; 32]) -> Option<Vec<u8>> {
        None
    }
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool> {
        Some(match p {
            Param::P44 => pq_44::verify(pk, msg, ctx, sig),
            Param::P65 => pq_65::verify(pk, msg, ctx, sig),
            Param::P87 => pq_87::verify(pk, msg, ctx, sig),
        })
    }
}

pub fn implementations() -> Vec<Box<dyn Impl>> {
    #[allow(unused_mut)]
    let mut v: Vec<Box<dyn Impl>> = vec![Box::new(RustCrypto), Box::new(Fips204), Box::new(Libcrux)];
    #[cfg(feature = "c-reference")]
    v.push(Box::new(PqClean));
    v
}

