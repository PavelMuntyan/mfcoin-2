//! Stage 11.2 laboratory: run NIST ACVP ML-DSA vectors through several implementations and
//! benchmark them.
//!
//!   pqc-lab kat DIR      DIR holds keyGen.json, sigGen.json, sigVer.json (ACVP-Server
//!                        gen-val/json-files/ML-DSA-*-FIPS204/internalProjection.json)
//!   pqc-lab bench [N]    keygen / sign / verify timings, N iterations (default 200)
//!
//! Only the "external / pure" interface with a context string is exercised for signing and
//! verification: that is the interface an on-chain key binding would use. Key generation uses the
//! 32-byte seed (ML-DSA.KeyGen_internal).

use serde_json::Value;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Param {
    P44,
    P65,
    P87,
}

impl Param {
    fn parse(name: &str) -> Self {
        match name {
            "ML-DSA-44" => Param::P44,
            "ML-DSA-65" => Param::P65,
            "ML-DSA-87" => Param::P87,
            other => panic!("unknown parameter set {other}"),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Param::P44 => "ML-DSA-44",
            Param::P65 => "ML-DSA-65",
            Param::P87 => "ML-DSA-87",
        }
    }
}

/// One implementation under test. `None` means the operation is not exposed by that library.
trait Impl {
    fn name(&self) -> &'static str;
    fn keygen(&self, p: Param, seed: &[u8; 32]) -> Option<(Vec<u8>, Vec<u8>)>;
    /// External ML-DSA.Sign with an explicit 32-byte `rnd` (all zero = deterministic variant).
    fn sign(&self, p: Param, sk: &[u8], msg: &[u8], ctx: &[u8], rnd: &[u8; 32]) -> Option<Vec<u8>>;
    fn verify(&self, p: Param, pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> Option<bool>;
}

// ---------------------------------------------------------------- RustCrypto ml-dsa
struct RustCrypto;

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
struct Fips204;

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
struct Libcrux;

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
struct PqClean;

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

fn implementations() -> Vec<Box<dyn Impl>> {
    #[allow(unused_mut)]
    let mut v: Vec<Box<dyn Impl>> = vec![Box::new(RustCrypto), Box::new(Fips204), Box::new(Libcrux)];
    #[cfg(feature = "c-reference")]
    v.push(Box::new(PqClean));
    v
}

// ---------------------------------------------------------------- ACVP runner
fn hexv(v: &Value) -> Vec<u8> {
    hex::decode(v.as_str().unwrap_or("")).expect("hex")
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    skipped: usize,
    failures: Vec<String>,
}

impl Tally {
    fn record(&mut self, ok: Option<bool>, what: String) {
        match ok {
            Some(true) => self.pass += 1,
            Some(false) => {
                self.fail += 1;
                if self.failures.len() < 5 {
                    self.failures.push(what)
                }
            }
            None => self.skipped += 1,
        }
    }
}

fn kat(dir: &str) {
    let load = |name: &str| -> Value {
        serde_json::from_slice(&std::fs::read(format!("{dir}/{name}.json")).expect(name)).expect(name)
    };
    let (keygen, siggen, sigver) = (load("keyGen"), load("sigGen"), load("sigVer"));
    let impls = implementations();
    let mut all_ok = true;
    for imp in &impls {
        let (mut kg, mut sg, mut sv) = (Tally::default(), Tally::default(), Tally::default());
        for group in keygen["testGroups"].as_array().unwrap() {
            let p = Param::parse(group["parameterSet"].as_str().unwrap());
            for t in group["tests"].as_array().unwrap() {
                let seed: [u8; 32] = hexv(&t["seed"]).try_into().unwrap();
                let ok = imp.keygen(p, &seed).map(|(pk, sk)| pk == hexv(&t["pk"]) && sk == hexv(&t["sk"]));
                kg.record(ok, format!("{} keyGen tc {}", p.name(), t["tcId"]));
            }
        }
        for group in siggen["testGroups"].as_array().unwrap() {
            if group["signatureInterface"] != "external" || group["preHash"] != "pure" {
                continue;
            }
            let p = Param::parse(group["parameterSet"].as_str().unwrap());
            for t in group["tests"].as_array().unwrap() {
                let rnd: [u8; 32] = if group["deterministic"] == true { [0; 32] } else { hexv(&t["rnd"]).try_into().unwrap() };
                let ok = imp
                    .sign(p, &hexv(&t["sk"]), &hexv(&t["message"]), &hexv(&t["context"]), &rnd)
                    .map(|sig| sig == hexv(&t["signature"]));
                sg.record(ok, format!("{} sigGen tg {} tc {}", p.name(), group["tgId"], t["tcId"]));
            }
        }
        for group in sigver["testGroups"].as_array().unwrap() {
            if group["signatureInterface"] != "external" || group["preHash"] != "pure" {
                continue;
            }
            let p = Param::parse(group["parameterSet"].as_str().unwrap());
            for t in group["tests"].as_array().unwrap() {
                let expected = t["testPassed"].as_bool().unwrap();
                let ok = imp
                    .verify(p, &hexv(&t["pk"]), &hexv(&t["message"]), &hexv(&t["context"]), &hexv(&t["signature"]))
                    .map(|valid| valid == expected);
                sv.record(ok, format!("{} sigVer tc {} expected {expected} ({})", p.name(), t["tcId"], t["reason"]));
            }
        }
        println!("{}", imp.name());
        for (label, t) in [("keyGen", &kg), ("sigGen", &sg), ("sigVer", &sv)] {
            println!("  {label:7} pass {:3}  fail {:3}  not exposed {:3}", t.pass, t.fail, t.skipped);
            for f in &t.failures {
                println!("    FAIL {f}");
            }
            all_ok &= t.fail == 0;
        }
    }
    if !all_ok {
        std::process::exit(1);
    }
}


// ---------------------------------------------------------------- differential fuzzing
/// xorshift64*: deterministic, so a reported divergence can be replayed from its iteration.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Mutates valid (pk, msg, ctx, sig) tuples and requires every implementation to return the same
/// verdict without panicking. Mutations: bit flips, byte overwrites with boundary values,
/// truncation/extension, all-0x00/0xff blocks in the hint and z regions, context length edges.
fn diff(n: usize, seed: u64) {
    let impls = implementations();
    let mut rng = Rng(seed | 1);
    let mut divergences = 0usize;
    let mut accepted = 0usize;
    let mut unchanged = 0usize;
    let mut panics = vec![0usize; impls.len()];
    for p in [Param::P44, Param::P65, Param::P87] {
        let mut base = Vec::new();
        for k in 0..8u8 {
            let (pk, sk) = RustCrypto.keygen(p, &[k; 32]).unwrap();
            let msg: Vec<u8> = (0..(k as usize * 37)).map(|i| i as u8).collect();
            let ctx: Vec<u8> = vec![k; k as usize * 31];
            let sig = RustCrypto.sign(p, &sk, &msg, &ctx, &[k; 32]).unwrap();
            base.push((pk, msg, ctx, sig));
        }
        for i in 0..n {
            let original = base[i % base.len()].clone();
            let (mut pk, mut msg, mut ctx, mut sig) = original.clone();
            let edits = 1 + rng.below(3);
            for _ in 0..edits {
                match rng.below(10) {
                    0..=3 => { let j = rng.below(sig.len()); sig[j] ^= 1 << rng.below(8); }
                    4 => { let j = rng.below(sig.len()); sig[j] = [0x00, 0x01, 0x7f, 0x80, 0xff][rng.below(5)]; }
                    5 => { // block of 0x00/0xff in the tail (hint) or the middle (z)
                        let len = sig.len();
                        let start = if rng.below(2) == 0 { len - 1 - rng.below(90) } else { 32 + rng.below(len - 200) };
                        let fill = if rng.below(2) == 0 { 0x00 } else { 0xff };
                        for b in sig[start..(start + 1 + rng.below(64)).min(len)].iter_mut() { *b = fill; }
                    }
                    6 => { let j = rng.below(pk.len()); pk[j] ^= 1 << rng.below(8); }
                    7 => { if !msg.is_empty() { let j = rng.below(msg.len()); msg[j] ^= 1; } else { msg.push(0); } }
                    8 => { ctx = vec![0x41; [0, 1, 254, 255, 256][rng.below(5)]]; }
                    _ => { if rng.below(2) == 0 { sig.pop(); } else { sig.push(0); } }
                }
            }
            let mut verdicts = Vec::new();
            for (k, imp) in impls.iter().enumerate() {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| imp.verify(p, &pk, &msg, &ctx, &sig)));
                match r {
                    Ok(v) => verdicts.push(v),
                    Err(_) => { panics[k] += 1; verdicts.push(None); }
                }
            }
            let first = verdicts[0];
            if verdicts.iter().any(|v| *v != first) {
                divergences += 1;
                if divergences <= 10 {
                    println!("DIVERGENCE {} iter {i}: {:?}", p.name(), impls.iter().zip(&verdicts).map(|(m, v)| (m.name(), *v)).collect::<Vec<_>>());
                }
            }
            let changed = (&pk, &msg, &ctx, &sig) != (&original.0, &original.1, &original.2, &original.3);
            if first == Some(true) {
                if changed {
                    accepted += 1;
                    println!("ACCEPTED CHANGED INPUT {} iter {i}", p.name());
                } else {
                    unchanged += 1;
                }
            }
        }
    }
    println!("differential: {} cases x {} implementations, seed {seed}", 3 * n, impls.len());
    println!("  divergences {divergences}, changed inputs accepted {accepted}, mutations that were no-ops {unchanged}");
    for (imp, c) in impls.iter().zip(&panics) { println!("  panics {:38} {c}", imp.name()); }
    if divergences > 0 || accepted > 0 || panics.iter().any(|&c| c > 0) { std::process::exit(1); }
}

// ---------------------------------------------------------------- benchmarks
fn bench(n: usize) {
    let impls = implementations();
    let msg = [0x5au8; 64];
    let ctx = b"mfcoin";
    println!("{:38} {:9} {:>10} {:>10} {:>10}   (median µs, {n} runs)", "implementation", "param", "keygen", "sign", "verify");
    for p in [Param::P44, Param::P65, Param::P87] {
        // One reference key pair and signature so every implementation verifies the same bytes.
        let (pk, sk) = RustCrypto.keygen(p, &[7; 32]).unwrap();
        let sig = RustCrypto.sign(p, &sk, &msg, ctx, &[9; 32]).unwrap();
        for imp in &impls {
            let median = |f: &mut dyn FnMut(usize) -> bool| -> Option<f64> {
                let mut times = Vec::with_capacity(n);
                for i in 0..n {
                    let start = Instant::now();
                    if !f(i) {
                        return None;
                    }
                    times.push(start.elapsed().as_secs_f64() * 1e6);
                }
                times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                Some(times[n / 2])
            };
            let kg = median(&mut |i| imp.keygen(p, &[i as u8; 32]).is_some());
            let sg = median(&mut |i| imp.sign(p, &sk, &msg, ctx, &[i as u8; 32]).is_some());
            let vf = median(&mut |_| imp.verify(p, &pk, &msg, ctx, &sig) == Some(true));
            let show = |v: Option<f64>| v.map(|v| format!("{v:10.1}")).unwrap_or_else(|| format!("{:>10}", "—"));
            println!("{:38} {:9} {} {} {}", imp.name(), p.name(), show(kg), show(sg), show(vf));
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("kat") => kat(args.get(2).expect("vector directory")),
        Some("diff") => diff(
            args.get(2).map(|n| n.parse().unwrap()).unwrap_or(100_000),
            args.get(3).map(|s| s.parse().unwrap()).unwrap_or(0x6d66_6331),
        ),
        Some("bench") => bench(args.get(2).map(|n| n.parse().unwrap()).unwrap_or(200)),
        _ => eprintln!("usage: pqc-lab kat DIR | diff [N] [SEED] | bench [N]"),
    }
}
