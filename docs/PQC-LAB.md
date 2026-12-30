# Stage 11.2 laboratory: ML-DSA implementations

Status: results of 2026-12-08, measured with `fips204` 0.5.0. The decision based on them was accepted on 2026-12-16 and
the code now pins 0.5.2; see [PQC-DECISION-11.2.md](PQC-DECISION-11.2.md), section 5. Nothing here is deployed. The code is in [`pqc-lab/`](../pqc-lab), a
standalone crate that is not part of the node workspace and is never linked into the runtime.

## Candidates

| Implementation | Language | `no_std` / runtime Wasm | Maintainer | RustSec advisories |
|---|---|---|---|---|
| RustCrypto `ml-dsa` 0.1.2 | Rust | yes | RustCrypto | RUSTSEC-2025-0144: timing side channel in decomposition. Fixed in 0.1.0-rc.3. |
| `fips204` 0.5.0 | Rust | yes | IntegrityChain | None when tested. Later: GHSA-qm6h-6xvj-x26r and GHSA-76g4-mq38-7mcv, fixed in 0.5.1; RUSTSEC-2026-0707, fixed in 0.5.2. |
| `libcrux-ml-dsa` 0.0.12 | Rust, partly formally verified (hax) | yes | Cryspen | 2026-0076: panic decoding hints during verification. 2026-0077: wrong norm check during verification. Both fixed in 0.0.8. 2026-0125/0126: AVX2 verification edge cases, fixed in 0.0.9. |
| PQClean via `pqcrypto-mldsa` 0.1.2 | C | no | none | RUSTSEC-2026-0166: unmaintained, PQClean archived. 2026-0586: accepts non-conforming signatures with `avx2`. 2026-0657: `sign_ctx` leaks uninitialised memory when the context exceeds 255 bytes. All three unpatched. |

PQClean serves only as an independent C reference for verification on desktop. It is not a candidate.

All three Rust crates are pre-1.0. The libcrux advisories are exactly the class that matters for a chain:
- A verifier that panics on a crafted signature is a denial of service in the runtime.
- A verifier that accepts a signature other implementations reject is a consensus split.

## Conformance: NIST ACVP vectors

Vectors come from usnistgov/ACVP-Server at commit `c719d09`
(`gen-val/json-files/ML-DSA-{keyGen,sigGen,sigVer}-FIPS204/internalProjection.json`).
`fetch-vectors.sh` pins that commit and checks the SHA-256 of each file.

The tests use the interface an on-chain key binding would use:
- **keyGen:** seed → key pair, ML-DSA.KeyGen_internal.
- **sigGen:** external pure ML-DSA.Sign with a context, in both the deterministic and the hedged (`rnd`) variants.
- **sigVer:** external pure verification. Of the 45 tests, 36 must be rejected: modified message, commitment, hint or z.

| Implementation | keyGen | sigGen | sigVer |
|---|---|---|---|
| RustCrypto `ml-dsa` | 75/75 | 90/90 | 45/45 |
| `fips204` | 75/75 | 90/90 | 45/45 |
| `libcrux-ml-dsa` | 75/75 | 90/90 | 45/45 |
| PQClean (C) | not exposed | not exposed | 45/45 |

The three Rust crates give the same result when compiled to `wasm32-wasip1` and run under wasmtime.

A control run with one byte of every expected signature changed fails 90/90 sigGen tests, so the
harness does detect mismatches.

```sh
cd pqc-lab && ./fetch-vectors.sh && cargo run --release -- kat vectors
```

## Differential fuzzing of verification

`pqc-lab diff N SEED` starts from valid tuples (public key, message, context, signature) for all
three parameter sets. It applies one to three mutations:
- bit flips;
- boundary bytes;
- 0x00/0xff blocks over the z and hint regions;
- public-key bit flips and message edits;
- context lengths 0, 1, 254, 255 and 256;
- signature truncation and extension.

All implementations must return the same verdict without panicking. A mutated input that any
implementation accepts is reported separately.

| Run | Cases | Divergences | Panics | Changed input accepted |
|---|---|---|---|---|
| seed 1835426609 | 300,000 × 4 implementations | 0 | 0 | 0 |
| seed 20261208 | 3,000,000 × 4 implementations | 0 | 0 | 0 |

Mutations that left the input unchanged were excluded, for example writing zeros over the zero tail of the hint.

### Coverage-guided fuzzing

`pqc-lab/fuzz` has two `cargo-fuzz` (libFuzzer) targets. Both run on the same implementations as the harness above.
- **`verify_diff`** treats the fuzz input as a parameter set, a context, a message, a public key and a signature, and
  requires the same verdict from all four implementations. The corpus starts with 12 valid tuples, so the fuzzer can
  mutate real signatures and does not have to discover the format from scratch.
- **`sign_diff`** derives a key pair from a fuzzed seed. Each Rust implementation signs a fuzzed message and context
  with fuzzed signing randomness. The target requires byte-identical keys and signatures from all three, and
  acceptance by every verifier.

| Target | Time | Executions | Coverage (edges) | Corpus | Crashes or divergences |
|---|---|---|---|---|---|
| `verify_diff` | 20 min | 1,821,269 | 6,225 | 408 inputs | 0 |
| `sign_diff` | 20 min | 164,367 | 14,866 | 1,085 inputs | 0 |

These runs used libFuzzer with `cargo +nightly fuzz run -O` on an M2 Pro on 2026-12-08, and the two targets ran in
parallel. Neither run wrote a crash artifact.

```sh
cd pqc-lab/fuzz && cargo +nightly run --release --bin seed_corpus corpus/verify_diff
cargo +nightly fuzz run -O verify_diff corpus/verify_diff -- -max_len=8192
```

## Benchmarks

The tables give the median of 100–300 runs in µs, measured on an Apple M2 Pro with Rust 1.88.0.
- Signing includes decoding the expanded secret key.
- Verification includes decoding the public key and the signature.
- Message: 64 bytes; context: `mfcoin`.

### Desktop, native aarch64

| Implementation | Param | keygen | sign | verify |
|---|---|---|---|---|
| RustCrypto | ML-DSA-44 | 166.8 | 541.2 | 94.8 |
| fips204 | ML-DSA-44 | 103.3 | 237.7 | 66.5 |
| libcrux (portable) | ML-DSA-44 | 27.0 | 104.5 | 30.0 |
| PQClean (C) | ML-DSA-44 | — | — | 20.1 |
| RustCrypto | ML-DSA-65 | 231.5 | 777.8 | 148.8 |
| fips204 | ML-DSA-65 | 178.1 | 289.5 | 108.0 |
| libcrux (portable) | ML-DSA-65 | 57.8 | 127.7 | 49.8 |
| PQClean (C) | ML-DSA-65 | — | — | 30.2 |
| RustCrypto | ML-DSA-87 | 324.7 | 1153.3 | 236.8 |
| fips204 | ML-DSA-87 | 250.8 | 424.2 | 176.1 |
| libcrux (portable) | ML-DSA-87 | 74.3 | 188.4 | 79.0 |
| PQClean (C) | ML-DSA-87 | — | — | 48.2 |

### Runtime-like Wasm

These numbers are for `wasm32-wasip1` under wasmtime 22 with Cranelift, the compiler Substrate's executor uses.

| Implementation | Param | keygen | sign | verify |
|---|---|---|---|---|
| RustCrypto | ML-DSA-44 | 568.8 | 1941.9 | 396.7 |
| fips204 | ML-DSA-44 | 148.8 | 328.1 | 89.0 |
| libcrux | ML-DSA-44 | 61.2 | 204.2 | 63.5 |
| RustCrypto | ML-DSA-65 | 882.2 | 2321.4 | 621.8 |
| fips204 | ML-DSA-65 | 250.2 | 393.1 | 147.5 |
| libcrux | ML-DSA-65 | 118.8 | 253.7 | 106.3 |
| RustCrypto | ML-DSA-87 | 1321.6 | 3373.8 | 976.7 |
| fips204 | ML-DSA-87 | 356.0 | 586.5 | 243.0 |
| libcrux | ML-DSA-87 | 167.0 | 390.7 | 170.6 |

### Runtime code size

`pqc-lab/wasm-verify` builds a `no_std`, verify-only ML-DSA-65 module for `wasm32-unknown-unknown`
(LTO, `opt-level=3`, `panic=abort`). Each module was run through the 15 ML-DSA-65 sigVer vectors and
answered all of them correctly. Rebuilding each one from scratch reproduced the same bytes.

| Implementation | Wasm bytes | gzip | SHA-256 |
|---|---|---|---|
| RustCrypto | 46,172 | 12,962 | `3778810e…` |
| fips204 | 51,319 | 12,055 | `05102abf…` |
| libcrux | 169,590 | 43,608 | `5182314b…` |

Android was measured later: signing takes about 1.9 ms in the browser on both phones tested, and 1.6 ms at the median
inside an Android app on a flagship phone, key derivation included.

## Side channels and secret handling

### Timing of signing

`pqc-lab ct N` runs a dudect-style fixed-vs-random Welch t-test on ML-DSA-65 signing:
- It keeps only keys that sign the fixed message in a single rejection-loop attempt. The number of attempts may
  legitimately vary under FIPS 204.
- It then compares one fixed key against random keys from that pool. |t| > 4.5 is dudect's leak threshold.

Two controls run with the same keys and the same harness:
- **A/A:** the fixed key against itself, which measures noise;
- **verify:** fixed vs random *public* keys. Verification touches no secret at all.

| Implementation | Sign, fixed vs random key | A/A | Verify control |
|---|---|---|---|
| RustCrypto | 13.3 | 7.1 | 54.6 |
| `fips204` | 24.9 | 0.9 | 41.6 |
| `libcrux` | 44.2 | 0.9 | 72.9 |

These are 30,000 samples per class on an M2 Pro, with the fuzzers running at the same time. RustCrypto's A/A value
shows that the noise was high in its run.

**Reading.** Verification shows a *larger* key-to-key difference than signing, although it uses only public data.
The whole-operation difference therefore comes from public key material, as expected: ExpandA samples the matrix
from `rho` by rejection. The test cannot confirm or refute constant-time handling of the secret. The per-function
analysis below answers that.

`fips204` states that key generation and signing do not branch on secret data within one attempt. It ships its own
dudect measurements under the `dudect` feature.

### Per-function analysis: ctgrind

`pqc-lab/ctgrind` runs ML-DSA-65 signing under Valgrind memcheck, the ctgrind or TIMECOP method:
- The secret parts of the expanded key are marked *undefined*: K, s1, s2 and t0. The signing randomness is marked too.
- rho and tr stay defined, because they are public.
- Memcheck then reports every branch and every memory address that depends on a secret.
- A disassembly scan looks for hardware division (`div`/`idiv`). Memcheck cannot see variable-time arithmetic, which
  was the RUSTSEC-2025-0144 class.

The workflow `pqc-ctgrind.yml` ran on Ubuntu 24.04 x86_64, run 48144451145, with 16 signatures per implementation.

| Implementation | Secret-dependent sites | Where |
|---|---|---|
| `fips204` | 6 | `sk_decode` and `bit_unpack` range checks; `sample_in_ball` (branch and index); rejection test `ml_dsa.rs:309`; `hint_bit_pack` |
| RustCrypto `ml-dsa` | 7 | `BitUnPack` range assert; `sample_in_ball` (branch and index); rejection test `signing.rs:356`; hint checks and `Hint::bit_pack` |
| `libcrux` portable path | 2 | `sample_challenge_ring_element` → `inside_out_shuffle` (branch and index) |
| `libcrux` AVX2 path | — | Valgrind aborts on its AVX2 instructions (`LibVEX called failure_exit`). Not analysed. |

Every reported site falls into one of four expected categories:
1. **Key validity:** the range checks while decoding s1 and s2 branch on the secret coefficients. For a valid key the
   outcome is always the same, so they reveal only whether the key is malformed. `fips204` accumulates the check in
   constant time and branches once at the end. RustCrypto asserts per coefficient.
2. **SampleInBall on the commitment hash c̃:** FIPS 204's rejection sampling of the challenge. Reference implementations
   also treat c̃ as public. It is public for the accepted attempt, because it is in the signature. For rejected
   attempts it is not published. Whether timing on rejected c̃ matters is the one item to put to the reviewer.
3. **The rejection decision:** whether an attempt is rejected. FIPS 204 allows the attempt count to vary. The norm
   computations themselves are not reported, so they are constant time.
4. **Encoding the final signature:** hint packing branches on hint bits that are published in the signature.

**Hardware division:** all of it is on public values.
- `fips204::w1_encode` computes `(q − 1) / (2·γ2)`, a function of the parameter set only.
- libcrux's `matrix_flat` divides during ExpandA on the public rho.
- RustCrypto contains no division in the scanned code.

**Reading:** no secret-dependent branch, memory index or division outside these expected categories was found in
`fips204` or RustCrypto, nor in libcrux's portable path. This is a strong positive signal for `fips204`, but it does not
replace the independent review.

### Wiping secrets

| Implementation | Secret key on drop | Intermediates |
|---|---|---|
| `fips204` | `ZeroizeOnDrop` on the private key | `rnd`, hash state (sha3 `zeroize`) and `c_tilde` wiped |
| RustCrypto `ml-dsa` | only with the optional `zeroize` feature, which is **off by default** | same feature |
| `libcrux-ml-dsa` | not wiped: no `zeroize` in the crate | not wiped |

This only matters for wallets, which hold secret keys. The runtime only verifies. A wallet that uses RustCrypto must
enable the `zeroize` feature. A wallet that uses `libcrux` must keep the key in its own wiped buffer.

## Sizes (FIPS 204)

| Param | NIST category | Public key | Signature |
|---|---|---|---|
| ML-DSA-44 | 2 | 1,312 B | 2,420 B |
| ML-DSA-65 | 3 | 1,952 B | 3,309 B |
| ML-DSA-87 | 5 | 2,592 B | 4,627 B |

An Sr25519 signature is 64 bytes. A hybrid transaction therefore grows by about 3.3 KB with ML-DSA-65.
Bandwidth, block fill and archive growth are measured in 11.3. With the final weights from the reference machine, weight
and not length limits the number of hybrid transactions in a block.

## Preliminary reading

Written on 2026-12-08, before the reviews. The decision record replaces it.

- **`fips204`** is the leading runtime candidate:
  - all vectors pass;
  - no advisories at that time;
  - the smallest runtime module;
  - ML-DSA-65 verifies in about 150 µs in Wasm, 4× faster than RustCrypto.
- **`libcrux-ml-dsa`** is the fastest implementation and partly formally verified. It is 3.3× larger in Wasm, and
  its 2026 verification advisories argue for keeping it as the second, independent implementation in
  differential tests rather than as the only verifier.
- **RustCrypto `ml-dsa`** is the most used crate. In runtime Wasm, however, its verification is 4× slower than `fips204`'s.
- **Parameter set:** ML-DSA-65 (category 3) is the working default, matching the architecture record. ML-DSA-44 saves
  about 0.9 KB per signature.

## Decision record

[PQC-DECISION-11.2.md](PQC-DECISION-11.2.md), status **Accepted** since 2026-12-16:
- ML-DSA-65, verified in the runtime by `fips204`;
- `libcrux` as the second, independent implementation.

## Remaining 11.2 work

None. The independent review and the Android measurements are done.
