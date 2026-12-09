# Public Testnet 2: plan (draft)

- Status: **draft for the owner's decision, 2026-12-09. Nothing is deployed.**
- Serves: the public Testnet gate of [RELEASE-PROCESS.md](RELEASE-PROCESS.md) (stage 11.1) and the hybrid-account
  Testnet of the [PQC roadmap](PQC-ROADMAP.md) (stage 11.5).

## 1. Why a new Testnet

Testnet 115 cannot pass the gate any more:
- its 2-of-3 governance keys were deleted on 2026-11-28 with no backup, and runtime 117 has no sudo, so it can never
  change its runtime again;
- all four of its validators run on one machine (Node 2), so it shows nothing about finality across hosts;
- Node 2's disk is 90 % full (95 GB free on 2026-12-09); Testnet 115 takes about 47 GB there.

The gate needs a network that upgrades its runtime exactly as Main Net will, keeps finalizing for 24 hours with at
least one independent node, and rehearses the rollback proposal. Runtime 122 is the first change waiting for it; the
PQC runtime comes after.

## 2. Goals and non-goals

Goals:
- the same code, toolchain and upgrade mechanism as Main Net, at every step;
- governance keys the owner holds, with tested backups;
- validators on separate hosts, like Main Net, plus at least one node run by someone outside the team;
- a home for candidate validators: the admission rule asks for 14 days on a Testnet first;
- later, public hybrid (post-quantum) accounts and the full wallet matrix (11.5).

Non-goals:
- Testnet coins have no value and are never exchanged for Main Net coins;
- no Main Net key, account or GRANDPA authority is ever reused here.

## 3. Chain design

| Item | Proposal |
|---|---|
| Name | MFCoin Testnet 2 |
| Genesis runtime | 117, the Main Net runtime (Blake2-256 `0xb7f166eb…`, [REPRODUCIBLE-BUILDS.md](REPRODUCIBLE-BUILDS.md)), so the first upgrade is the real 117 → 122 path |
| Node binary | the Main Net release binary `a5f92698…` from `releases/mainnet.json`, then each new release in the Main Net order |
| Chain spec | `id`, `protocolId` and network ID of its own; genesis built with `export-chain-spec` from a reviewed config, published with its SHA-256 |
| Addresses | its own HRP (proposal `t2mfcx`), so a Testnet address cannot be pasted into a Main Net wallet or the other way round |
| PoW | the Main Net algorithm and retargeting, lower initial difficulty; open to public miners |
| GRANDPA | 4 validators, one per host (section 4) |
| Governance | 2-of-3 multisig, the same pallet and delays as Main Net |
| Rewards, relayer, Explorer, API | the Main Net software, with the Testnet manifest; Explorer under a separate path |
| Release manifest | `releases/testnet2.json`, checked by `check-release-manifest.mjs`; preflight on every validator from day one |

## 4. Hosts

| Role | Host | Note |
|---|---|---|
| Validator T1 | Node 3 (Scaleway) | next to Main Net validator 3, separate user, ports and data directory |
| Validator T2 | Node 4 (Vultr New York) | next to Main Net validator 2, same separation |
| Validator T3 | Node 2 (office) | only after Testnet 115 is retired or moved, because of disk space |
| Validator T4 | an independent operator | the gate's independent node; a candidate validator can take it |
| Archive node, Explorer indexer, relayer | Node 2 or Avena | Avena already serves the Testnet 115 API |
| Boot nodes | Nodes 3 and 4 | |

A Testnet process must never share a keystore or a base path with a Main Net process, and must run with lower CPU
priority (`Nice=10`) so Main Net validators keep theirs. Expected load from Testnet 115: about 1.8 GB of memory and 1
CPU per validator, 6 to 15 GB of disk per node after 200,000 blocks.

## 5. Governance keys

The loss on Testnet 115 sets the rules:
1. The owner generates the three signer keys offline. They are never placed on a server, in CI secrets or in a
   repository.
2. Each key has two encrypted backups in two different places, and the owner keeps the passwords apart from them.
3. Before launch, a restore drill: the owner signs a remark from each restored backup on a throwaway chain.
4. Execution stays permissionless: a separate executor account with no governance power submits `execute`.
5. No cleanup job may touch a directory that holds key material; scripts get an explicit allow list.

## 6. Launch

1. Build the genesis spec from a reviewed config; publish the spec SHA-256 and the genesis hash.
2. Start the boot nodes and validators T1 and T2, then T3; finality needs 3 of 4, so T4 joins before any upgrade.
3. Run the preflight on every node; record the first checkpoints in `releases/testnet2.json`.
4. Start mining, the relayer, the indexer and the Explorer; check reward delivery.
5. Point a Testnet build of the wallet and the SDK at it.
6. Announce it on mf.life with the spec hash, boot nodes and faucet rules.

## 7. First gate: runtime 117 → 122

The same steps Main Net will follow, with the same artifacts:
1. A governance proposal with the published code hash of runtime 122 and, prepared before it executes, the rollback
   proposal back to 117.
2. Execution; the relayer, Explorer and wallet keep working; finality continues.
3. 24 hours of blocks and finality with the independent node online.
4. The rollback proposal executes; the chain is back on 117; then forward again to 122.
5. `releases/mainnet.json` records `testnetGate.status: "passed"` with the Testnet 2 genesis hash, the upgrade block
   and the rollback date.

## 8. Then: hybrid accounts (11.5)

After the independent review of stages 11.2 to 11.4:
1. Upgrade Testnet 2 to the PQC runtime through governance; rehearse its rollback, including the binding deposits.
2. Open binding to the public; the wallet Testnet build shows the post-quantum key panel.
3. Recovery drills: lost PQC phrase (`request_unbind`, wait, `finish_unbind`), stolen account phrase
   (`cancel_unbind`), rotation.
4. The Chrome and Android wallet matrix on real devices.
5. Exit: 30 days without a consensus or wallet incident, every drill passed, review findings closed.

## 9. Testnet 115

It stays up while Testnet 2 starts, as a chain and relayer test bed that never changes runtime. When Testnet 2 has
passed its first gate, Testnet 115 can be retired, after a final backup and an announcement, to free Node 2's disk.
Candidate validators already counting their 14 days there keep their days.

## 10. Decisions for the owner

1. Approve the plan or change it, especially the hosts in section 4.
2. Who runs the independent node T4.
3. When to generate the governance keys and run the restore drill (section 5).
4. The address HRP and the name.
5. Whether and when to retire Testnet 115.
6. Faucet: none, or a small daily amount per address.
