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

use pqc_lab::*;
use serde_json::Value;
use std::time::Instant;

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


// ---------------------------------------------------------------- constant-time test
/// dudect-style fixed-vs-random test of ML-DSA-65 signing *within one rejection-loop attempt*.
/// The loop count legitimately depends on the key, message and rnd (FIPS 204 allows it), so the
/// test first keeps only keys whose signature of the fixed message takes the shortest (one-attempt)
/// time, then compares a fixed key against keys drawn at random from that pool with Welch's t.
/// |t| > 4.5 is dudect's threshold for a leak.
///
/// Two controls run with the same keys and harness:
/// - A/A: the fixed key against itself, which measures the harness and OS noise;
/// - verify: fixed vs random *public* keys. Verification touches no secret, so a large |t| there
///   shows that the key-to-key difference comes from public data (ExpandA rejection sampling on
///   rho, SampleInBall), which a whole-operation black-box test cannot separate from a leak.
fn welch_max(a: &[f64], b: &[f64]) -> f64 {
    // Like dudect, test several upper crops to remove OS noise; report the largest |t|.
    let mut all: Vec<f64> = a.iter().chain(b).copied().collect();
    all.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let mut worst = 0f64;
    for q in [1.0, 0.99, 0.95, 0.9, 0.75, 0.5] {
        let cap = all[((all.len() as f64 * q) as usize).min(all.len() - 1)];
        let fa: Vec<f64> = a.iter().copied().filter(|x| *x <= cap).collect();
        let fb: Vec<f64> = b.iter().copied().filter(|x| *x <= cap).collect();
        let stat = |v: &[f64]| { let n = v.len() as f64; let m = v.iter().sum::<f64>() / n; (m, v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0), n) };
        let ((ma, va, na), (mb, vb, nb)) = (stat(&fa), stat(&fb));
        let t = (ma - mb) / (va / na + vb / nb).sqrt();
        if t.abs() > worst.abs() { worst = t; }
    }
    worst.abs()
}

fn interleave(samples: usize, rng: &mut Rng, pool: usize, mut op: impl FnMut(Option<usize>)) -> f64 {
    let (mut a, mut b) = (Vec::with_capacity(samples), Vec::with_capacity(samples));
    for i in 0..2 * samples {
        let left = i % 2 == 0;
        let pick = if left { None } else { Some(1 + rng.below(pool - 1)) };
        let s = Instant::now();
        op(pick);
        let t = s.elapsed().as_nanos() as f64;
        if left { a.push(t) } else { b.push(t) }
    }
    welch_max(&a, &b)
}

fn ct(samples: usize) {
    let p = Param::P65;
    let msg = [0x42u8; 32];
    let ctx = b"mfcoin";
    let rnd = [0u8; 32];
    let verdict = |t: f64| if t > 4.5 { "|t|>4.5" } else { "ok" };
    for imp in implementations().iter().filter(|i| i.keygen(p, &[0; 32]).is_some()) {
        // Median signing time per candidate key.
        let mut cands = Vec::new();
        for k in 0..400u32 {
            let mut seed = [0u8; 32];
            seed[..4].copy_from_slice(&k.to_le_bytes());
            let (pk, sk) = imp.keygen(p, &seed).unwrap();
            let mut t: Vec<u128> = (0..21).map(|_| { let s = Instant::now(); std::hint::black_box(imp.sign(p, &sk, &msg, ctx, &rnd)); s.elapsed().as_nanos() }).collect();
            t.sort();
            let sig = imp.sign(p, &sk, &msg, ctx, &rnd).unwrap();
            cands.push((t[10], pk, sk, sig));
        }
        let fastest = cands.iter().map(|c| c.0).min().unwrap();
        let pool: Vec<_> = cands.into_iter().filter(|c| (c.0 as f64) < fastest as f64 * 1.25).collect();
        let n = pool.len();
        let mut rng = Rng(0x5eed_c0de);
        let sign = interleave(samples, &mut rng, n, |k| { let c = &pool[k.unwrap_or(0)]; std::hint::black_box(imp.sign(p, &c.2, &msg, ctx, &rnd)); });
        let aa = interleave(samples, &mut rng, n, |_| { std::hint::black_box(imp.sign(p, &pool[0].2, &msg, ctx, &rnd)); });
        let ver = interleave(samples, &mut rng, n, |k| { let c = &pool[k.unwrap_or(0)]; std::hint::black_box(imp.verify(p, &c.1, &msg, ctx, &c.3)); });
        println!("{:38} pool {:3}/400, {samples}/class: sign |t| = {:6.2} {:8} A/A |t| = {:5.2} {:8} verify control |t| = {:6.2} {}",
            imp.name(), n, sign, verdict(sign), aa, verdict(aa), ver, verdict(ver));
    }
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
        Some("ct") => ct(args.get(2).map(|n| n.parse().unwrap()).unwrap_or(50_000)),
        Some("bench") => bench(args.get(2).map(|n| n.parse().unwrap()).unwrap_or(200)),
        _ => eprintln!("usage: pqc-lab kat DIR | diff [N] [SEED] | ct [N] | bench [N]"),
    }
}
