# Specification 11.3: binding ML-DSA keys and hybrid transactions

- Status: **Draft**, 2026-12-08. For review before the Testnet migration. Nothing here is deployed.
- Builds on:
  - [PQC-ROADMAP.md](PQC-ROADMAP.md): account model, binding, hybrid first;
  - [PQC-DECISION-11.2.md](PQC-DECISION-11.2.md): ML-DSA-65 verified by `fips204` 0.5.0.
- Prototype: `pallets/pqc-keys` on a local development network. Results are in section 11.

## 1. Goals and non-goals

Goals:
- An existing account keeps its 32-byte account ID and address.
- It can bind one ML-DSA-65 public key with a transaction signed by its Sr25519 key.
- From then on, every signed transaction from that account must carry **both** a valid Sr25519 signature and a valid
  ML-DSA signature. This is the hybrid state.
- After binding, a classical-only attacker cannot move funds or downgrade the account. That includes a future
  attacker who can forge Sr25519 signatures.

Non-goals for 11.3:
- PQC-only accounts and their derived account IDs;
- SLH-DSA governance keys;
- GRANDPA or BABE/Aura session keys;
- the reward relayer's own key.

These later stages reuse the storage format defined here.

## 2. Account states

| State | Meaning | How it is entered |
|---|---|---|
| `Legacy` | No PQC key. Sr25519 only, as today. | Default. After an unbind completes. |
| `Hybrid` | A PQC key is bound. Every signed transaction needs both signatures. | `bind_pqc_key` succeeds. |
| `PqcOnly` | Reserved. Encoded value exists; the runtime rejects it in 11.3. | Not reachable. |

The state is not stored separately: `Legacy` means no entry in `PqcKeys`; `Hybrid` means an entry exists.

## 3. Storage

```rust
#[pallet::storage]
pub type PqcKeys<T> = StorageMap<_, Blake2_128Concat, T::AccountId, PqcKeyRecord<T>>;

#[pallet::storage]
pub type PendingUnbind<T> = StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>>;

pub struct PqcKeyRecord<T> {
    pub scheme: PqcScheme,            // u8 enum, see section 5
    pub public: PqcPublicKey,         // enum, MlDsa65([u8; 1952])
    pub bound_at: BlockNumberFor<T>,
    pub deposit: BalanceOf<T>,
}
```

- The public key is stored once. Later transactions refer to it through the signer's account ID and never repeat it.
- At most one key per account. Rotation replaces it in one transaction.
- A record is about 1,990 bytes of state.

### Deposit

The binder pays a refundable deposit through `fungible::hold` with `HoldReason::PqcKey`:

```
deposit = PqcKeyDepositBase + PqcKeyDepositPerByte × encoded record length
```

- Proposed values reuse the asset-metadata rates already in the runtime: base 10 × ED = 0.01 MFC, and 100 µMFC per
  byte.
- With these values, the deposit is about 0.21 MFC.
- The deposit is released when the key is unbound.

## 4. Calls

All calls are in `pallet_pqc_keys`.

| Call | Origin and signatures | Effect |
|---|---|---|
| `bind_pqc_key(public, proof)` | Signed. The account must be `Legacy`, so Sr25519 alone is enough. | Checks the proof of possession, holds the deposit, stores the record. The account becomes `Hybrid` from the next transaction. |
| `rotate_pqc_key(public, proof)` | Signed. The account is `Hybrid`, so the transaction also carries an ML-DSA signature by the **old** key. | Replaces the key. Checks the proof for the new key. Adjusts the deposit. |
| `unbind_pqc_key()` | Signed, `Hybrid`, so it carries an ML-DSA signature by the current key. | Removes the record and releases the deposit. The account returns to `Legacy`. |
| `request_unbind()` | Signed. Sr25519 only is enough, as an exception for a lost PQC key. | Records `now + UnbindDelay` in `PendingUnbind`. |
| `cancel_unbind()` | Signed, hybrid. | Removes the pending request. |
| `finish_unbind()` | Signed. Sr25519 only is enough. Allowed only after the delay. | Like `unbind_pqc_key`. |

`request_unbind` is the recovery path for a lost PQC key. A classical-only attacker can also use it. The delay is
therefore long: `UnbindDelay` = 30 days, 432,000 blocks. Every request emits an event, so wallets and the Report app
can warn the owner, who cancels with a hybrid transaction. This is the one place where hybrid protection reduces to
"Sr25519 plus an attentive owner". The trade-off needs explicit review.

During a pending unbind, the account stays `Hybrid`.

### Proof of possession

`proof` is an ML-DSA-65 signature made with the new key over:

```
ctx = "mfcoin/pqc-bind/v1"
msg = SCALE(genesis_hash, account_id, public)
```

It prevents binding a key the account does not hold, for example because of a wallet bug, which would lock the
account until a 30-day unbind. The genesis hash stops a proof from being replayed on Testnet, Main Net or a fork with
a different genesis.

## 5. Encoding and versioning

```rust
#[repr(u8)] enum PqcScheme { MlDsa65 = 1 }                  // 0 is never used; 2.. reserved
enum PqcPublicKey { MlDsa65([u8; 1952]) }                    // SCALE index 0
enum PqcSignature { MlDsa65([u8; 3309]) }                    // SCALE index 0
```

- Fixed-size arrays: there is no length prefix to malleate, and decoding a wrong length fails in SCALE before any
  cryptography runs.
- A new scheme adds an enum variant and a `PqcScheme` value. Old variants are never reused.
- Every message signed with ML-DSA uses the external, pure ML-DSA interface with a context string of the form
  `mfcoin/<purpose>/v<n>`. Different purposes can therefore never verify each other's signatures.

## 6. Hybrid transactions

### Where the PQC signature travels

A new transaction extension `CheckPqcSignature<T>`:

```rust
pub struct CheckPqcSignature<T>(pub Option<PqcSignature>, PhantomData<T>);
// explicit data: Option<PqcSignature>; implicit data: ()
```

Its position in `TxExtension` is directly after `AuthorizeCall`, before `CheckNonZeroSender`. That position matters:
- A transaction extension sees an *inherited implication*: the call plus the explicit and implicit data of every
  extension after it.
- That data includes:
  - the spec and transaction versions;
  - the genesis hash;
  - the era and its block hash, so mortality is covered;
  - the nonce;
  - the tip;
  - the metadata hash.
- So the PQC signature covers exactly what the roadmap requires: genesis, nonce, mortality and call data.

### What is signed

```
ctx = "mfcoin/tx/v1"
msg = blake2_256(SCALE(account_id, inherited_implication))
```

The Sr25519 signature is unchanged. It signs the full payload, including the explicit data of `CheckPqcSignature`.
So the classical signature commits to the PQC signature, and the PQC signature commits to everything else.

Wallet signing order:
1. Build the call and the extension values.
2. Sign `msg` with ML-DSA.
3. Put the signature into `CheckPqcSignature`.
4. Sign the payload with Sr25519.

### Validation rules

In `validate`, which runs in the transaction pool and again in the block:
1. Unsigned transactions and inherents: the extension does nothing.
2. Signed origin `who`:
   - No `PqcKeys[who]` and `None`: valid, legacy.
   - No `PqcKeys[who]` and `Some(_)`: **invalid** (`BadProof`). This stops paying for verification nobody needs, and
     stops clients from believing they are protected.
   - `PqcKeys[who]` and `None`: **invalid** (`BadProof`), except for the calls `request_unbind` and `finish_unbind`.
   - `PqcKeys[who]` and `Some(sig)`: the scheme of `sig` must match the record. The signature must verify. Otherwise
     the transaction is **invalid** (`BadProof`).
3. Verification failure is never a panic or a dispatch error. Invalid transactions do not enter a block and pay no
   fee. That matches how an invalid Sr25519 signature is treated today.

Denial of service: verification runs before fees are withdrawn. It is reachable only by someone who can produce the
account's valid Sr25519 signature, because the Sr25519 check comes first and covers the PQC bytes. Its cost, about
150 µs per transaction, is bounded by the pool's per-account limits, like any other signed transaction.

### Proxies, multisig and utility batches

- A hybrid account protects only transactions **it signs**.
- `pallet_proxy` and `pallet_multisig` calls are signed by the proxy or by a signatory, and those accounts' own states
  apply.
- A hybrid account that keeps a legacy proxy with transfer rights is only as strong as that proxy.
- Wallets must warn about this. The `bind_pqc_key` documentation must state it.

## 7. Weights and fees

- `CheckPqcSignature::weight()` returns:
  - `None`: one storage read, the `PqcKeys` lookup;
  - `Some`: one read plus `verify_ml_dsa_65`, from benchmarks.
- The fee then follows the existing model:
  - `LengthToFee` = 10 µMFC per byte;
  - `WeightToFee` = 1% of `ref_time` in picoseconds.

| | Bytes added | Length fee | CPU, prototype benchmark |
|---|---|---|---|
| Legacy transaction | 1, the `None` tag | 0.00001 MFC | 1 read |
| Hybrid transaction | 3,311 | 0.0331 MFC | 1 read + verification |
| `bind_pqc_key` | about 5,265: key + proof | 0.0527 MFC + 0.21 MFC held deposit | 1 verification + 1 write |

At these rates, the length fee dominates. A hybrid transfer costs about 0.035 MFC instead of about 0.0015 MFC.
Discounting PQC bytes is possible but **not proposed**: the 3.3 KB are real bandwidth and archive cost. The fee review before the public Testnet stage, 11.5, decides.

## 8. Limits

- Block length: 5 MiB, 75% normal → about 3.75 MiB for normal transactions, so about 1,100 hybrid transactions per
  block by length.
- CPU: verification weight already limits how many fit by weight. The prototype benchmark gives the number.
- No separate per-block cap on PQC signatures is proposed. If the benchmarks show that weight underestimates
  verification on slower validators, a `MaxPqcVerificationsPerBlock` limit can be added through `CheckWeight`-style
  accounting.
- Maximum context length: fixed strings, all under 32 bytes, well below the 255-byte ML-DSA limit.

## 9. Compatibility and rollout

Adding an extension with explicit data changes the extrinsic format for **every** signed transaction, including legacy
ones, which now carry one `0x00` byte. Therefore:
- `transaction_version` goes from 1 to 2 in the same runtime.
- Every client must learn the extension **before** that runtime is enacted:
  - polkadot.js scripts (`runtime122.mjs`, `cancel-stale-multisig.mjs` and others) register `CheckPqcSignature` with
    the explicit type `Option<PqcSignature>`;
  - the wallet `mfcoin-wallet` encodes `None` until hybrid support lands;
  - the reward relayer, which uses subxt, gets a custom extension type in its config;
  - the explorer and the Report app decode the new extension.
- Clients that do not update produce invalid transactions after the upgrade. This is a coordinated breaking change, like
  the 117→122 relayer swap, and gets the same checklist.

Order:
1. Testnet only, the 14-day rule;
2. Main Net with bind disabled through a governance flag `BindingOpen = false`;
3. then open binding.

The extension exists from step 2, so the format change and the security change are separated.

### Considered and rejected: a wrapper call

`pqc_keys::hybrid(nonce, call, signature)` would carry the PQC signature inside a call. That keeps the extrinsic
format unchanged for legacy clients. However:
- the wrapper cannot see the transaction's nonce, era or genesis, so it has to repeat and recheck them;
- the PQC signature would not cover the tip or the mortality.

The extension design covers everything by construction. The roadmap requires that.

## 10. Failure modes and fallback

- **Verification bug found after accounts are hybrid.**
  - Governance sets `BindingOpen = false`, which stops new bindings.
  - If the bug makes verification *reject* valid signatures, a governance call can switch the verifier to the second
    implementation, `libcrux`, compiled into the runtime only for that purpose. That is a runtime upgrade.
  - If it makes verification *accept* forgeries, hybrid accounts still have Sr25519, which is not broken today.
- **Lost PQC key:** `request_unbind`, then wait 30 days.
- **Lost Sr25519 key:** as today, the account is lost. Hybrid does not add recovery.

## 11. Prototype results

The prototype is in `pallets/pqc-keys`, on a local `--dev` network. It implements:
- the storage and calls in section 4, without the unbind delay calls;
- the extension in section 6.

The numbers will be filled in after the benchmarks.

## 12. Open questions for review

1. Is the 30-day `request_unbind` path an acceptable recovery trade-off, or should a lost PQC key need governance?
2. Should the binding transaction also commit to the current Sr25519 public key, in case account IDs and keys
   diverge in a later PQC-only stage?
3. Fee: no discount on PQC bytes, as proposed, or a reduced rate for the first year?
4. Should `Some(sig)` on a legacy account be invalid, as proposed, or ignored?
