# Public Testnet 2: plan (draft)

- Status: **launched on 2026-12-09** (owner's «да»): genesis `0xfb9eb1e0…0382a`, manifest
  [releases/testnet2.json](../releases/testnet2.json), public page https://mf.life/developers/testnet2/. Testnet 115 was
  retired the same day (section 9).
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
| Addresses | `tmfcx`, the Testnet HRP built into runtime 117 (`primitives/address`); a new HRP would need a runtime change, and Testnet 115, the only other `tmfcx` chain, is retired. The genesis hash check in the wallet keeps the two apart |
| PoW | the Main Net algorithm and retargeting, lower initial difficulty; open to public miners |
| GRANDPA | 4 validators, one per host (section 4) |
| Governance | 2-of-3 multisig of `test117-gov-01` … `test117-gov-03`, like Main Net: `tmfcx1qqvn2xfvcdq0u5ykp7s24npq4qhsy6ke62qt79wyt6aahuqpz9jewj4n5h6` (section 5) |
| Treasury | `test117-gov-04`, the reward Treasury account; it tops up the faucet |
| Rewards, relayer, Explorer, API | the Main Net software, with the Testnet manifest; Explorer under a separate path |
| Release manifest | `releases/testnet2.json`, checked by `check-release-manifest.mjs`; preflight on every validator from day one |

## 4. Hosts

| Role | Host | Note |
|---|---|---|
| Validator T1 | Node 1 | next to Main Net validator 1 |
| Validator T2 | Node 2 (office) | next to Main Net validator 4; Testnet 115 data (33 GB) can be deleted to free space |
| Validator T3 | Node 3 (Scaleway) | next to Main Net validator 3 |
| Validator T4 | Node 4 (Vultr New York) | next to Main Net validator 2 |
| Independent node | a validator candidate outside the team, as a full node (not a validator) | the gate's independent node; the candidate counts their 14 days with it |
| Archive node, Explorer indexer, relayer | Avena | where the Testnet 115 Explorer runs today |
| Boot nodes | Nodes 3 and 4 | |

Each Testnet validator runs as its own systemd unit with its own user, ports and data directory.

A Testnet process must never share a keystore or a base path with a Main Net process, and must run with lower CPU
priority (`Nice=10`) so Main Net validators keep theirs. Expected load from Testnet 115: about 1.8 GB of memory and 1
CPU per validator, 6 to 15 GB of disk per node after 200,000 blocks.

## 5. Governance keys

The loss on Testnet 115 sets the rules:
1. The signer keys `test117-gov-01` … `test117-gov-04` were generated on 2026-12-09 on the owner's machine and handed
   to the owner for 1Password. They are never placed on a server, in CI secrets or in a repository. Public keys:
   - `test117-gov-01`: `tmfcx1qqsvpylclptj8hzeev6rx5lf7yeq7m23y6wq0seck7nyqxl3xespjkatmjx`
   - `test117-gov-02`: `tmfcx1qprdyx9u44f09tfuyg4rmafl54jedvx29tduxd5m5ljuutr2s2352fpvgsh`
   - `test117-gov-03`: `tmfcx1qq8y8wmsfx8hfguzn03wf80h5psvnyfptngs8rq5p4gkm9y3v2c8k9uvfs2`
   - `test117-gov-04`: `tmfcx1qpn8rz9de57eaxnv38ygdaa6a6xl2ank5p244kxztpcud2n65utqgyjpxcc`
2. Each key has two encrypted backups in two different places, and the owner keeps the passwords apart from them.
3. Restore drill, passed on 2026-12-09 on a throwaway dev chain: gov-01 + gov-02 and gov-03 + gov-01 each executed a
   multisig remark, gov-04 signed a transfer. Repeat it from the 1Password copies before launch.
4. Execution stays permissionless: a separate executor account with no governance power submits `execute`.
5. No cleanup job may touch a directory that holds key material; scripts get an explicit allow list.

## 6. Launch

1. Build the genesis spec from a reviewed config; publish the spec SHA-256 and the genesis hash.
2. Start the boot nodes and validators T1 to T4; finality needs 3 of 4. The independent node joins before any upgrade.
3. Run the preflight on every node; record the first checkpoints in `releases/testnet2.json`.
4. Start mining, the relayer, the indexer and the Explorer; check reward delivery.
5. Point a Testnet build of the wallet and the SDK at it.
6. Announce it on mf.life with the spec hash, boot nodes and faucet rules.

### Faucet

The rewards pallet pays the Treasury share of every block subsidy to the Treasury account, so the Testnet Treasury
refills itself. The faucet never holds the Treasury key: the Treasury holder tops up a separate faucet account once a
week, and the faucet service sends a small fixed amount (proposal: 10 MFC) to one address once a day, with a limit per
IP address. Testnet coins have no value, so a lost faucet key costs one week's top-up at most.

## 7. First gate: runtime 117 → 122

The same steps Main Net will follow, with the same artifacts:
1. A governance proposal with the published code hash of runtime 122 (`0xf31800e2…6d5b`). Scheduled on 2026-12-09:
   proposal `0xa59eb1c62fa1d262dc2a2a57675b20cde4555a00ba7bc38408d7a12948978aec`, signed by gov-01 and gov-02,
   `executeAt` 30218, expires 33818. A job on Node 1 (`mfct2-r122-execute`) executes it with an executor key that has no
   governance power, then runs the post-check.
2. The rollback target, prepared before the upgrade executes: `frame_system::set_code` accepts only a higher
   `spec_version`, so "back to 117" is runtime **124**, the on-chain 117 sources (`7cf7e48`) with only `spec_version`
   raised (123 is taken by the PQC line). Branch `runtime-124-rollback`, CI workflow "Build runtime 124 (rollback to
   117)", which first reproduces the on-chain 117 hash. Built on 2026-12-09 (run 48261852389, branch commit
   `c866761`): the base build reproduced `0xb7f166eb…78bf`, host imports are identical, and runtime 124 is
   `0x45a6f4542c98211c8417d0457e5357127c118ac4103464728f6dbb2e00b383aa` (548,557 bytes). It is scheduled with
   `scripts/runtime122.mjs` in mf-life, `MFCOIN_UPGRADE=rollback` (checks the chain runs 122 first; no migration).
3. Execution; the relayer, Explorer and wallet keep working; finality continues.
4. 24 hours of blocks and finality with the independent node online.
5. The rollback proposal (runtime 124) executes; the chain runs the 117 logic again.
6. `releases/mainnet.json` records `testnetGate.status: "passed"` with the Testnet 2 genesis hash, the upgrade block
   and the rollback date. Any later runtime for both networks needs a `spec_version` above 124.

## 8. Then: hybrid accounts (11.5)

After the independent review of stages 11.2 to 11.4:
1. Upgrade Testnet 2 to the PQC runtime through governance; rehearse its rollback, including the binding deposits.
2. Open binding to the public; the wallet Testnet build shows the post-quantum key panel.
3. Recovery drills: lost PQC phrase (`request_unbind`, wait, `finish_unbind`), stolen account phrase
   (`cancel_unbind`), rotation.
4. The Chrome and Android wallet matrix on real devices.
5. Exit: 30 days without a consensus or wallet incident, every drill passed, review findings closed.

## 9. Testnet 115

Retired on 2026-12-09 (owner's decision): its four validators, archive node and relayers on Node 2 were stopped at
finalized block 206,681 (`0x78ca7bc6…02498`, genesis `0xdb6842ad…39092`) and their data deleted; the CPU miner on Avena
was stopped. The Explorer keeps the indexed history read-only. Candidate validators count their 14 days on
Testnet 2.

## 10. Decisions

Taken on 2026-12-09: validators on Nodes 1 to 4; HRP `tmfcx`; governance 2 of 3 (gov-01 to gov-03) with gov-04 as the
Treasury; the independent node is a validator candidate's full node; a Treasury faucet; Testnet 115 retired and its
data deleted.

Launched on 2026-12-09: validators as systemd units `mfcoin-testnet2-validator` (ports 30710, RPC 127.0.0.1:9710,
`Nice=10`, `MemoryMax=2500M`) on Nodes 1 to 4; CPU miner `mfcoin-testnet2-miner` on Node 2 (2 threads, `Nice=19`,
rewards to the Treasury). Not yet running: archive node and Explorer, faucet, executor account.
