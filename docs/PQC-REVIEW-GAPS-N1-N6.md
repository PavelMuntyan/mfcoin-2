# PQC follow-up: open gaps N1, N2, N3 and N6

Date: 2026-12-14. Branch `pqc-gaps` (from `pqc-on-125` `2c2e71d`, the commit in the re-review package; that
branch is unchanged). Wallet: `mfcoin-wallet` branch `pqc-wallet-gaps` (from `pqc-wallet` `67542a0`).
The gap texts are in the package, `verdicts.md`, section "Gaps".

## N1. The first half of the hybrid check runs before the cheap checks

`CheckPqcSignature::validate` encodes the call, hashes the message and writes the pending record before
`CheckNonce`, `CheckWeight` and the fee check. Measured with two new benchmarks in
`pallets/pqc-keys/src/benchmarking.rs`, call length `l` from 0 to 3,932,160 bytes (3.75 MiB, the normal-class
share of a 5 MiB block), compiled Wasm, Apple M2 Pro, 20 steps, 10 repeats:

| Benchmark | l = 0 | l = 3.75 MiB | Slope |
|---|---|---|---|
| `check_pqc_record` (first half of the hybrid check) | 8 µs | 4,303 µs | 1.09 ns/byte |
| `blake2_baseline` (BLAKE2-256 of the same bytes) | 1 µs | 3,692 µs | 0.94 ns/byte |

Every signed transaction longer than 256 bytes already has its payload hashed once for the Sr25519 check before
any extension runs. A hybrid transaction adds about one more hash of the call (1.16× the baseline per byte) before
the cheap checks. The cost is linear in the length that the sender must transmit; there is no amplification
comparable to the ML-DSA verification, which stays after the cheap checks.

Open point for the review: the extension weight (`check_hybrid`, 452 µs on the reference machine) does not
grow with the call length. For an included 3.75 MiB hybrid call the first half is under-counted by about 4 ms on
this machine (more on the reference machine). The length fee charges those bytes. A per-byte term
(`check_hybrid + l × slope`) would make the weight exact; we have not added it, because L05 discussed a per-byte
weight and the reviewer may prefer either way.

## N2. A failed hybrid transaction inside a block

New runtime test `n2_a_failed_hybrid_transaction_leaves_nothing_for_the_rest_of_the_block`
(`runtime/src/configs/mod.rs`). Fully signed extrinsics go through `Executive::apply_extrinsic` inside a storage
transaction that is rolled back unless the extrinsic applied, as `sc-block-builder` does:

1. A hybrid transaction with a stale nonce: `CheckPqcSignature` records the check, `CheckNonce` refuses it.
   After the rollback no record is left.
2. The next legacy transaction of another account in the same block is applied.
3. A valid hybrid transaction of the same account is applied.
4. Without the rollback the record survives and the next legacy transaction is refused with `BadProof`: the
   leftover fails closed.

Two independent checks refuse the leftover: `CheckPqcSignature::prepare` and the signer comparison in
`VerifyPqcSignature`. Mutation check: removing the `prepare` refusal alone keeps the test green (the signer
comparison still refuses); removing both makes it fail. Removing only the signer comparison was not tried.

## N3. Future-nonce hybrid transactions

`CheckNonce` accepts a future nonce, so such a transaction is verified (ML-DSA) on entry to the pool and pays
only if it is ever included. The bound comes from the pool (`sc-transaction-pool` 44.1.0, as used by the node):

- the future queue holds `pool_limit / 10` transactions and `pool_kbytes / 10` bytes: 819 transactions and
  2 MiB with the defaults (`--pool-limit 8192`, `--pool-kbytes 20480`);
- a hybrid transaction is about 3.45 KB, so about 600 fit;
- each needs a bound hybrid account (0.2075 MFC deposit) with enough balance for the fee at the current state,
  and a valid Sr25519 signature by that account.

Per byte the sender must transmit, a hybrid transaction costs the node less verification than a legacy one:
452 µs / 3,450 bytes ≈ 131 ns/byte, against about 45 µs / 150 bytes ≈ 300 ns/byte for Sr25519 (reference
machine). A sender limited by bandwidth gets more CPU work per byte from legacy transactions. Each pool
revalidation repeats the verification for transactions that stay in the pool; that is the same for Sr25519 and
bounded by the same queue sizes. We propose no change; rejecting future nonces for hybrid accounts would be a
pool-level change with its own costs.

## N6. Wallet pre-bind rights (H05)

`mfcoin-wallet` `pqc-wallet-gaps` `7ec2be9`, `3790bc1`:

- account ids are compared as 32-byte keys whatever form the wallet stored (hex of either case, mfcx/tmfcx, SS58);
- the asset, approval and multisig maps are read in pages of 500, up to 20,000 entries each; a scan stopped by
  the bound reports how many entries were checked;
- pending multisig operations the account approved are listed;
- end-to-end check against a local node running runtime 126 (`scripts/pqc-prebind-devnet.mjs`): 623 assets over
  several pages, all four roles, issuer and freezer only, an outgoing approval (an incoming one is not listed), a
  pending multisig approval (another multisig is not listed): `WALLET_PREBIND_OK 13/13`.

Not covered on a real chain: proxies, because runtime 126 has no proxy pallet (the wallet reports them as "not
checked"; the mocked test covers detection), and the 20,000-entry bound (mocked test only).
