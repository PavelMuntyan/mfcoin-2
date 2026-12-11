//! MFCoin PoW miner for Apple Silicon: the GPU through Metal and the CPU through the ARMv8
//! SHA-256 instructions, both at once.
//!
//! The node runs with `--pow-mining-threads 0` (and `--enable-pow-rpc` where the build requires it)
//! and does no hashing itself. The miner:
//! * waits until the node is synced and has peers;
//! * fetches work with `mfc_powWork` (bestHash, preHash, target);
//! * searches for an 8-byte nonce with `sha256(preHash || nonce_le) <= target`, as
//!   `find_seal_with_stride` in `node/src/pow.rs` does; `cpu.rs` hashes on the CPU and the
//!   generated `sha256.metal` kernel on the GPU, over disjoint nonce ranges;
//! * re-checks every seal with the `sha2` crate and submits it with `mfc_submitPowSeal`.
//!
//! The payout account is chosen on the node. `--payout` is optional and only lets the miner
//! recognise its own blocks:
//! 1. It never builds on its own block. A long run of blocks from one node makes peers request
//!    the same blocks repeatedly, and the node may then ban them ("Same block request multiple
//!    times") and end up isolated.
//! 2. It reports its own blocks once they are finalized.
//!
//! Independently of `--payout`, the miner does not run ahead of the clock: the new block's
//! timestamp (parent + MinimumPeriod) must not lead local time by more than `--max-lead` seconds.

mod cpu;
mod gpu;

use serde_json::{json, Value};
#[cfg(test)]
use sha2::{Digest, Sha256};
use sha2::digest::generic_array::GenericArray;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MINIMUM_PERIOD_MS: i64 = 3000; // runtime: MinimumPeriod = SLOT_DURATION / 2
const BLOCK_TIME_MS: i64 = 6000; // runtime: MILLI_SECS_PER_BLOCK, notBefore = parent + 6 s

struct Options {
    rpc: String,
    payout: Option<String>,
    threads: usize,
    max_lead_ms: i64,
    poll: Duration,
    seconds: Option<f64>,
    nonce_offset: Option<u64>,
    pre_hash: Option<[u8; 32]>,
    target: Option<[u8; 32]>,
    bench: bool,
    validate_only: bool,
    gpu: bool,
}

fn usage() -> ! {
    eprintln!(
        "usage: mfcoin-metal-miner [--rpc URL] [--payout SS58|0xACCOUNT_ID] [--threads N] [--no-gpu]
                          [--max-lead SECONDS] [--poll-ms MS] [--nonce-offset N] [--seconds N]
       mfcoin-metal-miner --bench [--seconds N] [--threads N] [--no-gpu]
       mfcoin-metal-miner --pre-hash HEX32 --target HEX32 [--seconds N] [--threads N] [--no-gpu]
       mfcoin-metal-miner --validate-only

  --rpc URL          node JSON-RPC endpoint (default http://127.0.0.1:9944)
  --payout ADDRESS   the node's payout account; optional, used to skip building on our own
                     blocks and to report them when finalized
  --threads N        CPU hashing threads (default: all cores; 0 = GPU only)
  --no-gpu           CPU only
  --max-lead SECONDS how far a new block's timestamp may lead the clock (default 10)
  --poll-ms MS       how often to check for a new best block while hashing (default 25)
  --nonce-offset N   first nonce to scan, decimal or 0x hex (default: random 64-bit value)
  --seconds N        stop after N seconds (online and seal search); bench: seconds per phase (default 5)
  --bench            measure CPU, GPU and combined hash rate against an unreachable target
  --pre-hash, --target  search one seal offline for a 32-byte pre-hash and big-endian target
  --validate-only    check the CPU and GPU kernels against the sha2 crate and exit"
    );
    std::process::exit(2);
}

fn parse_u64(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn parse_options() -> Options {
    let mut options = Options {
        rpc: "http://127.0.0.1:9944".into(),
        payout: None,
        threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
        max_lead_ms: 10_000,
        poll: Duration::from_millis(25),
        seconds: None,
        nonce_offset: None,
        pre_hash: None,
        target: None,
        bench: false,
        validate_only: false,
        gpu: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--rpc" => options.rpc = value(),
            "--payout" => options.payout = Some(value()),
            "--threads" => options.threads = value().parse().unwrap_or_else(|_| usage()),
            "--max-lead" => {
                options.max_lead_ms = (value().parse::<f64>().unwrap_or_else(|_| usage()) * 1000.0) as i64
            }
            "--poll-ms" => options.poll = Duration::from_millis(value().parse().unwrap_or_else(|_| usage())),
            "--seconds" => options.seconds = Some(value().parse().ok().filter(|s: &f64| *s > 0.0).unwrap_or_else(|| usage())),
            "--nonce-offset" => options.nonce_offset = Some(parse_u64(&value()).unwrap_or_else(|| usage())),
            "--pre-hash" => options.pre_hash = Some(parse_hash_str(&value()).unwrap_or_else(|| usage())),
            "--target" => options.target = Some(parse_hash_str(&value()).unwrap_or_else(|| usage())),
            "--bench" => options.bench = true,
            "--validate-only" => options.validate_only = true,
            "--no-gpu" => options.gpu = false,
            "-h" | "--help" => usage(),
            _ => usage(),
        }
    }
    if (options.threads == 0 && !options.gpu) || options.pre_hash.is_some() != options.target.is_some() {
        usage();
    }
    options
}

fn log(message: impl AsRef<str>) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
    // Local time without extra dependencies: take the UTC offset from `date`, fall back to UTC.
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let offset = *OFFSET.get_or_init(|| {
        std::process::Command::new("date")
            .arg("+%z")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|z| {
                let z = z.trim();
                let sign = if z.starts_with('-') { -1 } else { 1 };
                let digits = z.trim_start_matches(['+', '-']);
                let hours: i64 = digits.get(0..2)?.parse().ok()?;
                let minutes: i64 = digits.get(2..4)?.parse().ok()?;
                Some(sign * (hours * 3600 + minutes * 60))
            })
            .unwrap_or(0)
    });
    let t = (secs + offset).rem_euclid(86_400);
    println!("{:02}:{:02}:{:02} {}", t / 3600, t / 60 % 60, t % 60, message.as_ref());
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

/// Random 64-bit value from the system entropy source, so separate machines that receive the same
/// preHash do not scan the same nonces.
fn random_u64() -> u64 {
    use std::io::Read;
    let mut bytes = [0u8; 8];
    match std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)) {
        Ok(()) => u64::from_le_bytes(bytes),
        Err(_) => (now_ms() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ std::process::id() as u64,
    }
}

struct Rpc {
    url: String,
    agent: ureq::Agent,
}

impl Rpc {
    fn new(url: String) -> Self {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build();
        Self { url, agent }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let reply: Value = self
            .agent
            .post(&self.url)
            .send_json(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .map_err(|e| e.to_string())?
            .into_json()
            .map_err(|e| e.to_string())?;
        if let Some(error) = reply.get("error") {
            return Err(format!("{method}: {}", error["message"].as_str().unwrap_or("error")));
        }
        Ok(reply["result"].clone())
    }
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.strip_prefix("0x").unwrap_or(text);
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// AccountId from SS58 (one prefix byte + 32 bytes + 2 checksum bytes) or 0x hex.
fn account_id(payout: &str) -> Result<[u8; 32], String> {
    let bytes = if payout.starts_with("0x") {
        hex_decode(payout).ok_or("invalid hex")?
    } else {
        let raw = bs58::decode(payout).into_vec().map_err(|e| e.to_string())?;
        if raw.len() != 35 {
            return Err("expected an SS58 address with a one-byte prefix".into());
        }
        let mut check = blake2b_512(&[b"SS58PRE".as_slice(), &raw[..33]].concat());
        check.truncate(2);
        if check != raw[33..] {
            return Err("invalid SS58 checksum".into());
        }
        raw[1..33].to_vec()
    };
    bytes.try_into().map_err(|_| "an AccountId must be 32 bytes".to_string())
}

/// Minimal BLAKE2b-512 (RFC 7693), used only for the SS58 checksum.
fn blake2b_512(data: &[u8]) -> Vec<u8> {
    const IV: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    const SIGMA: [[usize; 16]; 12] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
        [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
        [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
        [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
        [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
        [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
        [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
        [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
        [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    ];
    let mut h = IV;
    h[0] ^= 0x0101_0000 ^ 64;
    let blocks = if data.is_empty() { 1 } else { data.len().div_ceil(128) };
    for index in 0..blocks {
        let mut block = [0u8; 128];
        let chunk = &data[index * 128..data.len().min(index * 128 + 128)];
        block[..chunk.len()].copy_from_slice(chunk);
        let last = index + 1 == blocks;
        let counter = if last { data.len() as u128 } else { (index as u128 + 1) * 128 };
        let m: Vec<u64> = block.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(&h);
        v[8..].copy_from_slice(&IV);
        v[12] ^= counter as u64;
        v[13] ^= (counter >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        for s in SIGMA.iter() {
            let mut g = |a: usize, b: usize, c: usize, d: usize, x: u64, y: u64| {
                v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
                v[d] = (v[d] ^ v[a]).rotate_right(32);
                v[c] = v[c].wrapping_add(v[d]);
                v[b] = (v[b] ^ v[c]).rotate_right(24);
                v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
                v[d] = (v[d] ^ v[a]).rotate_right(16);
                v[c] = v[c].wrapping_add(v[d]);
                v[b] = (v[b] ^ v[c]).rotate_right(63);
            };
            g(0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    }
    h.iter().flat_map(|w| w.to_le_bytes()).collect()
}

pub(crate) const SHA256_IV: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// SHA-256 block for the 40-byte message preHash || nonce: the whole message fits one compression.
fn padded_block(pre_hash: &[u8; 32]) -> [u8; 64] {
    let mut block = [0u8; 64];
    block[..32].copy_from_slice(pre_hash);
    block[40] = 0x80;
    block[56..].copy_from_slice(&(40u64 * 8).to_be_bytes());
    block
}

/// sha256(preHash || nonce) through the `sha2` crate, independent of `cpu.rs` and the GPU kernel:
/// every seal is re-checked with it before submission. Returns big-endian words.
#[inline(always)]
fn hash_words(block: &mut [u8; 64], nonce: u64) -> [u32; 8] {
    block[32..40].copy_from_slice(&nonce.to_le_bytes());
    let mut state = SHA256_IV;
    sha2::compress256(&mut state, std::slice::from_ref(GenericArray::from_slice(block)));
    state
}

pub(crate) fn target_words(target: &[u8; 32]) -> [u32; 8] {
    std::array::from_fn(|i| u32::from_be_bytes(target[i * 4..i * 4 + 4].try_into().unwrap()))
}

fn words_hex(words: &[u32; 8]) -> String {
    words.iter().map(|w| format!("{w:08x}")).collect()
}

/// Searches for a nonce on `threads` CPU threads and, if given, on the GPU. While they hash, the
/// calling thread checks `is_stale` every `poll` and stops the search when it returns true (for
/// example when the network has a new best block).
/// Returns (nonce if found, hashes checked).
fn solve(
    pre_hash: &[u8; 32],
    target: &[u8; 32],
    threads: usize,
    gpu: Option<&mut gpu::Gpu>,
    start: u64,
    poll: Duration,
    mut is_stale: impl FnMut() -> bool,
) -> (Option<u64>, u64) {
    let stop = AtomicBool::new(false);
    let found = AtomicBool::new(false);
    let result = AtomicU64::new(0);
    let hashes = AtomicU64::new(0);
    let job = cpu::Job::new(pre_hash, target);
    std::thread::scope(|scope| {
        if let Some(gpu) = gpu {
            let (stop, found, result, hashes) = (&stop, &found, &result, &hashes);
            scope.spawn(move || {
                // The GPU range starts 2^62 away from the CPU range, so they cannot overlap
                let (nonce, done) = gpu.search(pre_hash, target, start.wrapping_add(1 << 62), stop);
                if let Some(nonce) = nonce {
                    if !found.swap(true, Ordering::Relaxed) {
                        result.store(nonce, Ordering::Relaxed);
                    }
                    stop.store(true, Ordering::Relaxed);
                }
                hashes.fetch_add(done, Ordering::Relaxed);
            });
        }
        for thread in 0..threads {
            let (stop, found, result, hashes, job) = (&stop, &found, &result, &hashes, &job);
            scope.spawn(move || {
                let done = cpu_worker::<{ cpu::LANES }>(job, start, thread, threads, stop, found, result);
                hashes.fetch_add(done, Ordering::Relaxed);
            });
        }
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(poll);
            if !stop.load(Ordering::Relaxed) && is_stale() {
                stop.store(true, Ordering::Relaxed);
            }
        }
    });
    let nonce = found.load(Ordering::Relaxed).then(|| result.load(Ordering::Relaxed));
    (nonce, hashes.load(Ordering::Relaxed))
}

/// One CPU thread: nonces `start + thread + i * threads`, `N` interleaved at a time.
/// Returns the number of hashes checked.
fn cpu_worker<const N: usize>(
    job: &cpu::Job,
    start: u64,
    thread: usize,
    threads: usize,
    stop: &AtomicBool,
    found: &AtomicBool,
    result: &AtomicU64,
) -> u64 {
    let stride = threads as u64;
    let mut nonce = start.wrapping_add(thread as u64);
    let mut done = 0u64;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..4096 / N {
            let nonces: [u64; N] = std::array::from_fn(|l| nonce.wrapping_add(l as u64 * stride));
            if let Some(lane) = job.check(nonces) {
                if !found.swap(true, Ordering::Relaxed) {
                    result.store(nonces[lane], Ordering::Relaxed);
                }
                stop.store(true, Ordering::Relaxed);
                return done + (lane as u64 + 1);
            }
            nonce = nonce.wrapping_add(N as u64 * stride);
            done += N as u64;
        }
    }
    done
}

/// Hash rate against an unreachable target: CPU alone, GPU alone and both together.
fn bench(threads: usize, mut gpu: Option<gpu::Gpu>, seconds: f64) {
    let phase = Duration::from_secs_f64(seconds);
    let run = |threads: usize, gpu: Option<&mut gpu::Gpu>| {
        let started = Instant::now();
        let (_, hashes) = solve(&[7u8; 32], &[0u8; 32], threads, gpu, random_u64(), Duration::from_millis(50), || {
            started.elapsed() > phase
        });
        hashes as f64 / started.elapsed().as_secs_f64() / 1e6
    };
    if threads > 0 {
        log(format!("CPU, {threads} threads: {:.0} MH/s", run(threads, None)));
    }
    if let Some(gpu) = gpu.as_mut() {
        let name = gpu.name.clone();
        log(format!("GPU {name}: {:.0} MH/s", run(0, Some(gpu))));
        if threads > 0 {
            log(format!("CPU {threads} threads + GPU: {:.0} MH/s", run(threads, Some(gpu))));
        }
    }
}

/// Checks both kernels against the `sha2` crate: CPU digests for edge and random nonces, and GPU
/// seals for an easy target, including nonces that cross the 32-bit boundary.
fn validate(gpu: Option<&mut gpu::Gpu>) -> bool {
    let mut ok = true;
    let mut cpu_checked = 0;
    for _ in 0..8 {
        let pre_hash: [u8; 32] = std::array::from_fn(|_| random_u64() as u8);
        let job = cpu::Job::new(&pre_hash, &[0xff; 32]);
        let mut block = padded_block(&pre_hash);
        let mut nonces = vec![0, 1, 0xffff_ffff, 0x1_0000_0000, u64::MAX - 1, u64::MAX];
        nonces.extend((0..250).map(|_| random_u64()));
        for chunk in nonces.chunks_exact(cpu::LANES) {
            let lanes: [u64; cpu::LANES] = chunk.try_into().unwrap();
            for (nonce, digest) in lanes.iter().zip(job.hash(lanes)) {
                let expected = hash_words(&mut block, *nonce);
                if digest != expected {
                    ok = false;
                    log(format!("CPU mismatch at nonce {nonce:#x}: {} != {}", words_hex(&digest), words_hex(&expected)));
                }
                cpu_checked += 1;
            }
        }
    }
    log(format!("CPU: {cpu_checked} digests compared with sha2"));

    if let Some(gpu) = gpu {
        let mut target = [0xffu8; 32];
        target[..3].copy_from_slice(&[0x00, 0x00, 0x3f]);
        let starts = [random_u64(), random_u64(), 0, 0xffff_ff00, 0xffff_ffff_0000_0000, u64::MAX - 1_000_000, random_u64(), random_u64()];
        for start in starts {
            let pre_hash: [u8; 32] = std::array::from_fn(|_| random_u64() as u8);
            let stop = AtomicBool::new(false);
            match gpu.search(&pre_hash, &target, start, &stop) {
                (Some(nonce), _) => {
                    let digest = hash_words(&mut padded_block(&pre_hash), nonce);
                    let passes = digest <= target_words(&target);
                    ok &= passes;
                    log(format!(
                        "GPU seal {nonce:#018x}: {} {}",
                        words_hex(&digest),
                        if passes { "ok" } else { "FAILS TARGET" }
                    ));
                }
                (None, _) => {
                    ok = false;
                    log(format!("GPU found no seal from {start:#x}"));
                }
            }
        }
    }
    log(if ok { "validation passed" } else { "VALIDATION FAILED" });
    ok
}

fn parse_hash_str(text: &str) -> Option<[u8; 32]> {
    hex_decode(text)?.try_into().ok()
}

fn parse_hash(value: &Value) -> Option<[u8; 32]> {
    parse_hash_str(value.as_str()?)
}

fn is_own_block(rpc: &Rpc, hash: &str, account_hex: &str) -> Result<bool, String> {
    let header = rpc.call("chain_getHeader", json!([hash]))?;
    Ok(header["digest"]["logs"]
        .as_array()
        .map(|logs| logs.iter().any(|log| log.as_str().unwrap_or("").contains(account_hex)))
        .unwrap_or(false))
}

fn block_number(header: &Value) -> u64 {
    header["number"].as_str().and_then(|n| u64::from_str_radix(n.trim_start_matches("0x"), 16).ok()).unwrap_or(0)
}

fn main() {
    let options = parse_options();
    let mut gpu = if options.gpu {
        match gpu::Gpu::new() {
            Ok(gpu) => Some(gpu),
            Err(error) => {
                log(format!("GPU unavailable ({error}), hashing on the CPU only"));
                None
            }
        }
    } else {
        None
    };
    if options.validate_only {
        std::process::exit(if validate(gpu.as_mut()) { 0 } else { 1 });
    }
    if gpu.is_none() && options.threads == 0 {
        eprintln!("neither a GPU nor CPU threads to hash with");
        std::process::exit(2);
    }
    if options.bench {
        bench(options.threads, gpu, options.seconds.unwrap_or(5.0));
        return;
    }
    let start_nonce = options.nonce_offset.unwrap_or_else(random_u64);
    let deadline = options.seconds.map(|s| Instant::now() + Duration::from_secs_f64(s));
    let expired = || deadline.is_some_and(|d| Instant::now() >= d);

    if let (Some(pre_hash), Some(target)) = (options.pre_hash, options.target) {
        log(format!("seal search from nonce {start_nonce:#018x}{}", if options.nonce_offset.is_some() { "" } else { " (random)" }));
        let started = Instant::now();
        let (nonce, hashes) = solve(&pre_hash, &target, options.threads, gpu.as_mut(), start_nonce, options.poll, expired);
        let rate = hashes as f64 / started.elapsed().as_secs_f64() / 1e6;
        match nonce {
            Some(nonce) if hash_words(&mut padded_block(&pre_hash), nonce) <= target_words(&target) => {
                let digest = hash_words(&mut padded_block(&pre_hash), nonce);
                log(format!("seal 0x{} (nonce {nonce}), hash {}, {hashes} hashes at {rate:.0} MH/s", hex(&nonce.to_le_bytes()), words_hex(&digest)));
            }
            _ => {
                log(format!("no seal: {hashes} hashes at {rate:.0} MH/s"));
                std::process::exit(1);
            }
        }
        return;
    }

    let account_hex = options.payout.as_deref().map(|payout| {
        hex(&account_id(payout).unwrap_or_else(|error| {
            eprintln!("payout address {payout}: {error}");
            std::process::exit(2);
        }))
    });
    let rpc = Rpc::new(options.rpc.clone());
    log(format!(
        "MFCoin Metal miner: CPU {} threads, GPU {}, RPC {}, payout {}, start nonce {start_nonce:#018x}, max lead {} s",
        options.threads,
        gpu.as_ref().map(|g| g.name.as_str()).unwrap_or("none"),
        options.rpc,
        account_hex.as_deref().map(|a| format!("0x{a}")).unwrap_or_else(|| "chosen by the node".into()),
        options.max_lead_ms as f64 / 1000.0
    ));

    let mut state = State { account_hex, ..State::default() };
    let mut nonce_base = start_nonce;

    while !expired() {
        let step = (|| -> Result<(), String> {
            state.maybe_report(&rpc)?;

            let health = rpc.call("system_health", json!([]))?;
            let reason = if health["isSyncing"].as_bool().unwrap_or(true) {
                Some("node is syncing")
            } else if health["peers"].as_u64().unwrap_or(0) == 0 {
                Some("node has no peers")
            } else {
                None
            };
            if let Some(reason) = reason {
                if state.waiting != Some(reason) {
                    log(format!("waiting: {reason}"));
                    state.waiting = Some(reason);
                }
                std::thread::sleep(Duration::from_secs(1));
                return Ok(());
            }
            state.waiting = None;

            let work = rpc.call("mfc_powWork", json!([]))?;
            let Some(best_hash) = work["bestHash"].as_str().map(str::to_string) else {
                std::thread::sleep(options.poll);
                return Ok(());
            };
            if best_hash == state.last_parent {
                std::thread::sleep(options.poll);
                return Ok(());
            }
            // Rule 1: never build on our own block
            if let Some(account_hex) = &state.account_hex {
                if is_own_block(&rpc, &best_hash, account_hex)? {
                    state.last_parent = best_hash;
                    return Ok(());
                }
            }
            // The new block's timestamp must not run ahead of the clock
            let parent_ts = work["notBefore"].as_i64().unwrap_or(0) - BLOCK_TIME_MS;
            if parent_ts + MINIMUM_PERIOD_MS - now_ms() > options.max_lead_ms {
                std::thread::sleep(options.poll);
                return Ok(());
            }
            let (Some(pre_hash), Some(target)) = (parse_hash(&work["preHash"]), parse_hash(&work["target"])) else {
                return Err("unexpected mfc_powWork format".into());
            };
            state.difficulty = work["difficulty"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);

            // Hash until a seal is found, the network moves on or the deadline passes
            let started = Instant::now();
            let (nonce, hashes) = solve(&pre_hash, &target, options.threads, gpu.as_mut(), nonce_base, options.poll, || {
                if expired() || state.maybe_report(&rpc).is_err() {
                    return true;
                }
                match rpc.call("mfc_powWork", json!([])) {
                    Ok(current) => current["bestHash"].as_str() != Some(best_hash.as_str()),
                    Err(_) => true,
                }
            });
            nonce_base = nonce_base.wrapping_add(hashes + options.threads as u64);
            state.hashes += hashes;
            state.hashing += started.elapsed();
            state.last_parent = best_hash.clone();
            let Some(nonce) = nonce else {
                state.stale += 1;
                return Ok(());
            };

            // Re-check with sha2: only a seal that certainly meets the target goes to the node
            if hash_words(&mut padded_block(&pre_hash), nonce) > target_words(&target) {
                log(format!("error: seal {nonce} does not meet the target, dropped"));
                return Ok(());
            }
            let seal = format!("0x{}", hex(&nonce.to_le_bytes()));
            let ok = rpc.call("mfc_submitPowSeal", json!([best_hash, seal]))?.as_bool().unwrap_or(false);
            state.submitted += 1;
            state.accepted += ok as u64;
            log(format!(
                "{} on parent {}…: {:.1} s, {} hashes",
                if ok { "✅ block found and accepted by the node" } else { "✖ seal found, but the parent is already outdated" },
                &best_hash[..12],
                started.elapsed().as_secs_f64(),
                hashes,
            ));
            Ok(())
        })();
        if let Err(error) = step {
            log(format!("error: {error}; retrying in 3 s"));
            std::thread::sleep(Duration::from_secs(3));
        }
    }
    state.last_report = None;
    let _ = state.maybe_report(&rpc);
}

#[derive(Default)]
struct State {
    account_hex: Option<String>,
    last_parent: String,
    waiting: Option<&'static str>,
    submitted: u64,
    accepted: u64,
    stale: u64,
    finalized_own: u64,
    checked_final: Option<u64>,
    last_report: Option<Instant>,
    hashes: u64,
    hashing: Duration,
    difficulty: f64,
}

impl State {
    /// Summary every 30 s: hash rate, difficulty, expected time per block and our finalized blocks.
    fn maybe_report(&mut self, rpc: &Rpc) -> Result<(), String> {
        if self.last_report.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return Ok(());
        }
        self.last_report = Some(Instant::now());
        let health = rpc.call("system_health", json!([]))?;
        let final_hash = rpc.call("chain_getFinalizedHead", json!([]))?;
        let final_number = block_number(&rpc.call("chain_getHeader", json!([final_hash]))?);
        let mut own = String::new();
        if let Some(account_hex) = &self.account_hex {
            let from = self.checked_final.map(|n| n + 1).unwrap_or(final_number + 1);
            for number in from..=final_number {
                let hash = rpc.call("chain_getBlockHash", json!([number]))?;
                if is_own_block(rpc, hash.as_str().unwrap_or(""), account_hex)? {
                    self.finalized_own += 1;
                    log(format!("🏆 our block #{number} is finalized ({})", hash.as_str().unwrap_or("")));
                }
            }
            own = format!(", own finalized {}", self.finalized_own);
        }
        self.checked_final = Some(final_number);
        let rate = if self.hashing.is_zero() { 0.0 } else { self.hashes as f64 / self.hashing.as_secs_f64() };
        let eta = if rate > 0.0 && self.difficulty > 0.0 {
            format!("~{:.1} h per block", self.difficulty / rate / 3600.0)
        } else {
            "-".into()
        };
        log(format!(
            "finalized #{final_number}, peers {}, {:.0} MH/s, difficulty {:.2e}, {eta}; submitted {}, accepted {}, \
             work changes {}{own}",
            health["peers"],
            rate / 1e6,
            self.difficulty,
            self.submitted,
            self.accepted,
            self.stale,
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ss58_payout() {
        let id = account_id("5DkCPpzh5uJf4Xe4Uyio4dXRy9Wp9zLRAQu4Za9XHhrxWcqA").unwrap();
        assert_eq!(hex(&id), "4a5ade7e575218118eeeac0e3d986a65a916e24d1bb30235b95fd48858aa5225");
        assert!(account_id("5DkCPpzh5uJf4Xe4Uyio4dXRy9Wp9zLRAQu4Za9XHhrxWcqB").is_err());
    }

    #[test]
    fn blake2b_matches_rfc_vector() {
        // RFC 7693, appendix A: BLAKE2b-512("abc")
        assert_eq!(&hex(&blake2b_512(b"abc"))[..32], "ba80a53f981c4d0d6a2797b69f12f6e9");
    }

    #[test]
    fn parses_nonce_offsets() {
        assert_eq!(parse_u64("42"), Some(42));
        assert_eq!(parse_u64("0xff"), Some(255));
        assert_eq!(parse_u64("0x"), None);
        assert_eq!(parse_u64("-1"), None);
    }

    #[test]
    fn single_compression_matches_sha256() {
        let pre_hash = [0x5au8; 32];
        let mut block = padded_block(&pre_hash);
        for nonce in [0u64, 1, 0xdead_beef, u64::MAX] {
            let mut payload = pre_hash.to_vec();
            payload.extend_from_slice(&nonce.to_le_bytes());
            let words: Vec<u8> = hash_words(&mut block, nonce).iter().flat_map(|w| w.to_be_bytes()).collect();
            assert_eq!(words, Sha256::digest(&payload).to_vec());
        }
    }

    /// The interleaved CPU kernel (midstate + ARMv8 instructions) matches reference SHA-256 for any
    /// number of interleaved hashes.
    #[test]
    fn interleaved_cpu_hash_matches_sha256() {
        fn check<const N: usize>(job: &cpu::Job, pre_hash: &[u8; 32], nonces: [u64; N]) {
            for (nonce, digest) in nonces.iter().zip(job.hash(nonces)) {
                let mut payload = pre_hash.to_vec();
                payload.extend_from_slice(&nonce.to_le_bytes());
                let bytes: Vec<u8> = digest.iter().flat_map(|w| w.to_be_bytes()).collect();
                assert_eq!(bytes, Sha256::digest(&payload).to_vec(), "N={N}, nonce {nonce}");
            }
        }
        for seed in [0x00u8, 0x5a, 0xff] {
            let pre_hash: [u8; 32] = std::array::from_fn(|i| seed ^ (i as u8).wrapping_mul(37));
            let job = cpu::Job::new(&pre_hash, &[0xff; 32]);
            check(&job, &pre_hash, [0]);
            check(&job, &pre_hash, [1, 0xdead_beef]);
            check(&job, &pre_hash, [0xffff_ffff, 0x1_0000_0000, u64::MAX]);
            check(&job, &pre_hash, [7, 1 << 40, 12345678901234, u64::MAX - 1]);
        }
    }

    #[test]
    fn seal_meets_target_like_node() {
        let pre_hash = [0x42u8; 32];
        let mut target = [0xffu8; 32];
        target[0] = 0x00;
        target[1] = 0x0f;
        let (nonce, _) = solve(&pre_hash, &target, 4, None, 0, Duration::from_millis(5), || false);
        let nonce = nonce.unwrap();
        let mut payload = pre_hash.to_vec();
        payload.extend_from_slice(&nonce.to_le_bytes());
        assert!(Sha256::digest(&payload).as_slice() <= target.as_slice());
    }

    /// The GPU finds seals that meet the target under reference SHA-256 for different preHash values,
    /// including nonces that cross the 32-bit boundary.
    #[test]
    fn gpu_seal_meets_target() {
        let mut gpu = gpu::Gpu::new().expect("GPU");
        let mut target = [0xffu8; 32];
        target[0] = 0x00;
        target[1] = 0x00;
        target[2] = 0x3f;
        for (seed, start) in [(0x11u8, 0u64), (0x99, 0xffff_ff00), (0xe7, u64::MAX - 1_000_000)] {
            let pre_hash: [u8; 32] = std::array::from_fn(|i| seed.wrapping_mul(i as u8 + 1));
            let stop = AtomicBool::new(false);
            let (nonce, hashes) = gpu.search(&pre_hash, &target, start, &stop);
            let nonce = nonce.expect("seal");
            assert!(hashes > 0);
            let mut payload = pre_hash.to_vec();
            payload.extend_from_slice(&nonce.to_le_bytes());
            let digest = Sha256::digest(&payload);
            assert!(digest.as_slice() <= target.as_slice(), "nonce {nonce}: {}", hex(&digest));
        }
    }
}
