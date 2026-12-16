# Decision record 11.2: ML-DSA implementation for the runtime

- Status: **Accepted**, 2026-12-16 (proposed 2026-12-08). The independent cryptographic review of section 6 accepted
  the record in its final verification of the v12 delta (`fips204` 0.5.1, runtime 126 candidate `0xa06495be…`); the
  second reviewer independently checked the 0.5.0 → 0.5.1 diff (K-06).
- Evidence: [PQC-LAB.md](PQC-LAB.md) and the code in [`pqc-lab/`](../pqc-lab).
- Context: [PQC-ROADMAP.md](PQC-ROADMAP.md), stage 11.2 "choose and test the cryptographic library".

## 1. Decision

1. **Parameter set:** ML-DSA-65 (FIPS 204, NIST category 3) for user transactions.
   - Public key: 1,952 bytes.
   - Signature: 3,309 bytes.
   - ML-DSA-44 is the fallback only if block-space measurements in 11.3 make 65 unaffordable.
   - SLH-DSA for cold governance keys stays a separate decision.
2. **Runtime verifier:** `fips204` 0.5.1, pinned with `=` (0.5.0 until 2026-12-15; see the update note in section 5).
   - Use the verify-only, `no_std`, `default-features = false` build.
   - Verification uses the external pure ML-DSA interface with a non-empty, chain-specific context string. The exact
     domain separation is specified in 11.3.
3. **Second implementation:** `libcrux-ml-dsa` stays outside the runtime. It is the independent implementation in:
   - differential tests;
   - fuzzing;
   - an off-chain checker that replays blocks. The checker is optional and is decided before the public Testnet stage, 11.5.
4. **Signing in wallets:** not decided here. Wallet signing is a separate decision in stage 11.4 (wallet), after the Android measurements.
   It must produce signatures that the runtime verifier accepts; the differential harness already checks that for all
   three Rust crates.
5. **Rejected for the runtime:**
   - RustCrypto `ml-dsa` 0.1.2: in runtime Wasm, verification is 4× slower than `fips204`. Kept in the differential
     harness.
   - PQClean (`pqcrypto-mldsa`): C, no `no_std` Wasm, unmaintained, three unpatched advisories. Kept only as a desktop
     C reference.

## 2. Why `fips204`

| Criterion | `fips204` 0.5.1 | `libcrux-ml-dsa` 0.0.12 | RustCrypto `ml-dsa` 0.1.2 |
|---|---|---|---|
| NIST ACVP keyGen/sigGen/sigVer | 75/90/45 of 75/90/45 | same | same |
| Same results in `wasm32` | yes | yes | yes |
| Differential runs: 3.3 M cases, coverage-guided fuzzing | 0 divergences, 0 panics | same | same |
| ML-DSA-65 verify, runtime-like Wasm | 147.5 µs | 106.3 µs | 621.8 µs |
| Verify-only runtime module | 51,319 B | 169,590 B | 46,172 B |
| `unsafe` code | none, `deny(unsafe_code)` | yes, in the AVX2 paths | none |
| RustSec advisories | 2, fixed in 0.5.1 | 4, all fixed; 2 of them were verification bugs | 1, fixed |
| Wipes secrets | yes: `ZeroizeOnDrop` on keys, plus intermediates | no `zeroize` in the crate | only with the opt-in `zeroize` feature, off by default |

Historical comparison of 2026-12-08: speed, module size and the fuzzing figures were measured on 0.5.0 and are kept
as they were; only the version and the advisory count of `fips204` are current. On 0.5.1 the NIST vectors, nine
million differential cases and the runtime weights were measured again (mfcoin-2 docs/PQC-V12-FIPS204.md,
`pqc-on-125-v12`).

`fips204` is the only candidate that is fast in Wasm, small and free of `unsafe`; its two advisories are fixed in the
pinned 0.5.1 (section 5). Its
weakness is its maintainer base: one main author. That is the main item for the independent review.

`libcrux` is faster and partly formally verified. Two of its 2026 advisories, however, were verification bugs: a
panic on crafted hints, and a wrong norm check. For a chain, a panicking verifier is a denial of service, and an
accepting verifier is a consensus split. Its 3.3× larger module also costs every node on every runtime upgrade. It is
most useful exactly as the second, independent implementation.

## 3. Runtime cost and limits

Weights come from benchmarks on the reference hardware, not from these numbers. These numbers bound them:
- ML-DSA-65 verification takes about 150 µs in Wasm under Cranelift.
- That is several times an Sr25519 check. The exact ratio comes from the 11.3 benchmarks on the same machine.
- Its size grows by about 3.3 KB. Bandwidth, block fill and archive growth dominate, not CPU. 11.3 must set:
  - the length fee;
  - a per-block limit on PQC signature bytes.

## 4. Side channels

- **Verification** uses only public data. It does not need constant-time code. It must not panic on any input, and it
  must reject every malformed encoding. The fuzzing results cover that.
- **Signing** happens in wallets, not in the runtime.
  - `fips204` states that key generation and signing do not branch on secret data within one rejection-loop attempt.
  - The number of attempts varies, which FIPS 204 permits.
- The lab's black-box timing test cannot settle constant time. Its verification control shows that key-to-key timing
  differences come from public key material.
- The per-function ctgrind analysis, in PQC-LAB.md, marks the secret key parts and the signing randomness for Valgrind.
  In `fips204` it found only four expected kinds of secret-dependent site:
  - key-validity checks;
  - SampleInBall on c̃;
  - the rejection decision;
  - encoding of the published signature.
- The disassembly scan found no hardware division on secret data.
- Open item for the reviewer: SampleInBall timing on the c̃ of *rejected* attempts, which are never published.

## 5. Supply chain

- Pin exact versions (`=0.5.1`) and commit `Cargo.lock`.
- Update note 2026-12-15: 0.5.1 fixes GHSA-qm6h-6xvj-x26r (possible 32-bit overflow in the inverse NTT during
  verification) and GHSA-76g4-mq38-7mcv (secret-dependent branches in signing with overflow checks on). The
  "no advisory history" statement of 2026-12-12 no longer holds. Both reviews of 2026-12-15 require the bump before
  binding opens; the procedure below was rerun on 0.5.1 (mfcoin-2 docs/PQC-V12-FIPS204.md on `pqc-on-125-v12`).
- Vendor or checksum-pin the crate source in the runtime build. Reproducible builds (stage 11.1) then cover it.
- Run `cargo audit` in CI against every lockfile on push and weekly (`.github/workflows/cargo-audit.yml`, added 2026-12-15 after the review found no such job, PQC-11.2-L02).
- Any version bump requires:
  - the full ACVP run;
  - at least 3 M differential cases against `libcrux` and RustCrypto;
  - a check that the Wasm module hash changes only as expected.

## 6. Conditions for "Accepted"

The record moves to **Accepted** only after all of these:

1. An independent cryptographic review of `fips204` 0.5.1 (0.5.0 plus the reviewed 0.5.0 → 0.5.1 diff):
   - the verification path: decoding, norm checks and hint checks;
   - the zeroization;
   - the constant-time analysis of signing: the ctgrind results in PQC-LAB.md and SampleInBall on rejected attempts;
   - the maintainer's release and signing process.
2. An operational review by someone outside the core team:
   - the pinning;
   - the update procedure in section 5;
   - the incident response if an advisory is published against the pinned version.
3. The 11.3 measurements confirm that ML-DSA-65 fits the block-space and fee model.
4. A written fallback: what the chain does if a verification bug is found after hybrid accounts exist.
   - Example: pause new bindings through governance, while existing Sr25519 signatures keep working.

## 7. Consequences

- 11.3 specifies `bind_pqc_key`, storage, hybrid verification, the signature format, fees and limits for ML-DSA-65
  with `fips204`.
- The prototype pallet in 11.3 uses `fips204` behind a small internal trait, so the verifier can be swapped if the
  review fails.
- The differential harness and fuzz targets in `pqc-lab/` stay in CI for every future version change.
