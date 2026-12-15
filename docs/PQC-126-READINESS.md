# Runtime 126 on Testnet 2 with binding closed: readiness

Status: 2026-12-15. Answers the conditions of the independent audit of specification 1.1 (verdict HOLD) for the
first step only: runtime 126 on public Testnet 2 **with `BindingClosed = true`**. Opening the binding is a later,
separate step with its own conditions (section 6). Nothing here is scheduled.

## 1. Pinned artifacts

| Artifact | Source | Hash | Built by |
|---|---|---|---|
| Runtime 125, the base (Testnet 2 executes it at block 88,943) | `pqc-on-125-v11` base, reproduced byte for byte | Blake2-256 `0xf315c2ad2b7c2b9ba5707929a4a0ce63be411a4a9b0860c3c13023924b7440ff`, 563,499 bytes | run 49435144771 |
| Runtime 126, the PQC candidate, spec 126 / tx 2 | `pqc-on-125-v11` `0cd56a3` | Blake2-256 `0xf1dfff6aa8cd0d2f7f9aa7f20998c44300225e34c3035ff6c5d98a73dbfa8604`, 592,452 bytes, 30 host imports, none new | run 49435144771 |
| Runtime 127, the rollback, spec 127 / tx 3 | `pqc-rehearsal-rollback-125` `574b3ae` | Blake2-256 `0xc3cbbddfe15aa26bdb910985575e1c36bc922ed2ff510a517e847aaeaeea3595`, 565,714 bytes | run 49359899962 |
| Reward relayer built with runtime 126 (Main Net only; Testnet 2 has no relayer) | `pqc-on-125-v11` `0cd56a3` | SHA-256 `524710b3ef665406af5bdabea02fa79d506474341fbde0830c43f2b88b8a6f85` | run 49435144771 |
| Benchmark node (weights on Node 1) | `pqc-on-125-v11` `0cd56a3` | SHA-256 `2bcaa67f0dee172bb0a307e58f3b8eda8562eb4bcea1f34fa534f8be8fa61078` | run 49435144769 |

The release delays are read from the built 126: `unbindDelay` 432,000 blocks (30 days), `unbindCooldown` 100,800
(7 days), and the 2-day `SetCode` delay (`RELEASE_CONSTANTS_OK`, run 49435144771).

## 2. Clients

Runtime 126 adds `CheckPqcSignature` (`Option<PqcSignature>`) to every signed transaction. The fixes after the
follow-up reviews (`0cd56a3`) change validation only: the extension list, the encoding and the transaction version
of 126 are the same as in the reviewed `2c2e71d`, so the client results of 2026-12-14 carry over.

| Client | Version | Result |
|---|---|---|
| Chrome wallet, Main Net and Testnet 2 builds | 0.7.17 (mfcoin-wallet `8893087` / `fe26925`), released 2026-12-14 on /wallet; Chrome Web Store pending | Registered. On a local devnet on 2026-12-14: 0.7.16 fails on 126 and passes on 125; 0.7.17 passes on both |
| Android wallet | 0.7.17, same release key | Registered, same code |
| Testnet 2 faucet | mf-life `242ff98` (2026-12-14), on Node 1 | Registered |
| Explorer indexer and API | mf-life `7c879d1` | Registered; marks hybrid transactions, 17 of 17 checks against the indexer on a devnet |
| SDK `@mfcoin/mfc20` | 0.4.1 | Registered (`MFC_API_OPTIONS`); hybrid signing 31 of 31 on a devnet |
| Operator scripts in mf-life `apps/`, `scripts/`, `packages/` | mf-life `main` | `tests/chain-options.test.js` walks every polkadot.js client and fails if one does not use `MFC_API_OPTIONS` |
| Upgrade script `scripts/runtime122.mjs` | mf-life `862cb98` | Paths `r126-testnet2` and `r127-testnet2`; refused on Main Net |
| Node examples `validator_rewards`, `reward_relayer` | `0cd56a3` | Use the MFC chain configuration with `CheckPqcSignature` (L03); the relayer runs through the whole rehearsal |
| Miners (`mfc_powWork` / `mfc_submitPowSeal`) | any | Not affected: no signed transactions |
| Wallets 0.7.16 and earlier | — | **Break on 126.** 126 is scheduled only after the Chrome Web Store shows 0.7.17 and an alert has been published |

## 3. Rehearsal

`pqc-devnet.yml` on `0cd56a3`: 125 → 126 → 127 through 2-of-3 governance with the relayer running, including the
check that the rollback's transaction version (3) is above the PQC runtime's (2). Result: 46 of 46 checks pass (run 49435145028).

## 4. Rollback plan

Triggers: a consensus or finality fault after 126, a wallet or client that cannot transact, or a finding in the
verifier.

1. **At once:** with binding closed there are no hybrid accounts except the project's own test accounts, so no user
   funds depend on the PQC path. If a test account shows a fault, governance keeps the binding closed and stops
   the drills.
2. **Rollback:** 2-of-3 Testnet 2 governance proposes runtime 127 (`scripts/runtime122.mjs r127-testnet2`, hash
   above). It executes after the 48-hour timelock.
3. **Migration:** `ClearPqcKeys<14>` releases every binding deposit and clears the `PqcKeys` prefix in the upgrade
   block. Before proposing, count the `PqcKeys` entries. The single-block limit is in section 5.
4. **Post-check:** spec 127 / tx 3; no `PqcKeys` in metadata or storage; free balance of every formerly bound test
   account raised by its deposit; finality and rewards normal; wallet 0.7.17 sends on 127.
5. **If 127 itself fails:** Testnet 2 is a test network: keep it on 126 with binding closed and rebuild. Nothing of
   this is on Main Net.

## 5. Rollback cleanup limit (M03)

`ClearPqcKeys` runs in one block. Its declared weight is `reads_writes(3a + k + 1, 3a + k)` for `a` bound accounts
and `k` keys under the pallet prefix, with RocksDB weights of 25 µs per read and 100 µs per write.

| Keys per bound account | Weight per account | Accounts within one block's 2 s |
|---|---|---|
| 1 (`PqcKeys` only) | 500 µs | about 4,000 |
| 3 (with `RecoveryDisabled` and `NextUnbindRequest` or `PendingUnbind`) | 750 µs | about 2,660 |

Rule: a rollback in one block is allowed while `a ≤ 2,000`. With binding closed on Testnet 2, `a` is the number of
the project's own test bindings. Before the binding opens to everyone, a multi-block cleanup or a cap on bindings is
required (section 6).

## 6. Before the binding opens (not for this step)

- M01/L01 remaining audit checks with tests; N1–N3 and feeless-in-pool checks;
- the M03 cleanup above the single-block limit;
- limits of notifications and of the pre-bind rights search in the wallet;
- the 11.2 cryptographic review and the key-derivation standard (11.4);
- recovery drills and the Chrome and Android wallet matrix (11.5).

## 7. Results on the candidate

| Check | Result |
|---|---|
| Base 125 reproduced, 126 built, release constants | Done, run 49435144771 |
| Weights (CI x86 max) | Done, run 49435144808 |
| `set_recovery_allowed` on Node 1 (reference machine), bench node above, `nice 19`, one core | 39.71 µs, 2 reads, 3 writes; code weight 40 µs, 2/3: no change |
| Rehearsal 125 → 126 → 127 with the relayer, 2-of-3 governance | 46 of 46, run 49435145028 |
| §8 block fill on the candidate, local dev node (M2 Pro), `pqc-devnet-fill.mjs`, 3,000 per phase | Hybrid remarks, 3,454 B: **1,000 per block, weight limit** (3,373 KiB, below the 3.75 MiB length limit), about 0.45 s to build; padded legacy, 3,451 B: 1,139 per block, length limit; archive growth 6.8 KB per hybrid transaction against 5.3 KB per padded legacy one |

With the reference-machine weights, weight now binds before length for hybrid transactions: 1,000 per block instead
of 1,138 by length. That matches the audit's estimate of about 1,017 by weight. Specification §8 must say so.
The small-legacy phase included 2,124 of 3,000: the fork-aware pool dropped part of a single-sender burst, the
known pool behaviour of §8, not related to PQC.
