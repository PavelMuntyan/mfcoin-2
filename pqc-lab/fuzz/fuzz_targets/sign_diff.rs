//! Seed, message, context and signing randomness from the fuzzer: the three Rust implementations
//! must derive the same key pair, produce byte-identical signatures, and all four must accept them.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pqc_lab::{implementations, Fips204, Impl, Libcrux, Param, RustCrypto};

fuzz_target!(|data: &[u8]| {
    if data.len() < 66 {
        return;
    }
    let p = [Param::P44, Param::P65, Param::P87][data[0] as usize % 3];
    let seed: [u8; 32] = data[1..33].try_into().unwrap();
    let rnd: [u8; 32] = data[33..65].try_into().unwrap();
    let ctx_len = (data[65] as usize).min(data.len() - 66);
    let (ctx, msg) = data[66..].split_at(ctx_len);
    let signers: [&dyn Impl; 3] = [&RustCrypto, &Fips204, &Libcrux];
    let keys: Vec<_> = signers.iter().map(|i| i.keygen(p, &seed).unwrap()).collect();
    assert!(keys.windows(2).all(|w| w[0] == w[1]), "key pairs differ");
    let (pk, sk) = &keys[0];
    let sigs: Vec<_> = signers.iter().map(|i| i.sign(p, sk, msg, ctx, &rnd).unwrap()).collect();
    assert!(sigs.windows(2).all(|w| w[0] == w[1]), "signatures differ");
    for v in implementations() {
        assert_eq!(v.verify(p, pk, msg, ctx, &sigs[0]), Some(true), "{} rejects a valid signature", v.name());
    }
});
