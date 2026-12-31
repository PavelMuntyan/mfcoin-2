//! sha256(preHash || nonce_le) on the CPU with the ARMv8 SHA-256 instructions (`sha256h`, `sha256su0/1`).
//!
//! A single round chain is bound by `sha256h` latency: each instruction waits for the previous one.
//! The kernel therefore interleaves `LANES` independent nonces so the pipeline stays busy. Rounds
//! 0..7 depend only on preHash and are computed once per job.

use core::arch::aarch64::*;

include!("sha256_k.rs");

/// Hashes interleaved per core. On an M2 Pro four chains are about 4% faster than one; most of the gain
/// over the plain `sha2` path (about 12-15%) comes from the midstate and the unrolled rounds.
pub const LANES: usize = 4;

const _: () = assert!(cfg!(target_feature = "sha2"), "requires a CPU with the ARMv8 SHA-256 instructions");

/// SHA-256 state after rounds 0..7, which depend only on preHash.
pub fn midstate(w: &[u32; 8]) -> [u32; 8] {
    let mut s = crate::SHA256_IV;
    for r in 0..8 {
        let [a, b, c, d, e, f, g, h] = s;
        let t1 = h
            .wrapping_add(e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25))
            .wrapping_add((e & f) ^ (!e & g))
            .wrapping_add(K[r])
            .wrapping_add(w[r]);
        let t2 = (a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22)).wrapping_add((a & b) ^ (a & c) ^ (b & c));
        s = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
    }
    s
}

pub fn pre_hash_words(pre_hash: &[u8; 32]) -> [u32; 8] {
    std::array::from_fn(|i| u32::from_be_bytes(pre_hash[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// Everything that stays fixed for one job.
#[derive(Clone, Copy)]
pub struct Job {
    abcd: uint32x4_t,
    efgh: uint32x4_t,
    w0: uint32x4_t,
    w1: uint32x4_t,
    w3: uint32x4_t,
    target: [u32; 8],
}

impl Job {
    pub fn new(pre_hash: &[u8; 32], target: &[u8; 32]) -> Self {
        let w = pre_hash_words(pre_hash);
        let mid = midstate(&w);
        unsafe {
            Self {
                abcd: vld1q_u32(mid.as_ptr()),
                efgh: vld1q_u32(mid[4..].as_ptr()),
                w0: vld1q_u32(w.as_ptr()),
                w1: vld1q_u32(w[4..].as_ptr()),
                w3: vld1q_u32([0, 0, 0, 320].as_ptr()),
                target: crate::target_words(target),
            }
        }
    }

    /// Digests for `N` nonces as big-endian words. Round groups are written out explicitly: with a loop
    /// over groups the compiler keeps the message schedule in memory and reloads it every step.
    #[inline(always)]
    pub fn hash<const N: usize>(&self, nonces: [u64; N]) -> [[u32; 8]; N] {
        unsafe {
            let mut abcd = [self.abcd; N];
            let mut efgh = [self.efgh; N];
            // Message schedule, 4 words per vector, one per chain
            let mut w0 = [self.w0; N];
            let mut w1 = [self.w1; N];
            let mut w2: [uint32x4_t; N] = std::array::from_fn(|l| {
                let words = [(nonces[l] as u32).swap_bytes(), ((nonces[l] >> 32) as u32).swap_bytes(), 0x8000_0000, 0];
                vld1q_u32(words.as_ptr())
            });
            let mut w3 = [self.w3; N];

            // 4 rounds for every chain back to back so their instructions interleave
            macro_rules! rounds {
                ($group:expr, $w:ident) => {
                    let k = vld1q_u32(K[$group * 4..].as_ptr());
                    for l in 0..N {
                        let wk = vaddq_u32($w[l], k);
                        let previous = abcd[l];
                        abcd[l] = vsha256hq_u32(abcd[l], efgh[l], wk);
                        efgh[l] = vsha256h2q_u32(efgh[l], previous, wk);
                    }
                };
            }
            // Next 4 schedule words replace the oldest ones
            macro_rules! schedule {
                ($a:ident, $b:ident, $c:ident, $d:ident) => {
                    for l in 0..N {
                        $a[l] = vsha256su1q_u32(vsha256su0q_u32($a[l], $b[l]), $c[l], $d[l]);
                    }
                };
            }
            // Groups 0 and 1 are already in the midstate
            rounds!(2, w2);
            rounds!(3, w3);
            schedule!(w0, w1, w2, w3); rounds!(4, w0);
            schedule!(w1, w2, w3, w0); rounds!(5, w1);
            schedule!(w2, w3, w0, w1); rounds!(6, w2);
            schedule!(w3, w0, w1, w2); rounds!(7, w3);
            schedule!(w0, w1, w2, w3); rounds!(8, w0);
            schedule!(w1, w2, w3, w0); rounds!(9, w1);
            schedule!(w2, w3, w0, w1); rounds!(10, w2);
            schedule!(w3, w0, w1, w2); rounds!(11, w3);
            schedule!(w0, w1, w2, w3); rounds!(12, w0);
            schedule!(w1, w2, w3, w0); rounds!(13, w1);
            schedule!(w2, w3, w0, w1); rounds!(14, w2);
            schedule!(w3, w0, w1, w2); rounds!(15, w3);

            let iv0 = vld1q_u32(crate::SHA256_IV.as_ptr());
            let iv1 = vld1q_u32(crate::SHA256_IV[4..].as_ptr());
            std::array::from_fn(|l| {
                let mut out = [0u32; 8];
                vst1q_u32(out.as_mut_ptr(), vaddq_u32(abcd[l], iv0));
                vst1q_u32(out[4..].as_mut_ptr(), vaddq_u32(efgh[l], iv1));
                out
            })
        }
    }

    /// Index of the first nonce whose digest does not exceed the target.
    #[inline(always)]
    pub fn check<const N: usize>(&self, nonces: [u64; N]) -> Option<usize> {
        self.hash(nonces).iter().position(|digest| *digest <= self.target)
    }
}
