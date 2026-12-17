# PQC v12: fips204 0.5.1 and the conditions for runtime 126 on Testnet 2

Response to the reviews of 2026-12-15 (package 11.3 v1.2 and the cryptographic review of 11.2 / 11.4).
Branches: `pqc-on-125-v12` (runtime, from `d2e8746`), `pqc-lab-v12` (lab and wallet module, from `931ffa9`),
mfcoin-wallet `pqc-wallet-v12` (from `fd4bf97`). The branches pinned for the earlier reviews are unchanged.

CI runs are listed in §6.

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
- Differential run (2026-12-15, `pqc-lab-v12` `323fbf4`, macOS arm64): fips204 0.5.1, `libcrux-ml-dsa`, RustCrypto `ml-dsa` and the PQClean reference, **9,000,000 mutated keys and signatures, 0 divergences, 0 panics** (3 M were required).
- Runtime 126 build (run 49573086296, source `666c01d`): base 125 reproduced `0xf315c2ad…`; candidate **spec 126 / tx 2, 591,500 bytes, Blake2-256 `0xf7f92ca8cb4bc9e051099a617764ac60c1b35f460df01102a92122e608b8b51b`**, SHA-256 `85581adb4ebf911d8199bec3d1a78081a7b7796b9a9f0b6d9462d0356737f3ad` (recomputed locally from the artifact); no host import beyond 125; tests 40 + 37 + 14 pass; release constants: unbind 432,000, cooldown 100,800, SetCode delay 28,800 (`RELEASE_CONSTANTS_OK`); relayer SHA-256 `1d167ec6f6bb2263c81f98f53b4c66f4c633c39ca64174bdefae8003b7605372`.
- Devnet upgrade rehearsal 125 → 126 → 127 (run 49573086424): **46 PASS, 0 FAIL, `UPGRADE_OK`**: tx 2 → 3, finality continues, relayer works, Eve's deposit released, no PqcKeys storage or undecodable hold left.
- Weights, CI x86_64 (run 49573086052, AMD EPYC 9V74): `check_hybrid` 365.2 µs, `bind_pqc_key` 445.1, `rotate_pqc_key` 405.4. Scaled by the 9V74 factor 1.206 used in `weights.rs` they stay below the code weights (452 / 580 / 501.6 µs), but by only 2–3 % for `check_hybrid` and `rotate_pqc_key`, so the Node 1 reference measurement was repeated on 0.5.1 (§1.1).

### 1.1 Weights on the reference machine (Node 1) and the new candidate

Node 1 (Intel Xeon E3-1240 v3, Main Net validator V1), CI bench binary from `666c01d` (run 49627016257, SHA-256
`e83aab1c20aeedff31bdc890618d121b7e1cf08fc8b3895f206a609872338a5a`), same settings as before: `nice 19`,
`ionice -c3`, one core (`taskset -c 7`), 50 steps, 20 repeats, compiled Wasm. Three runs on 2026-12-15 (µs):

| Call | Code weight (`666c01d`) | Run 1 | Run 2 | Run 3 | Earlier Node 1 (12-14 / 12-15 on 0.5.0) | New weight |
|---|---|---|---|---|---|---|
| `check_hybrid` | 452.0 | **483.5** | **454.8** | **455.4** | 452.0 / **455.9** | 531.9 |
| `bind_pqc_key` | 580.0 | 554.7 | 556.2 | 573.1 | 579.9 / 550.9 | 638.0 |
| `rotate_pqc_key` | 501.6 | **516.9** | **545.0** | **511.3** | 501.6 / **507.1** | 599.5 |
| `unbind_pqc_key` | 95.9 | **99.24** | **97.07** | **97.06** | 95.84 / **100.2** | 110.3 |
| `finish_unbind` | 115.5 | 93.84 | 91.52 | 92.87 | 115.5 / 95.63 | 127.1 |
| `request_unbind` | 34.5 | **35.03** | **34.63** | **34.64** | 34.48 / **36.1** | 39.8 |
| `cancel_unbind` | 29.0 | **29.64** | 28.66 | 28.93 | 28.95 / **30.46** | 33.6 |
| `set_recovery_allowed` | 40.0 | 39.69 | 38.26 | 38.23 | 35.16 / 39.71 | 43.7 |
| `set_binding_closed` | 18.8 | **19.4** | 18.52 | 18.11 | 18.77 / **18.97** | 21.4 |
| `check_legacy` | 5.6 | **6.6** | **6.603** | **6.744** | 5.574 / **7.021** | 7.8 |

Bold: above the code weight. Seven of ten calls exceeded their weight in at least one run: `rotate_pqc_key` by
8.65 %, `check_hybrid` by 6.97 %, and `check_legacy` by 20.43 % in the three 0.5.1 runs and 25.38 % over all five
(1.4 µs; corrected 2026-12-16 after the review, the first text said "up to 9 %"). The 0.5.0 run of the same day already exceeded six of them, and
the 0.5.1 median of `check_hybrid` (455.4) equals the 0.5.0 values, so this is the run-to-run spread of a live
validator, not a 0.5.1 slowdown. Taking a single run as the weight (as `931ffa9` did) leaves no margin for it.

Fix (`6f8f128`, `pallets/pqc-keys/src/weights.rs` only): each weight = the largest of the five Node 1 runs + 10 %,
rounded up to 0.1 µs. Effects: a hybrid transaction is about 80 µs heavier, so its fee rises accordingly (the
11.5 fee decision should use the new weight) and a block holds 949 hybrid reference transactions instead of the
1,000 measured in the readiness §8, 5.1 % fewer (`TransactionPaymentApi_query_info` on the candidate, review of
2026-12-16; the first text estimated 15 %); the fee of the reference hybrid transaction rises by 0.000000799 MFC,
about 0.0023 %; `check_legacy` adds 2.2 µs to every transaction. Storage counts and proof
sizes are unchanged. Because the weights are in the runtime, the candidate hash changes (§4.2).

New candidate from `6f8f128` (CI run 49643778612): **spec 126 / tx 2, 591,515 bytes, Blake2-256
`0xa06495beda528cde75b5a88f2b2bea962fb96cf5152c870fee5dd9e88cc4fb2b`**, SHA-256
`019d66cb59d2cbf712a23c7fbb1f84ba43b9c2bb36400b0c2a47905c18443453` (both recomputed locally from the artifact); base
125 reproduced `0xf315c2ad…`; every host function it imports is already used by 125; tests 40 + 37 + 14 pass;
`RELEASE_CONSTANTS_OK`; relayer unchanged (`1d167ec6…5372`). Devnet rehearsal 125 → 126 → 127 on this source (run
49643778875): **46 PASS, 0 FAIL, `UPGRADE_OK`**. CI weights on the same source (run 49643778974, AMD EPYC 9V74):
`check_hybrid` 362.0 µs, `bind_pqc_key` 450.9, `rotate_pqc_key` 406.7, all well below the new weights.

The candidate `0xf7f92ca8…` of §1 (built from `666c01d`, before this fix) is superseded and will not be proposed.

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
proposed. Its first rebuild `0xf7f92ca8…` is superseded by the weight fix of §1.1; the hash to confirm is Blake2-256 `0xa06495beda528cde75b5a88f2b2bea962fb96cf5152c870fee5dd9e88cc4fb2b` (source `6f8f128`). The closed-binding limit of the reviewer applies anyway: no bound keys or requests at
the upgrade, `BindingClosed = true` and zero bindings checked right after it, and no binding (including project
accounts) during this stage.

### 4.3 If Testnet 2 halts after 126

The normal rollback (127 through 2-of-3 and 28,800 blocks) needs block production. If blocks stop:

1. **Stop and notify.** The owner decides and announces the halt of the test; Claude runs the technical steps.
2. **Preserve state.** Stop the four Testnet 2 validators and the archive node; copy their databases and the
   last finalized block hash before any change.
3. **Recover without governance.** Restart the nodes with a `codeSubstitutes` entry in the Testnet 2 chain spec,
   keyed by **K = the highest best block over all Testnet 2 nodes at the halt**. sc-service executes a block with
   the code chosen for its *parent's* state (`Client::execute_block` at the parent hash) and the substitute matches
   when that state's number is ≥ K. So blocks up to K stay on 126, and block K + 1, the first block after the
   halt, is built and imported with the substitute: the recovery does not need 126 to produce another block.
   *Correction of 2026-12-16 (review): the earlier text keyed at best + 1, which leaves block best + 1 to 126 and
   does not recover a chain where 126 can no longer produce it.* PoW forks at the tip can leave the nodes at
   different heights; any canonical block above K that was executed by 126 would make a syncing node with the
   substitute diverge. Before the restart, check that no node holds a block above K,
   holding an **emergency runtime: the runtime 125 code rebuilt with
   `spec_version` 126**. Substrate applies a substitute only while the on-chain `spec_version` equals the
   substitute's own (sc-service 0.56 `WasmSubstitutes` is keyed by spec version), so the plain 125 artifact
   (`f315c2ad…`, spec 125) would be ignored while 126 is on chain. *Correction of 2026-12-16: the first version
   of this section named the plain 125 code.* Blocks are then produced with the old logic; governance
   schedules the regular upgrade to 127, after which the substitute no longer matches. Rules learned in the
   rehearsal of 2026-12-16:
   - *Key.* Every block up to K was executed by the on-chain 126 code; a node that syncs later replays those with
     126 and the rest with the substitute. Keying at the last finalized block while later blocks were
     already built by 126 makes every such node stop at the first of them (state root mismatch).
   - *Poison block on one node* (reviewer's note, final verification 2026-12-16). If the halt is caused by a
     non-finalized block B that only one node has (for example a block the others reject), that node is first
     reverted, after the database copy of step 2, to the highest valid block H the nodes share (at least the last
     finalized block) with the node's `revert` subcommand, and K = H. B must not count as the "highest best"
     block, otherwise the substituted range would start after a block the other nodes never execute.
   - *The substitute stays in the published Testnet 2 spec for good.* A node without it cannot pass the
     substituted range. It may be dropped only locally, on nodes that already passed it.
   - *Signing clients reconnect.* The substitute reports spec 126 but the transaction_version of 125 (1, while
     126 has 2). A client that read the version before the key keeps signing with 2 and gets "bad signature",
     because spec_version did not change. The relayer, the faucet, operator scripts and wallets are restarted or
     reconnected right after the substitute takes over, and again after 127.
   - *Metadata caches.* Explorers, indexers and wallets usually cache metadata by spec_version. Two runtimes now
     share spec 126, so the cached 126 metadata must be dropped when the substitute takes over (restart the
     explorer indexer and API; blocks of the substituted range are decoded with the substitute's metadata, read at
     those blocks). After 127 nothing extra is needed: spec_version is new.
4. **Fallback.** If the substitute does not restore block production, Testnet 2 is relaunched from a state export
   of the last finalized block before 126, and the incident is published.

Before the vote, the emergency runtime is built reproducibly from the 125 source with only `spec_version`
changed, its hash is published, and it is placed on the Testnet 2 nodes together with a script that writes the
chain spec with the substitute once the key block is known, so step 3 takes minutes.

**Emergency runtime (CI run 49765763428, workflow `build-emergency-126.yml`):** 3be879c with only
`spec_version: 125` → `126` (checked by the job), no devnet features, Rust 1.88.0, build path
`/home/runner/work/mf-life/mf-life`. The same job reproduces runtime 125 (`0xf315c2ad…`) first.
563,492 bytes, Blake2-256 `0x02c3fbb27357732f65f57efbbb5313713c1c325e0d7e605d0037ecf6c4595634`,
SHA-256 `6f42c4b6623006f2cde786591c41064ac9d4422e2e5c5f6c325c2a16879d418a`, spec_version 126 read from the Wasm.
Reproduced byte for byte outside GitHub by the second reviewer on 2026-12-16 (own Linux server, Ubuntu 24.04,
Rust 1.88.0, `CARGO_HOME=/home/runner/.cargo`, `RUSTUP_HOME=/home/runner/.rustup`), together with runtime 125
(`0xf315c2ad…`) and the 126 candidate (`0xa06495be…` from `6f8f128`).

**Staged on the Testnet 2 nodes (2026-12-16, not in use):** `/opt/mfcoin-testnet2/emergency-126/` on Nodes 1–4
(`/opt/t2/emergency-126/` on the GPU miner) holds the Wasm above, `README.txt` and `make-substitute-spec.py KEY [SPEC]`.
The script and README are published byte for byte as `scripts/make-substitute-spec.py`
(first version SHA-256 `d5fa9932…12f0`; after the key correction of 2026-12-16 only its usage text changed,
then KEY ≥ 1 enforced (a typo guard suggested by the second reviewer), SHA-256
`cfa3528bd9b17a13beb46514c83fe6f2b05222703958b997f15266592d657395`; the copies staged on the nodes are replaced with it) and `scripts/emergency-126-README.txt`.
The script refuses a Wasm whose SHA-256 or Blake2-256 differs from the published values, a spec whose id is not
`mfcoin2-testnet-2` and a spec that already has `codeSubstitutes`; it writes `<spec>.substitute-KEY.json` and prints
its SHA-256. A trial run with KEY 999999 on a copy of the spec gave the same output hash on all five machines.

**Rehearsal after the key correction (CI run 49878829653, source `c859e14`): 27/27, `HALT_RECOVERY_OK`.** The
nodes stopped at different heights (B at #92, A at #94); key #94 = the highest best. The runtime version read at
state #93 is 126 (tx 2) and at state #94 the substitute (tx 1), so block #95, the first block after the halt, was
built and imported with the substitute, independent of whether 126 could have produced it. B imported A's
remaining 126 blocks and followed; finality resumed; a fresh node with the substitute spec synced from genesis to
the same hashes (#99 inside the substituted range, target #215); a fresh node without it stopped at #94.

**Rehearsal of 2026-12-16 (CI run 49793089458, source `597925f`): 24/24, `HALT_RECOVERY_OK`.** As below, plus:
substitute keyed at halt best + 1 (#93; superseded: the key is now the highest best itself, see below); the plain-125 negative check on a throwaway copy; node B must follow;
a client connected before the key gets "bad signature" (transaction_version 2), after reconnecting it uses 1 and
a transfer goes through; no PqcKeys storage after 127 on this path; a fresh node with the substitute spec syncs
from genesis to the same block hashes (inside the substituted range too) and runs 127; a fresh node without it
stops at #93, the first substituted block. Run 49765763337 (keyed at the last finalized block) found the key
rule: 19/23.

**First rehearsal (CI run 49713436894, `scripts/pqc-devnet-halt.mjs`, source `pqc-on-125-v12` `3d82b4f`):
20/20 checks, `HALT_RECOVERY_OK`.** Two nodes on a dev chain (devnet-fast-governance): governance upgrade 125 → 126;
both nodes stopped at best #90, finalized #88, and their databases copied; a substitute with the plain 125 code
is ignored (the chain stays on 126 with the PqcKeys pallet); with the 125-as-126 substitute keyed at #88 the
same genesis restarts, blocks and finality continue (best #101, finalized #99 on both nodes), the executed
runtime has no PqcKeys pallet while the on-chain `:code` is still 126, and a legacy transfer goes through;
governance upgrade to 127 from the substitute (executed at #184), both nodes on 127 with the on-chain code
of 127; restart without the substitute, the chain continues on 127 (finalized #200).

### 4.4 Rollback after hybrid accounts exist (K-02)

For Testnet 2 with closed binding there are no keys to lose. Before binding opens anywhere, the preferred fix for a
verifier bug becomes a runtime upgrade that replaces `verify()` and keeps the bindings (the reviewers suggest
`libcrux-ml-dsa` verify-only as a tested hot spare behind the same interface); 127 that clears the keys stays a last
resort that needs its own decision and user notice. This is a condition for step 2, not for step 1.

### 4.5 Owner decisions of 2026-12-17

- **Fee (11.5): full tariff, no discount.** A hybrid transaction pays the full length fee for its post-quantum
  signature and the new weight; both reviews found no reason for a discount (the weight change adds about
  0.0023 % to the reference hybrid fee). This settles the item the delta package README still listed as pending.
- **Signers:** the owner provides two of the three governance signers; their availability is checked before the
  Testnet 2 vote is scheduled (pending).

## 5. Documents

- PQC-KEYS-11.4 §9: the derivation runs `hkdf` inside the Wasm module, not WebCrypto `deriveBits` (L03). Changed
  on `pqc-lab-v12`.
- PQC-DECISION-11.2 §5 records 0.5.1 and the cargo audit job; the record stays **Proposed** until both reviewers
  accept the result of §1.

## 6. CI runs

| Run | Workflow | Source | Result |
|---|---|---|---|
| 49573086296 | Build runtime 126 | `666c01d` | success, `0xf7f92ca8…` (superseded) |
| 49573086424 | Devnet upgrade rehearsal | `666c01d` | 46 PASS, `UPGRADE_OK` |
| 49573086052 | Weights (EPYC 9V74) | `666c01d` | success |
| 49627016257 | Benchmark binary (Ubuntu 22.04) | `666c01d` | success, sha256 `e83aab1c…1804`, run on Node 1 (§1.1) |
| 49643778612 | Build runtime 126 | `6f8f128` | success, **`0xa06495be…fb2b`** |
| 49643778875 | Devnet upgrade rehearsal | `6f8f128` | 46 PASS, `UPGRADE_OK` |
| 49643778974 | Weights (EPYC 9V74) | `6f8f128` | success |
| 49573086270 | cargo audit (runtime branch) | `666c01d` | red by design, triage §3 |
| 49572907857 | Wallet module repro (lab) | `pqc-lab-v12` | two Linux builds equal, `c96b067e…` |
| 49713436894 | Halt recovery rehearsal (codeSubstitutes) | `pqc-on-125-v12` | 20/20, `HALT_RECOVERY_OK` (§4.3) |
| 49572908147 | cargo audit (lab) | `pqc-lab-v12` | red by design (PQClean only), §3 |

Testnet 2 is on runtime 125 since block 88,947 (2026-12-15 21:22 UTC, post-check `TESTNET2_R125_DONE`), the base this
candidate upgrades from.
