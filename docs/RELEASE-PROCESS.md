# Release discipline

On 2026-12-04, nodes running an unpublished build split from Main Net at block #95089 (see the incident notice on mf.life/mining). Nothing on a node said which source code it ran or which consensus rules it enforced. This process makes that state explicit and machine-checked. It is stage 11.1 of the [PQC roadmap](PQC-ROADMAP.md): no runtime change, PQC or otherwise, ships without it.

## 1. Release manifest

Every network has one manifest in [`releases/`](../releases). The current Main Net manifest is [`releases/mainnet.json`](../releases/mainnet.json). It records:

| Field | Meaning |
|---|---|
| `network.genesisHash` | The chain the release belongs to |
| `source.consensusCommit`, `source.binaryCommit` | The published commit whose rules the network follows, and the commit the deployed binary was built from |
| `source.toolchain`, `binary.build` | The exact Rust toolchain and how the binary was built (directory, flags, OS compilers), which a rebuild must repeat |
| `binary.sha256` | SHA-256 of the Linux x86-64 node binary that operators must run |
| `binary.reproduced` | `true` only after an independent rebuild produced the same hash |
| `chainSpec.sha256`, `chainSpec.consensusSha256` | SHA-256 of the published raw chain specification, and of its consensus fields (`id`, `protocolId`, `forkId`, `genesis`, `codeSubstitutes`) so that a copy with other boot nodes is still accepted |
| `runtime.specVersion` | The on-chain runtime version this node release expects |
| `environment` | Variables that change consensus-relevant node behaviour |
| `checkpoints` | Finalized block hashes every honest node must report |
| `rejectedBinaries` | Builds known to follow a void branch |
| `testnetGate` | Evidence that the change passed the public Testnet (section 3) |

`node scripts/check-release-manifest.mjs --git` validates the manifest and requires both commits to exist and `binaryCommit` to be an ancestor of `consensusCommit`. CI runs it on every push.

A manifest changes only in a reviewed commit, never on a server. The current Main Net binary was rebuilt byte-identical on a clean GitHub runner on 2026-12-09 (`reproduced: true`, [REPRODUCIBLE-BUILDS.md](REPRODUCIBLE-BUILDS.md)).

## 2. Node preflight

[`scripts/node-preflight.sh`](../scripts/node-preflight.sh) refuses a build that does not match the manifest:

```sh
# Before start (systemd ExecStartPre): binary, chain spec and environment
node-preflight.sh --manifest /opt/mfcoin-mainnet/release-manifest.json \
  --binary /opt/mfcoin-mainnet/mfchain-node \
  --chain-spec /opt/mfcoin-mainnet/chain-spec-raw.json --check-env

# Running node: genesis, runtime version and checkpoint hashes
node-preflight.sh --manifest /opt/mfcoin-mainnet/release-manifest.json --rpc http://127.0.0.1:9944
```

It exits non-zero on any mismatch and on any binary listed in `rejectedBinaries`. As an `ExecStartPre=` line, it stops systemd from starting a validator on a wrong build. It does not restart a node that is already running. `scripts/test-node-preflight.sh` covers the accepted and refused cases.

Operators of public nodes can run the same two commands. A node that fails them must not be used for mining or validation.

## 3. Public Testnet gate

A change to the runtime, consensus rules, PoW difficulty or GRANDPA behaviour reaches Main Net only after it passes the public Testnet:

1. The same commit and toolchain build the Testnet artifact. Its hashes are published with the change.
2. The Testnet is upgraded with the same mechanism planned for Main Net (governance `SetCode` or a node binary release).
3. The Testnet produces and finalizes blocks for at least 24 hours with at least one independent node, and the Explorer, wallet and relayer keep working.
4. Rollback is rehearsed on the Testnet (section 4).
5. The Main Net manifest records `testnetGate.status: "passed"` with the Testnet genesis hash, the upgrade block and the rollback rehearsal date.

`not-applicable` is allowed only for a manifest that records an existing deployment without changing rules, as the current one does. The reason must be written out.

## 4. Upgrade and rollback

Node binary upgrades go one node at a time through [`infra/mainnet/upgrade-node-binary.sh`](../infra/mainnet/upgrade-node-binary.sh). It:

1. checks the new binary hash;
2. keeps the previous binary;
3. restarts the node;
4. requires the same Peer ID, enough peers and non-decreasing reward counters;
5. restores the previous binary automatically if any of those checks fail.

Each run backs up the binary that is running at that moment and verifies the copy before touching anything; the rollback is armed only after that. With `MFC_RELEASE_MANIFEST` set, the new binary must also pass the preflight. After a rollback the script waits until the node answers again with its own Peer ID on the previous binary and reports `ROLLBACK OK`, or exits with code 2 and `ROLLBACK FAILED`.

Order of a Main Net node release:

1. Full nodes without validator keys first, then one validator.
2. Check that GRANDPA keeps finalizing (3 of 4 votes) before touching the next validator.
3. Never run one GRANDPA key on two machines. Moving a key follows the stop, park and copy procedure with a recorded rollback.
4. Run the `--rpc` preflight on every node after the release.

Runtime upgrades are rehearsed in full on the Testnet:

1. A governance proposal with the published Blake2-256 code hash (see [REPRODUCIBLE-BUILDS.md](REPRODUCIBLE-BUILDS.md)).
2. Execution of the proposal.
3. A follow-up proposal that restores the previous runtime.

A runtime upgrade cannot be undone by restarting nodes. The rehearsed rollback is a new governance proposal, so its code must be ready before the forward upgrade executes.

## 5. Releasing a new manifest

1. Tag the source commit and build with the pinned toolchain.
2. Rebuild independently and set `reproduced: true` when the hashes match.
3. Pass the Testnet gate.
4. Commit the manifest; CI validates it.
5. Copy it to each node as `/opt/mfcoin-mainnet/release-manifest.json` together with the binary, then upgrade the nodes in the order of section 4.

## Rehearsal log

| Date | Network | Node | What was rehearsed | Result |
|---|---|---|---|---|
| 2026-12-07 | Testnet 115 | `mfc115-archive`, Node 2 (PM2) | Binary upgrade with `upgrade-node-binary.sh` (same binary `edaa225e…`) | Healthy, same Peer ID, 3–35 s |
| 2026-12-07 | Testnet 115 | `mfc115-archive`, Node 2 (PM2) | Forced health failure (`MFC_MAINNET_GUARD_MIN_PEERS=1000`) and automatic rollback | `ROLLBACK OK` in 96 s, node back with its Peer ID and peers |
| 2026-12-07 | Main Net | Validators 3 (Node 3) and 2 (Node 4) | Preflight as `ExecStartPre` in the validators' systemd sandbox, without restarting them | `PREFLIGHT OK`; active from the next start |
| 2026-12-09 | Main Net | GitHub runner (run 48230959799) | Independent rebuild of the node binary in a clean Ubuntu 22.04 container | Byte-identical `a5f92698…` |

Still to rehearse: a runtime upgrade and its rollback proposal on a public Testnet. Testnet 115 cannot do it (its governance keys are lost); the plan for a new one is [TESTNET-PLAN.md](TESTNET-PLAN.md).

