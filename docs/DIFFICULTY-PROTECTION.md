# Difficulty protection: per-block ASERT

Status: **live on Testnet 2 since block 181,800** (22 December 2026). On Main Net it applies from **block 632,700** (about 11 January 2027) and needs node 0.2.2 or later; until then Main Net keeps the 60-block retarget. Half-life 5 minutes and MinimumPeriod 1 s (runtime 123) were approved on 2026-12-11. Releases follow the [release process](RELEASE-PROCESS.md).

## Summary

Main Net retargets PoW difficulty once every 60 blocks and limits each step to a factor of 0.75–1.25 of the target. A sudden loss of most hashrate therefore stalls the chain for hours: after a 90% loss the block interval returns to about 6 s only after roughly 4 hours, and after a 99% loss it does not recover within 13 hours in simulation.

The proposal replaces this rule with an absolutely scheduled exponential moving average (ASERT, as in Bitcoin Cash `aserti3-2d`) with a 6 s target and a **5-minute half-life**, evaluated for every block. In the same simulation the 90% case recovers in about 17 minutes and the 99% case in about 34 minutes. Difficulty is also steadier at constant hashrate, and on/off pool hopping no longer slows the chain down.

The change is consensus-critical and lives in the **node**, not in the runtime. It ships as a mandatory node release with an activation height, first on Testnet 2, then on Main Net. The mining interface (`mfc_powWork`, `mfc_submitPowSeal`), the seal format, the 45% PoW share and the 10-block reward maturation stay unchanged.

## Current rule

`node/src/pow.rs` at `fe62999`, the Main Net node binary:

- The target of a block's parent is read from the PoW auxiliary data. If the parent number is not a multiple of 60, the child keeps the parent's target.
- At a multiple of 60 the node takes `elapsed = ts(parent) − ts(parent − 60)` from the runtime timestamps and sets `target × elapsed / 360 s`, clamped to `[0.75, 1.25] × target`.
- Every importing node recomputes this value through `PowAlgorithm::difficulty(parent)` and checks the seal against it. Fork choice uses the accumulated work. Any change to the rule is therefore a hard fork.

The unit tests in the same file expect the per-block variant from `main` (steps 0.9–1.05). That variant was never deployed, so those tests describe the wrong code and will be replaced together with this change.

Timestamp rules from the runtime and `pallet_timestamp` 44 bound everything below:

- **MinimumPeriod 3 s:** a block timestamp is `max(wall clock, parent + 3 s)`.
- **Future drift 30 s:** importers reject a block whose timestamp is more than 30 s ahead of their clock.

## Measurements and simulation

The mfc-stratum team switched about 1.1 GH/s on and off on Testnet 2 on 2026-12-11, from a network of about 12 GH/s. At that scale the block interval stayed at 5.9–6.0 s in every phase, but each retarget step moved difficulty by about ±13% from block-time randomness alone, with steps from ×0.83 to ×1.33.

`tools/difficulty-sim/` models the chain rules above: the 3 s minimum, the 30 s drift, the 60-block rule exactly as in `pow.rs`, and exponential block times. It reproduces the measured noise of the current rule: 12% difficulty variation at constant hashrate. Medians over 6 seeds per scenario:

| Scenario | Current rule | ASERT, half-life 5 min | ASERT, half-life 10 min | LWMA N=60 | LWMA N=144 |
|---|---|---|---|---|---|
| Constant hashrate: difficulty variation | 12% | 9% | 6% | 13% | 9% |
| 90% loss: back to a 9 s mean | ~4 h | 17 min | 35 min | 14 min | 37 min |
| 90% loss: blocks in the first hour (normal: 600) | 60 | 436 | 284 | 457 | 272 |
| 99% loss: back to a 9 s mean | not within 13 h | 34 min | 69 min | 113 min | — |
| 99% loss: longest gap | 41 min | 11 min | 22 min | 14 min | — |
| 10× hashrate joins: blocks in the first hour | 822 | 770 | 944 | 660 | 742 |
| Pool adds 2× base for 30 min, then leaves, repeatedly: blocks per hour | 475 | 601 | 605 | 587 | 576 |
| 23% miner sets timestamps 30 s ahead: difficulty vs fair | 0.86 | 0.84 | 0.84 | 0.85 | 0.85 |
| Same, with MinimumPeriod 1 s | 0.98 | 0.95 | 0.95 | 0.99 | 0.98 |

Findings:

1. Every candidate fixes the stall. ASERT with a 5-minute half-life is the only one that recovers fast from both the 90% and the 99% loss, and it is also neutral to pool hopping.
2. LWMA N=60 reacts slightly faster to a 90% loss but is noisier than today. It recovers slowly from a 99% loss, and it pays 60 timestamp lookups per imported block.
3. A sudden hashrate increase is capped by the timestamp rules, not by the algorithm. Timestamps cannot advance by less than the minimum period, and the 30 s drift limit then throttles the chain to at most one block per minimum period. With 10× hashrate every rule issues roughly 1.1–1.6× the normal blocks in the first hour.
4. Future-dated timestamps do not give the attacker a profit, but they waste honest work. After a block dated 30 s ahead, nobody can extend it for up to the minimum period without exceeding the drift limit. Difficulty settles about 15% lower while the interval stays at 6 s. This depends on the minimum period, not on the difficulty rule. A 1 s minimum period reduces the loss to 2–5%.

## Design

### Formula

Let A be the anchor block, the last block before activation, with height `h_A`, timestamp `ts_A` (ms) and target `target_A`. For a block whose parent P has height `h_P ≥ h_A`:

```
exponent = (ts_P − ts_A − 6000 × (h_P − h_A)) / 300000      (ms, signed)
target   = target_A × 2^exponent
```

A block that arrives exactly on schedule keeps the target. Each 5 minutes behind schedule doubles the target and halves the difficulty, and each 5 minutes ahead does the reverse. The schedule is absolute, so rounding errors do not accumulate and a one-time timestamp offset cannot compound. The largest effect a single future-dated block can have is a factor of 2^(30/300), about 7%, and it disappears when the wall clock catches up.

### Integer implementation

The calculation follows `aserti3-2d` with 16 fractional bits, so that every node computes identical values:

```
num      = (ts_P − ts_A) − 6000 × (h_P − h_A)            // i128
exponent = (num × 65536) / 300000                        // i128, truncation towards zero
shifts   = exponent >> 16                                // arithmetic shift
frac     = exponent & 0xffff
factor   = 65536 + ((195766423245049 × frac + 971821376 × frac² + 5127 × frac³ + 2^47) >> 48)
next     = U512(target_A) × factor
next     = shifts ≥ 0 ? next << shifts : next >> −shifts
target   = clamp(next >> 16, 1, MAX_TARGET)              // MAX_TARGET = U256::MAX / 25_000, the genesis target
```

`U512` avoids overflow, because `target_A` can be close to `2^241`. A reference implementation in Python and test vectors generated from it, including extreme exponents and both clamps, are part of the implementation. The Rust code must match them bit for bit.

### Anchor and activation

- Each network gets an activation height compiled into the node and keyed by genesis hash: Main Net `0x1a468127…`, Testnet 2 `0xfb9eb1e0…`. A node on any other chain keeps the current rule.
- The anchor is the block at `activation − 1` on the parent's own branch. `target_A` comes from that block's PoW auxiliary data and `ts_A` from the runtime timestamp API at that block.
- Once GRANDPA has finalized the anchor height, the node takes the canonical hash at that height. Before that, it walks back from the parent and remembers the result per block, so sequential import needs one step per block.
- `target_A` and `ts_A` are read from the runtime when the first ASERT block is imported on top of the anchor, the one moment when the anchor's state is guaranteed to be present. They are stored in the node's auxiliary database under `mfc:asert-anchor:<hash>`, so state pruning and restarts do not matter afterwards.
- Each block then needs one timestamp lookup, for the parent, instead of 60.

### Implementation

- `node/src/pow.rs`: `asert_target` (the formula), `asert_activation` (the per-genesis table), `Sha256Algorithm::difficulty` (switches to ASERT once the parent is at or above the anchor height).
- `tools/difficulty-sim/asert_ref.py`: the Python reference. It regenerates `asert_vectors.txt`, and the Rust test `asert_matches_the_reference_vectors` checks every line.
- Development and local chains, and only those, can set the activation height with the environment variable `MFC_DEV_ASERT_ACTIVATION=<height ≥ 2>`. The node refuses to start if the variable is set on Main Net, Testnet 2 or any live chain.

### What does not change

- Seal: `sha256(preHash ‖ nonce_le)`, 8-byte nonce, `target = U256::MAX / difficulty`.
- `mfc_powWork` and `mfc_submitPowSeal`: same fields and semantics. `difficulty` simply changes on every block.
- Fork choice by accumulated work.
- Runtime, rewards, the 45% share and the 10-block maturation.
- The reward relayer, wallets and the SDK. None of them verify PoW.

### Companion runtime change (optional)

Lowering `pallet_timestamp::MinimumPeriod` from 3000 ms to 1000 ms in runtime 123 reduces the work lost to future-dated timestamps from about 15% to about 2–5%. The difficulty rule does not depend on it. It is a separate governance upgrade with its own Testnet gate.

## Rollout

| Step | Target date |
|---|---|
| Design review: this document, the half-life choice and the minimum-period question | by 2026-12-18 |
| Implementation: Rust ASERT with test vectors from the reference implementation, replacement of the stale `pow.rs` tests, and a version field in the release manifest and node heartbeat | 2026-12-18 to 12-21 |
| Testnet 2 activation | about 2026-12-22/23 |
| Main Net activation height, announced at least 2 weeks ahead on `/alerts` | mid-January 2027 |

Testnet 2 rehearsal:

- Switch off the project GPU, about 90% of Testnet 2 hashrate, for an hour. Expected recovery is about 17 minutes.
- Switch it back on and watch the overshoot.
- Repeat with the mfc-stratum pool joining and leaving.
- Pass criteria: the block interval stays within 6 s ± 10% at constant hashrate, recovery stays within 30 minutes, and no un-upgraded node stays on the canonical chain.

Who must upgrade before the Main Net activation height:

- all four validators;
- the public and archive nodes;
- every miner's node, including MFC Miner builds and community pools;
- anything else that imports blocks with its own node.

A node that does not upgrade rejects the first block after activation and stops following the chain. Wallets, the relayer and the explorer only need their RPC node to be upgraded. Upgraded nodes will be tracked through the release manifest, the node preflight and the heartbeat telemetry.

Before activation, rollback means withdrawing the release. After activation it requires another node release with a new activation height. The rule is therefore rehearsed on Testnet 2 for at least a week first.

## Open questions

1. **Half-life of 5 minutes or 10 minutes.** 10 minutes gives less noise (6% instead of 9%) but halves the recovery speed. The recommendation is 5 minutes.
2. **MinimumPeriod 1 s in runtime 123.**
3. **The 7% one-block effect of a 30 s future timestamp with a 5-minute half-life.** Consider a node-side rule that rejects blocks whose timestamp is more than, for example, 15 s ahead of the parent's schedule. This would need its own analysis.
