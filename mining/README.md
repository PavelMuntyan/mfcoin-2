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

## Online mining

For the current Main Net PoW cadence, build the node from the `mainnet-gpu-backport` branch. The default `main` branch is used for Testnet 116.

The node exposes `mfc_powWork` and `mfc_submitPowSeal` through its local JSON-RPC server. Start it with a payout account and `--pow-mining-threads 0` to disable local CPU hashing while retaining block proposal and external mining:

```bash
solochain-template-node --validator \
  --pow-payout-account FOUNDER_PAYOUT_ADDRESS \
  --pow-mining-threads 0 \
  --rpc-port 10091 \
  # remaining chain, database and bootnode options
```

Run the CUDA miner continuously against that node:

```bash
mining/mfcoin-cuda-miner --rpc http://127.0.0.1:10091
```

The miner fetches a new `bestHash`, `preHash` and target after every short kernel launch and waits for the supplied `notBefore` timestamp. The node rejects seals submitted for an outdated parent. The payout account is selected only on the node; the CUDA process does not need a seed, private key or wallet password. Use plain HTTP only on localhost or another trusted private network. Without `--seconds`, online mode runs continuously and reconnects after RPC errors.

For PM2 on the office host:

```bash
pm2 start /opt/mfcoin-gpu-miner/mfcoin-cuda-miner \
  --name mfc116-gpu-miner --time -- \
  --rpc http://127.0.0.1:10091
pm2 save
```

## Office RTX 4090 measurement

The 300.010-second sustained benchmark completed 5,190,467,977,216 hashes at **17.301 GH/s**. All eight OpenSSL comparisons passed. During the run the GPU reached 74 °C, drew approximately 449 W, and sustained 2730–2760 MHz at 95–100% utilization.
