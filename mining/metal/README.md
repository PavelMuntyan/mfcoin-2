# Apple Silicon (Metal) miner

`mfcoin-metal-miner` is the Apple Silicon counterpart of the [CUDA miner](../README.md). It computes the same PoW input, `SHA256(pre_hash || nonce_le64) <= target`, on the GPU through Metal and on the CPU through the ARMv8 SHA-256 instructions at the same time. It talks to a node over the same `mfc_powWork` / `mfc_submitPowSeal` RPC.

Requirements:

- a Mac with Apple Silicon (M1 or newer) and macOS;
- Rust: the toolchain pinned in the repository's `rust-toolchain.toml` works.

Xcode is not needed: `build.rs` generates the Metal kernel from `src/sha256.metal.in`, and Metal compiles it when the miner starts. The crate is standalone, outside the node workspace, so it does not change the node build.

```bash
cd mining/metal
cargo build --release --locked
```

The binary is `mining/metal/target/release/mfcoin-metal-miner`.

## Checks and benchmark

Compare the CPU and GPU kernels with the `sha2` crate. This includes nonces that cross the 32-bit boundary:

```bash
mining/metal/target/release/mfcoin-metal-miner --validate-only
```

Measure the CPU, the GPU and both together, 10 seconds each:

```bash
mining/metal/target/release/mfcoin-metal-miner --bench --seconds 10
```

Search for one seal offline, without a node:

```bash
mining/metal/target/release/mfcoin-metal-miner \
  --seconds 60 \
  --pre-hash 0x000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f \
  --target 0x000000ffffffffffffffffffffffffffffffffffffffffffffffffffffffffff
```

`cargo test --release` runs the same comparisons as unit tests.

## Online mining

Start a trusted mining node with a payout account and `--pow-mining-threads 0`. The node then does no hashing itself but still proposes blocks and accepts external seals.

- On the `main` branch, also pass `--enable-pow-rpc`.
- The `mainnet-gpu-backport` branch used for Main Net always serves the mining RPC.

```bash
solochain-template-node --validator \
  --pow-payout-account PAYOUT_ADDRESS \
  --pow-mining-threads 0 \
  --enable-pow-rpc \
  --rpc-port 9944 \
  # remaining chain, database and bootnode options
```

Then run the miner against it:

```bash
mining/metal/target/release/mfcoin-metal-miner --rpc http://127.0.0.1:9944 --payout PAYOUT_ADDRESS
```

The node selects the payout account. The miner does not need a seed, a private key or a wallet password.

`--payout` is optional. It takes the same SS58 or `0x` AccountId as the node, and the miner uses it to recognise its own blocks:

- it does not build on top of its own block. A long run of consecutive blocks from one node makes peers request the same blocks repeatedly, and they may then be banned ("Same block request multiple times");
- it logs its own blocks once they are finalized.

Without `--payout`, the miner skips both.

Other behaviour:

- The miner waits while the node is syncing or has no peers.
- While hashing, it checks for a new best block every `--poll-ms` (25 ms by default).
- Before submitting, it re-checks every seal with the `sha2` crate.
- It does not let a new block's timestamp lead the local clock by more than `--max-lead` seconds (10 by default).
- RPC errors are retried every 3 seconds.
- Without `--seconds`, it runs until it is stopped.

Options:

| Option | Meaning |
|---|---|
| `--threads N` | CPU hashing threads; the default is all cores. `0` hashes on the GPU only. |
| `--no-gpu` | Hash on the CPU only. |
| `--nonce-offset N` | First nonce to scan, decimal or `0x` hex. The default is a random 64-bit value, so separate machines that receive the same `preHash` do not scan the same range. The GPU scans from `N + 2^62`, so its range does not overlap the CPU threads. |
| `--seconds N` | Stop after N seconds; in `--bench`, the seconds per phase. |

A summary line every 30 seconds shows:

- the hash rate;
- the difficulty;
- the expected time per block;
- submitted and accepted seals.

## Design

- **Midstate.** SHA-256 rounds 0..7 depend only on `pre_hash`. The host computes them once per job, and each hash runs only rounds 8..63.
- **GPU** (`src/sha256.metal.in`, `src/gpu.rs`):
  - rounds 8..63 are generated fully unrolled on scalar variables. A `W[16]` array with loops keeps the message schedule in thread memory and was about 4x slower;
  - each thread keeps a fixed low nonce half and loops over 32 high halves. That makes `W8` and round 8 loop-invariant;
  - most attempts are rejected on the first digest word;
  - two command buffers are kept in flight;
  - the dispatch size adapts so that one launch takes about 30 ms, which keeps the reaction to a new block fast.
- **CPU** (`src/cpu.rs`): `vsha256hq_u32` / `vsha256su0q_u32` / `vsha256su1q_u32` intrinsics, with four independent nonces interleaved per thread.

## Apple M2 Pro measurement

This is a Mac with a 12-core CPU and a 19-core GPU, measured with `--bench --seconds 10`:

| | Hash rate |
|---|---|
| CPU, 12 threads | 542 MH/s |
| GPU | 1284 MH/s |
| CPU + GPU | 1841 MH/s |

On Main Net the miner sustained about 1.8 GH/s for hours and found blocks that the network accepted and finalized.
