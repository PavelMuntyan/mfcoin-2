# PQC v12: fips204 0.5.1 and the conditions for runtime 126 on Testnet 2

Response to the reviews of 2026-12-15 (package 11.3 v1.2 and the cryptographic review of 11.2 / 11.4).
Branches: `pqc-on-125-v12` (runtime, from `d2e8746`), `pqc-lab-v12` (lab and wallet module, from `931ffa9`),
mfcoin-wallet `pqc-wallet-v12` (from `fd4bf97`). The branches pinned for the earlier reviews are unchanged.

Results marked *pending* are filled in from the CI runs listed at the end.

## 1. fips204 0.5.0 → 0.5.1 (PQC-11.2-H01, K-01, K-07)

The maintainer released 0.5.1 on 2026-12-13 for GHSA-qm6h-6xvj-x26r (a 32-bit sum in the inverse NTT could
overflow on a crafted public key and signature: a panic with overflow checks on, otherwise a result that may
differ from FIPS 204; no such input is known) and GHSA-76g4-mq38-7mcv (branches on secret coefficients in signing
when built with `overflow-checks = true`). The API and the test vectors do not change.

| Place | Before | Now |
|---|---|---|
| `runtime/Cargo.toml`, `pallets/pqc-keys/Cargo.toml` | `=0.5.0` | `=0.5.1` |
| `Cargo.lock` (runtime) | 0.5.0, `a823e139…` | 0.5.1, checksum `2b675bfcea7ac5503b568793bca3738d270e360390be5627b3798e1b31ce17a9`; no other line changes |
| `pqc-lab` (lab, wasm-bench, wasm-verify, android-bench, ctgrind, fuzz, wasm-wallet) | `=0.5.0` | `=0.5.1` in every manifest and lockfile |

Source review of the crate diff (crates.io sources, 12 files, +399 / −124): `ntt.rs` reduces the inputs of the
inverse NTT; `helpers.rs` and `high_low.rs` replace comparisons on secret values with masks and wrapping
arithmetic; `ml_dsa.rs` uses wrapping additions in steps 20, 21 and 26 of signing and `center_mod` for private-key
serialization; `conversion.rs` and `lib.rs` lose small helpers. The dependency set is the same. These changes match
both advisories. A second person still has to compare the diff independently (K-06).

Checks on 0.5.1:

- `pallet-pqc-keys` tests: 28/28 (macOS arm64, release).
- NIST ACVP (ACVP-Server `c719d09`, vector files checked against their pinned SHA-256): fips204 0.5.1 sigGen 90/90 and sigVer 45/45 pass, keyGen 75 not exposed by this harness (keyGen is covered by the six 11.4 vectors and the differential run); the PQClean reference gives the same sigVer 45/45.
- Differential run against `libcrux-ml-dsa` and RustCrypto `ml-dsa`, 3,000,000 cases: *pending*.
- Runtime 126 build (run 49573086296, source `666c01d`): base 125 reproduced `0xf315c2ad…`; candidate **spec 126 / tx 2, 591,500 bytes, Blake2-256 `0xf7f92ca8cb4bc9e051099a617764ac60c1b35f460df01102a92122e608b8b51b`**, SHA-256 `85581adb4ebf911d8199bec3d1a78081a7b7796b9a9f0b6d9462d0356737f3ad` (recomputed locally from the artifact); no host import beyond 125; tests 40 + 37 + 14 pass; release constants: unbind 432,000, cooldown 100,800, SetCode delay 28,800 (`RELEASE_CONSTANTS_OK`); relayer SHA-256 `1d167ec6f6bb2263c81f98f53b4c66f4c633c39ca64174bdefae8003b7605372`.
- Devnet upgrade rehearsal 125 → 126 → 127 (run 49573086424): **46 PASS, 0 FAIL, `UPGRADE_OK`**: tx 2 → 3, finality continues, relayer works, Eve's deposit released, no PqcKeys storage or undecodable hold left.
- Weights, CI x86_64 (run 49573086052, AMD EPYC 9V74): `check_hybrid` 365.2 µs, `bind_pqc_key` 445.1, `rotate_pqc_key` 405.4. Scaled by the 9V74 factor 1.206 used in `weights.rs` they stay below the code weights (452 / 580 / 501.6 µs), but by only 2–3 % for `check_hybrid` and `rotate_pqc_key`, so the Node 1 reference measurement is repeated on 0.5.1 before the vote: *pending*.

## 2. Wallet module (PQC-11.2-M01, L01, L02)

`pqc-lab/wasm-wallet`:

- the `SK` buffer and both `sk.into_bytes()` calls are removed; the secret key exists only inside fips204's
  `PrivateKey`, which zeroizes on drop;
- `sign` refuses an all-zero `rnd` (a buffer the caller never filled) and zeroes `rnd` after every call;
- the pinned file is now the build in the `rust:1.88.0-bookworm` container (Linux x86_64), so anyone with Docker
  can reproduce it; `.github/workflows/pqc-wasm-wallet-repro.yml` makes two clean builds and compares them.
  New SHA-256 **`c96b067e14b44d64748020edea106202ca63bfc694efcd28f77de70d2e097da2`** (167,587 bytes; two clean builds equal, run 49572907857). mfcoin-wallet `pqc-wallet-v12` (`4c73d50`) ships and pins it; wallet tests 82 pass, the same 2 environment-only failures as on `fd4bf97` (tokens package, ZIP tool); a new test checks the zero-`rnd` refusal, the wipe of `rnd` and that no secret-key buffer is exported.

mfcoin-wallet `src/pqc/mldsa.ts`: `signAt` clears its `rnd` copy in `finally`. The wallet pins the new module hash.

## 3. Supply chain (PQC-11.2-L02)

`.github/workflows/cargo-audit.yml` runs `cargo audit` (0.23.0) on every `Cargo.lock` on each push that touches a
manifest or lockfile and every Monday, and keeps the JSON reports as an artifact. It is on both v12 branches.

First results (runs 49573086270 and 49572908147):

- `fips204` 0.5.1: no advisory. The wallet module, wasm-verify, wasm-bench, android-bench and ctgrind lockfiles:
  no vulnerability.
- `pqc-lab` and `pqc-lab/fuzz`: 2 advisories in `pqcrypto-mldsa` (PQClean), used only as the C reference in the
  lab; already listed in PQC-LAB.md.
- Root `Cargo.lock` (node and runtime): 108 advisories, almost all in crates of the node binary (wasmtime 35,
  hickory-proto 28, rustls-webpki 9, quinn-proto 8, rustls 4, zstd-safe 3, h2 2, …). Only five are in the runtime
  Wasm dependency tree (`cargo tree -p solochain-template-runtime --target wasm32-unknown-unknown`), and none
  reaches on-chain code: `curve25519-dalek` 4.1.3 RUSTSEC-2026-0620 is in the AVX-512 backend, which is not built on
  stable Rust or Wasm; `crypto-bigint` 0.5.5 RUSTSEC-2026-0387 concerns timing of secret operations, and the runtime
  signs nothing; `serde_json` 1.0.149 RUSTSEC-2026-0649/0650/0659 is used by the runtime only for the genesis
  config preset. The node advisories are inherited from the Substrate release used since runtime 117, are not
  related to PQC, and go into the next node release (planned with the difficulty change), with their own review.
  Until then the job stays red on purpose.

## 4. Conditions of the second reviewer before the vote

### 4.1 Clients

| Client | Status for runtime 126 on Testnet 2 |
|---|---|
| Chrome extension | 0.7.17+ registers `CheckPqcSignature`; the Chrome Web Store shows 0.7.20 (checked by the reviewer). Testnet 2 ZIP 0.7.20 on mf.life. |
| Android wallet | 0.7.17+ with the same release key; on-device check is ours, not the reviewer's. |
| Explorer, faucet, SDK 0.4.1 | Registration in place (readiness register). |
| **MF Life Report** | **Not applicable to Testnet 2.** Report 0.1.13 (`apps/report-android` in mf-life) reads only Main Net JSON endpoints of mf.life over HTTPS (`/api/mainnet/network-status`, `/api/community/founder-wallets`, `/api/mainnet-explorer/analytics`, `/api/mainnet/backup-status`, `/api/mainnet/founder-mining-share`, `/api/mainnet/mining-race`). It opens no RPC connection and decodes no extrinsics, so the extension does not reach it. §9 of the specification should say "the explorer decodes the new extension; Report reads server-side aggregates". |
| Operator scripts | Pinned to mf-life commit `862cb9899b53782c5803d5eb52b68d2c5cb4bde9`, `scripts/runtime122.mjs` SHA-256 `c36cb1145a380748722aea356f2f53ea70734d799c5af3505b30b1e6a24489c7` (unchanged on mf-life `main` since that commit). Paths `r126-testnet2` and `r127-testnet2` are refused on Main Net. |
| Governance signers | 2 of 3 (`test117-gov-01..03`) sign with `runtime122.mjs` at the pinned commit; the owner confirms both signers before scheduling. |

### 4.2 The hash of runtime 126

The candidate is rebuilt on fips204 0.5.1. The earlier candidate `f1dfff6a…` is withdrawn and will not be
proposed. New hash: Blake2-256 `0xf7f92ca8cb4bc9e051099a617764ac60c1b35f460df01102a92122e608b8b51b`. The closed-binding limit of the reviewer applies anyway: no bound keys or requests at
the upgrade, `BindingClosed = true` and zero bindings checked right after it, and no binding (including project
accounts) during this stage.

### 4.3 If Testnet 2 halts after 126

The normal rollback (127 through 2-of-3 and 28,800 blocks) needs block production. If blocks stop:

1. **Stop and notify.** The owner decides and announces the halt of the test; Claude runs the technical steps.
2. **Preserve state.** Stop the four Testnet 2 validators and the archive node; copy their databases and the
   last finalized block hash before any change.
3. **Recover without governance.** Restart the nodes with a `codeSubstitutes` entry in the Testnet 2 chain spec
   keyed by the number of the stuck block and holding the runtime 125 code (`f315c2ad…`), so blocks are produced again with the old
   logic; then schedule the regular upgrade to 127 through governance and remove the substitute once 127 is active.
4. **Fallback.** If the substitute does not restore block production, Testnet 2 is relaunched from a state export
   of the last finalized block before 126, and the incident is published.

Step 3 is rehearsed on a devnet before the vote (*pending*).

### 4.4 Rollback after hybrid accounts exist (K-02)

For Testnet 2 with closed binding there are no keys to lose. Before binding opens anywhere, the preferred fix for a
verifier bug becomes a runtime upgrade that replaces `verify()` and keeps the bindings (the reviewers suggest
`libcrux-ml-dsa` verify-only as a tested hot spare behind the same interface); 127 that clears the keys stays a last
resort that needs its own decision and user notice. This is a condition for step 2, not for step 1.

## 5. Documents

- PQC-KEYS-11.4 §9: the derivation runs `hkdf` inside the Wasm module, not WebCrypto `deriveBits` (L03). Changed
  on `pqc-lab-v12`.
- PQC-DECISION-11.2 §5 records 0.5.1 and the cargo audit job; the record stays **Proposed** until both reviewers
  accept the result of §1.

## 6. CI runs

*pending*
