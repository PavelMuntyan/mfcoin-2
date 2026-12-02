# Standalone CUDA SHA-256 miner

`cuda-sha256.cu` computes the exact MFCoin PoW input: `SHA256(pre_hash || nonce_le64)`. It can benchmark sustained GPU throughput and search a supplied 256-bit target without connecting to a node or submitting blocks.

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

For the current Main Net PoW cadence, build the node from the `mainnet-gpu-backport` branch. The default `main` branch is used for Testnet 116.

The node exposes `mfc_powWork` and `mfc_submitPowSeal` only when `--enable-pow-rpc` is set explicitly. Start a trusted mining node with a payout account and `--pow-mining-threads 0` to disable local CPU hashing while retaining block proposal and external mining:

```bash
solochain-template-node --validator \
  --pow-payout-account FOUNDER_PAYOUT_ADDRESS \
  --pow-mining-threads 0 \
  --enable-pow-rpc \
  --rpc-port 10091 \
  # remaining chain, database and bootnode options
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

## Office RTX 4090 measurement

The 300.010-second sustained benchmark completed 5,190,467,977,216 hashes at **17.301 GH/s**. All eight OpenSSL comparisons passed. During the run the GPU reached 74 °C, drew approximately 449 W, and sustained 2730–2760 MHz at 95–100% utilization.
