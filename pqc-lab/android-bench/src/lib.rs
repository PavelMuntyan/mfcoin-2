//! Native ML-DSA-65 benchmark for Android, roadmap stage 11.4: the same fips204 0.5.0 and the same
//! 11.4 derivation (HKDF-SHA-256 inside keygen) as the wallet's Wasm module, compiled for arm64.
//! `NativeBench.run(iterations)` returns a JSON string with per-operation timings in milliseconds.
//! Benchmark only: inputs are fixed test values, nothing secret is handled.
use fips204::{
    ml_dsa_65::{self, PublicKey},
    traits::{KeyGen, SerDes, Signer, Verifier},
};
use hkdf::Hkdf;
use jni::{objects::JClass, sys::{jint, jstring}, JNIEnv};
use sha2::{Digest, Sha256};
use std::time::Instant;

const CTX: &[u8] = b"mfcoin/tx/v1";
// 11.4 test vector: E = 00 x 32, i = 0 -> SHA-256(pk) below.
const VECTOR_PK_SHA256: &str = "a6a4b6806cb31295305334b56297e436144dd11c649d0a2707f1e73291bcdfc3";

fn xi(entropy: &[u8; 32], index: u32) -> [u8; 32] {
    let mut info = [0u8; 13];
    info[..9].copy_from_slice(b"ML-DSA-65");
    info[9..].copy_from_slice(&index.to_le_bytes());
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(b"mfcoin/pqc-keygen/v1"), entropy).expand(&info, &mut out).expect("32 bytes");
    out
}

fn stats(mut v: Vec<f64>) -> String {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    let median = at(0.5);
    format!(
        "{{\"median\":{:.3},\"p90\":{:.3},\"min\":{:.3},\"perSecond\":{}}}",
        median, at(0.9), v[0], if median > 0.0 { (1000.0 / median).round() as u64 } else { 0 }
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn run(iterations: usize) -> String {
    let (pk0, _) = ml_dsa_65::KG::keygen_from_seed(&xi(&[0u8; 32], 0));
    let self_check = hex(&Sha256::digest(pk0.into_bytes())) == VECTOR_PK_SHA256;

    let entropy = [7u8; 32];
    let msg = [42u8; 32];
    let rnd = [9u8; 32];
    let (mut keygen, mut sign, mut verify) = (Vec::new(), Vec::new(), Vec::new());
    let mut ok = self_check;
    for i in 0..iterations {
        let t = Instant::now();
        let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&xi(&entropy, i as u32));
        keygen.push(t.elapsed().as_secs_f64() * 1000.0);

        let t = Instant::now();
        let sig = sk.try_sign_with_seed(&rnd, &msg, CTX).expect("sign");
        sign.push(t.elapsed().as_secs_f64() * 1000.0);

        let pk = PublicKey::try_from_bytes(pk.into_bytes()).expect("pk");
        let t = Instant::now();
        ok &= pk.verify(&msg, &sig, CTX);
        verify.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    format!(
        "{{\"library\":\"fips204 0.5.0 (native arm64, 11.4 derivation in keygen)\",\"selfCheck\":\"{}\",\"iterations\":{},\"ms\":{{\"keygen\":{},\"sign\":{},\"verify\":{}}}}}",
        if ok { "pass" } else { "fail" }, iterations, stats(keygen), stats(sign), stats(verify)
    )
}

#[no_mangle]
pub extern "system" fn Java_life_mf_pqcbench_NativeBench_run<'a>(env: JNIEnv<'a>, _class: JClass<'a>, iterations: jint) -> jstring {
    let json = run(iterations.clamp(1, 1000) as usize);
    env.new_string(json).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    #[test]
    fn vector_and_json() {
        let out = super::run(3);
        assert!(out.contains("\"selfCheck\":\"pass\""), "{out}");
    }
}
