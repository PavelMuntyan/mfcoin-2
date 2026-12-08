# Stage 11.2 laboratory: ML-DSA implementations

Status: first results, 2026-12-08. Nothing here is deployed. The code is in [`pqc-lab/`](../pqc-lab), a
standalone crate that is not part of the node workspace and is never linked into the runtime.

## Candidates

| Implementation | Language | `no_std` / runtime Wasm | Maintainer | RustSec advisories |
|---|---|---|---|---|
| RustCrypto `ml-dsa` 0.1.2 | Rust | yes | RustCrypto | RUSTSEC-2025-0144: timing side channel in decomposition. Fixed in 0.1.0-rc.3. |
| `fips204` 0.5.0 | Rust | yes | IntegrityChain | none |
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
| seed 20261208 | 3,000,000 × 4 implementations | running | running | running |

Mutations that left the input unchanged were excluded, for example writing zeros over the zero tail of the hint.

This is a deterministic mutation harness, not coverage-guided fuzzing. `cargo-fuzz` targets on
decoding and verification are still to do.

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

Android has not been measured yet.

## Sizes (FIPS 204)

| Param | NIST category | Public key | Signature |
|---|---|---|---|
| ML-DSA-44 | 2 | 1,312 B | 2,420 B |
| ML-DSA-65 | 3 | 1,952 B | 3,309 B |
| ML-DSA-87 | 5 | 2,592 B | 4,627 B |

An Sr25519 signature is 64 bytes. A hybrid transaction therefore grows by about 3.3 KB with ML-DSA-65.
Bandwidth, block fill and archive growth are the dominant costs, not CPU. They are measured in 11.3.

## Preliminary reading

**Not a decision.** 11.2 closes with an independent cryptographic and operational review.

- **`fips204`** is the leading runtime candidate:
  - all vectors pass;
  - no advisories;
  - the smallest runtime module;
  - ML-DSA-65 verifies in about 150 µs in Wasm, 4× faster than RustCrypto.
- **`libcrux-ml-dsa`** is the fastest implementation and partly formally verified. It is 3.3× larger in Wasm, and
  its 2026 verification advisories argue for keeping it as the second, independent implementation in
  differential tests rather than as the only verifier.
- **RustCrypto `ml-dsa`** is the most used crate. In runtime Wasm, however, its verification is 4× slower than `fips204`'s.
- **Parameter set:** ML-DSA-65 (category 3) is the working default, matching the architecture record. ML-DSA-44 saves
  about 0.9 KB per signature.

## Remaining 11.2 work

- `cargo-fuzz` targets for key, signature and extrinsic decoding.
- Android benchmarks, needed for the wallet.
- A decision record with an independent review of the chosen crate. That covers constant-time signing, the rejection
  loop, the zeroization of secrets and the maintainers' release process.
