# PQC runtime on Testnet 2: rollout checklist

Status, 2026-12-30: the candidate this list was written for (runtime 126, 2026-12-14) is **withdrawn and will not be
proposed**. The PQC code moved to a newer runtime with `fips204` 0.5.2, and that candidate is in review. No PQC runtime
runs on a public network, and no date is set. Roadmap stage 11.5.

Current order:

1. Before the proposal: an independent rebuild of the new candidate outside GitHub, the review of its changes, and a
   measurement of full blocks on the reference machine.
2. Step 1 on Testnet 2: the PQC runtime with key binding closed. Binding is never opened on this runtime.
3. Step 2 on Testnet 2: a later runtime opens binding, after another review. It must keep bound keys through a rollback.
   The recovery drills and the wallet matrix belong to this step.
4. Main Net follows in the same two steps, each by its own governance decision.

Sections 1 to 3 below are the list of 2026-12-14, kept for the record. Notes marked "Update" are newer.

## 1. Preconditions of the withdrawn candidate

| # | Item | State |
|---|---|---|
| 1 | Re-review of specification 1.1 and the fixes says GO | Waiting (package sent 2026-12-14) |
| 2 | Testnet 2 runs runtime 125 (the base of 126) | Done: block 88,947, 2026-12-15 |
| 3 | Runtime 126 built in public CI from the reviewed commit, base 125 reproduced byte for byte, no new host functions, release delays read from the artifact | Done for `2c2e71d`: Blake2-256 `0x79ca5c672b5254fce4c3acf4e67016e1333d429acaeb1ffc1232e6107ee35fd9` (run 49331925190). Rebuild if review fixes change the code |
| 4 | Rollback runtime 127 (`pqc-rehearsal-rollback-125`: runtime 125 code as spec 127 + `ClearPqcKeys`) built in public CI the same way | Done for `574b3ae` (run 49359899962, workflow on branch `pqc-gaps`): 125 reproduced; 127 = 565,714 bytes, Blake2-256 `0xc3cbbddfe15aa26bdb910985575e1c36bc922ed2ff510a517e847aaeaeea3595`; spec 127, tx 3, no `PqcKeys` in metadata; no new host imports; 9 runtime tests |
| 5 | Upgrade and rollback rehearsed on a fork of Testnet 2 state taken after runtime 125 | To do after item 2 |
| 6 | Weights from the reference validator machine (Node 1) | Done (`2c2e71d`) |

## 2. Clients that must understand the new transaction extension

`CheckPqcSignature` adds `Option<PqcSignature>` to every signed transaction. A client that does not
register it builds transactions the runtime cannot decode (`1002`, wasm trap). Checked on a local
devnet on 2026-12-14: the released wallet settings fail on runtime 126 and pass on 125; with the
registration they pass on both.

| Client | State |
|---|---|
| Chrome wallet, Main Net and Testnet 2 builds | Registered since 0.7.17 (2026-12-14). 0.7.16 and earlier fail on runtime 126 |
| Android wallet | Registered since 0.7.17 (signed with the same release key) |
| Testnet 2 faucet | Fixed and deployed on Node 1 (mf-life `242ff98`) |
| Explorer indexer and API, SDK `@mfcoin/mfc20`, mf-life operator scripts | Registered (`MFC_API_OPTIONS`); a test walks every client in `apps/`, `scripts/` and `packages/` |
| Upgrade script `scripts/runtime122.mjs` | Paths `r126-testnet2` (125 → 126) and `r127-testnet2` (126 → 127), refused on Main Net (mf-life `862cb98`) |
| Reward relayer | Update: a build that understands the new format runs on Testnet 2 since 2026-12-26 and on Main Net since 2026-12-28 |
| Miners (node RPC `mfc_powWork` / `mfc_submitPowSeal`) | Not affected: no signed transactions |
| Third-party apps listed on community-infra (for example MFC Miner) | Tell their authors before Main Net activation, not needed for Testnet 2 |

## 3. Order on Testnet 2, as planned on 2026-12-14

Update: the current order is at the top. Items 5 and 6 need open binding, so they belong to step 2.

1. Release the wallet with the registration (Main Net and Testnet 2 builds) and wait until most users have it.
2. Publish an alert with the date, what changes and what does not (Sr25519 accounts stay valid, PQC is opt-in).
3. Schedule 125 → 126 with 2-of-3 Testnet 2 governance (48-hour timelock), and schedule nothing else.
4. After execution: post-check (spec 126, finality, rewards RPC, `pqcKeys` constants 432,000 / 100,800).
5. Recovery drills: bind, hybrid transfer, rotate, request recovery with the classical key, cancel it with
   the PQC key, request again and let it run out (30 days), switch recovery off.
6. Wallet matrix: Chrome (Main Net and Testnet builds), Android; legacy and hybrid accounts.
7. Keep the rollback (126 → 127) built and rehearsed until the Testnet stage ends.

## 4. Not in scope here

Main Net activation (stage 11.6) needs its own governance decision and a public migration guide. An independent security
audit must be finished before key binding opens on Main Net.
