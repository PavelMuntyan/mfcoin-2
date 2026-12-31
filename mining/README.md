# Standalone CUDA SHA-256 miner

`cuda-sha256.cu` computes the exact MFCoin PoW input: `SHA256(pre_hash || nonce_le64)`. It can benchmark sustained GPU throughput and search a supplied 256-bit target without connecting to a node or submitting blocks.

On a Mac with Apple Silicon, use the [Metal miner](metal/README.md) instead: it runs the same PoW search on the Apple GPU and CPU and speaks the same mining RPC.

Requirements:

- NVIDIA GPU and driver
- CUDA toolkit with `nvcc`
- OpenSSL development headers and library

On the office RTX 4090 host, CUDA 11.5 does not provide an `sm_89` cubin. Build with an `sm_80` cubin and embedded PTX so the installed driver can run it:

```bash
nvcc -O3 -std=c++14 \
  -gencode arch=compute_80,code=sm_80 \
  -gencode arch=compute_80,code=compute_80 \
  mining/cuda-sha256.cu -lcrypto -o mining/mfcoin-cuda-miner
```

On a newer CUDA toolkit, build for the target architecture directly: `sm_75` for Turing (RTX 20xx, GTX 16xx, T4), `sm_86` for consumer Ampere (RTX 30xx, RTX A-series), `sm_89` for Ada (RTX 40xx, RTX 6000/5000 Ada) and `sm_120` for consumer Blackwell (RTX 50xx, RTX PRO; CUDA 12.8 or newer). Pascal (`sm_60`/`sm_61`) requires a CUDA toolkit older than 13. Keep the matching `compute_XX` PTX entry so newer drivers can JIT-compile it:

```bash
ARCH=89   # 75, 86, 89 or 120
nvcc -O3 -std=c++14 \
  -gencode arch=compute_${ARCH},code=sm_${ARCH} \
  -gencode arch=compute_${ARCH},code=compute_${ARCH} \
  mining/cuda-sha256.cu -lcrypto -o mining/mfcoin-cuda-miner
```

Validate GPU results against OpenSSL:

```bash
mining/mfcoin-cuda-miner --validate-only
```

Run a 300-second benchmark:

```bash
mining/mfcoin-cuda-miner --seconds 300
```

Search for a valid seal using a 32-byte pre-hash and big-endian 256-bit target:

```bash
mining/mfcoin-cuda-miner \
  --seconds 60 \
  --pre-hash 0x000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f \
  --target 0x000000ffffffffffffffffffffffffffffffffffffffffffffffffffffffffff
```

The miner checks every returned seal against OpenSSL and the target before printing it. `--blocks`, `--threads`, and `--iterations` override the default launch geometry of 2048 blocks, 256 threads, and 4096 hashes per thread per launch.

`--device N` selects the CUDA device (default `0`). Each process starts scanning at a random 64-bit nonce and prints it as `start nonce:`; `--nonce-offset N` (decimal or `0x` hex) sets it explicitly for reproducible runs. Random start points keep separate GPUs and machines that receive the same `preHash` from scanning the same nonce range.

## Online mining

For Main Net, build node 0.2.2 from branch `asert-mainnet-activation` (commit `e46c691`). It is required from block 632,700 (about January 11, 2027); older versions leave Main Net at that block. Do not use a build from the default `main` branch on Main Net.

When the node exposes `mfc_powWork` and `mfc_submitPowSeal` depends on its version:

- 0.1.0 (`fe62999`) and 0.2.0: always, on a node started with `--validator`. They do not know `--enable-pow-rpc` and refuse to start with it, so keep their RPC on localhost.
- 0.2.1 and 0.2.2: when every RPC listener is on localhost, or with `--enable-pow-rpc`.
- Builds from `main`: only with `--enable-pow-rpc`.

Start a trusted mining node with a payout account and `--pow-mining-threads 0` to disable local CPU hashing while retaining block proposal and external mining:

```bash
solochain-template-node --validator \
  --pow-payout-account 0xYOUR_ACCOUNT_ID_HEX \
  --pow-mining-threads 0 \
  --rpc-port 10091 \
  # remaining chain, database and bootnode options; add --enable-pow-rpc on a build from main
```

Run the CUDA miner continuously against that node:

```bash
mining/mfcoin-cuda-miner --rpc http://127.0.0.1:10091
```

The miner fetches a new `bestHash`, `preHash` and target after every short kernel launch without sleeping until `notBefore`; the PoW difficulty and timestamp checks govern block cadence. RPC responses are limited to 64 KiB. The node rejects seals submitted for an outdated parent. The payout account is selected only on the node; the CUDA process does not need a seed, private key or wallet password. Use plain HTTP only on localhost or another trusted private network. Without `--seconds`, online mode runs continuously and reconnects after RPC errors.

On a multi-GPU host, run one process per device against the same local node:

```bash
for DEVICE in $(seq 0 $(( $(nvidia-smi -L | wc -l) - 1 ))); do
  mining/mfcoin-cuda-miner --device "$DEVICE" --rpc http://127.0.0.1:10091 &
done
wait
```

For PM2 on the office host:

```bash
pm2 start /opt/mfcoin-gpu-miner/mfcoin-cuda-miner \
  --name mfc116-gpu-miner --time -- \
  --rpc http://127.0.0.1:10091
pm2 save
```

## Rented GPU with its own node

A rented GPU host can mine without access to any project server: it runs its own full node next to the miner and talks to it over localhost. This is how Testnet 2 resumed on 2026-12-10 after it stalled at block #7497.

1. Copy the release node binary of the target network (Main Net: node 0.2.2, SHA-256 `bb47688a…`, built from `e46c691`; 0.1.0, SHA-256 `a5f92698…`, only until block 632,700; Testnet 2 has needed 0.2.0 or newer since block 181,800, see the [Testnet 2 page](https://mf.life/developers/testnet2/)) and the raw chain spec of the target network to the host, and check both hashes.
2. Generate a node key once. The node refuses to start without it:

   ```bash
   ./mfchain-node key generate-node-key --chain chain-spec-raw.json --base-path /opt/t2/data
   ```

3. Start the node with local hashing disabled and the payout set to a public account. The release binary serves `mfc_powWork` and `mfc_submitPowSeal` without `--enable-pow-rpc`. It accepts the payout account in 32-byte `0x` or SS58 form and rejects `mfcx` and `tmfcx` addresses. Do not add `--no-grandpa`: with it, litep2p drops every connection.

   ```bash
   ./mfchain-node --validator \
     --chain chain-spec-raw.json \
     --base-path /opt/t2/data \
     --name my-gpu-miner \
     --port 30711 \
     --rpc-port 9711 \
     --rpc-methods safe \
     --no-mdns --no-prometheus \
     --pow-mining-threads 0 \
     --pow-payout-account PAYOUT_SS58_ADDRESS \
     --bootnodes BOOTNODE_MULTIADDR
   ```

   RPC listens on `127.0.0.1` only, so nothing has to be opened on the host. No seed, private key or session key is needed.

4. After the node has synced, build the miner for the GPU (`ARCH=89` for RTX 40xx), run `--validate-only`, then start it against the local node:

   ```bash
   mining/mfcoin-cuda-miner --rpc http://127.0.0.1:9711
   ```

Run both processes under a supervisor (systemd, supervisord or PM2) so they restart after a crash.

Before you turn the GPU off, lower its hashrate in steps. Difficulty settles at roughly hashrate × target block time and can fall by at most 20% per 60-block window. If a large miner stops abruptly, the remaining miners may not find the next block.

A rented RTX 4090 (Xeon Gold 6133 host, CUDA 13.0, `sm_89`) sustained **15.07 GH/s** in a 30-second benchmark, and all eight OpenSSL comparisons passed.

## Office RTX 4090 measurement

The 300.010-second sustained benchmark completed 5,190,467,977,216 hashes at **17.301 GH/s**. All eight OpenSSL comparisons passed. During the run the GPU reached 74 °C, drew approximately 449 W, and sustained 2730–2760 MHz at 95–100% utilization.
