# PQC runtime on Testnet 2: rollout checklist

Status: draft, 2026-12-14. Roadmap stage 11.5, first item. Nothing here is scheduled.

The PQC runtime (spec 126, `pqc-on-125`, specification 1.1) goes to public Testnet 2 only after the
independent re-review of the fixes says GO. This list is what must be true before the governance
proposal, so that the upgrade itself is the only new thing on the day.

## 1. Preconditions

| # | Item | State |
|---|---|---|
| 1 | Re-review of specification 1.1 and the fixes says GO | Waiting (package sent 2026-12-14) |
| 2 | Testnet 2 runs runtime 125 (the base of 126) | Scheduled: block 88,943, about 2026-12-15 19:00 UTC |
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
| Chrome wallet, Main Net and Testnet 2 builds | Registered since 0.7.17 (2026-12-14, ZIPs on /wallet; Chrome Web Store upload pending review). 0.7.16 and earlier fail on runtime 126 |
| Android wallet | Registered since 0.7.17 (signed with the same release key) |
| Testnet 2 faucet | Fixed and deployed on Node 1 (mf-life `242ff98`) |
| Explorer indexer and API, SDK `@mfcoin/mfc20`, mf-life operator scripts | Registered (`MFC_API_OPTIONS`); a test walks every client in `apps/`, `scripts/` and `packages/` |
| Upgrade script `scripts/runtime122.mjs` | Paths `r126-testnet2` (125 → 126) and `r127-testnet2` (126 → 127), refused on Main Net (mf-life `862cb98`) |
| Reward relayer | Testnet 2 has none. The Main Net relayer needs the PQC-aware build before any Main Net activation |
| Miners (node RPC `mfc_powWork` / `mfc_submitPowSeal`) | Not affected: no signed transactions |
| Third-party apps listed on community-infra (for example MFC Miner) | Tell their authors before Main Net activation, not needed for Testnet 2 |

## 3. Order on Testnet 2

1. Release the wallet with the registration (Main Net and Testnet 2 builds) and wait until most users have it.
2. Publish an alert with the date, what changes and what does not (Sr25519 accounts stay valid, PQC is opt-in).
3. Schedule 125 → 126 with 2-of-3 Testnet 2 governance (48-hour timelock), and schedule nothing else.
4. After execution: post-check (spec 126, finality, rewards RPC, `pqcKeys` constants 432,000 / 100,800).
5. Recovery drills: bind, hybrid transfer, rotate, request recovery with the classical key, cancel it with
   the PQC key, request again and let it run out (30 days), switch recovery off.
6. Wallet matrix: Chrome (Main Net and Testnet builds), Android; legacy and hybrid accounts.
7. Keep the rollback (126 → 127) built and rehearsed until the Testnet stage ends.

## 4. Not in scope here

Main Net activation (stage 11.6) needs its own governance decision, the PQC-aware relayer, an independent
security audit and a public migration guide.
