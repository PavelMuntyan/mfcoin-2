# Specification 11.3: binding ML-DSA keys and hybrid transactions

- Status: **1.2**, 2026-12-15. It applies the follow-up reviews of version 1.1 (2026-12-14): the reviewer's remarks
  PQC-V11-01 to -05 and the conditions of the independent audit; section 15 lists the changes. Version 1.1
  (2026-12-13/14) applied the independent review of version 1.0 (2026-12-12); section 14 lists every finding and how
  it was resolved. Version 1.0 replaced the draft of 2026-12-08 with the measured weights, the
  lost-key recovery and the rollout order after runtime 123. Nothing here is deployed.
- Builds on:
  - [PQC-ROADMAP.md](PQC-ROADMAP.md): account model, binding, hybrid first;
  - [PQC-DECISION-11.2.md](PQC-DECISION-11.2.md): ML-DSA-65 verified by `fips204` 0.5.0.
- Prototype: branch `pqc-on-125-v11`, commit `0cd56a3` (version 1.2, on top of runtime 125, spec 126),
  `pallets/pqc-keys`; the readiness record for Testnet 2 is `docs/PQC-126-READINESS.md` on the same branch. Version 1.1
  was reviewed at `pqc-on-125` `2c2e71d`. Version 1.0
  was reviewed at `pqc-on-122` `54e21cb`. Results are in section 11. Section 13 lists what must be done before the
  Testnet stage.

## 1. Goals and non-goals

Goals:
- An existing account keeps its 32-byte account ID and address.
- It can bind one ML-DSA-65 public key with a transaction signed by its Sr25519 key.
- From then on, every signed transaction from that account must carry **both** a valid Sr25519 signature and a valid
  ML-DSA signature. This is the hybrid state.
- After binding, a classical-only attacker cannot move funds or downgrade the account. That includes a future
  attacker who can forge Sr25519 signatures.

Exceptions, both deliberate (section 4):
- The lost-key recovery path. With recovery switched on (the default), the Sr25519 key alone can request an unbind
  and, if the owner does not cancel it with a hybrid transaction within 30 days, finish it. The account then returns
  to `Legacy`. So the guarantee above holds only for an owner who watches for recovery requests, or who has switched
  recovery off with `set_recovery_allowed(false)`. The Sr25519 key alone gets no other valid transaction: the two
  recovery calls are valid only when they would succeed, as top-level calls, and are then feeless, so they cannot
  spend the balance.
- `set_binding_closed`, a governance call, stops new bindings; it does not touch bound keys.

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

// 1.1
#[pallet::storage]
pub type RecoveryDisabled<T> = StorageMap<_, Blake2_128Concat, T::AccountId, ()>;
#[pallet::storage]
pub type NextUnbindRequest<T> = StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>>;
#[pallet::storage]
#[pallet::whitelist_storage]
pub type OuterSigner<T> = StorageValue<_, T::AccountId>;   // set only while a transaction dispatches

pub struct PqcKeyRecord<T> {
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
- With these values, the deposit is 0.2075 MFC, as measured in the prototype.
- The deposit is released when the key is unbound.

## 4. Calls

All calls are in `pallet_pqc_keys`.

| Call | Origin and signatures | Effect |
|---|---|---|
| `bind_pqc_key(public, proof)` | Signed. The account must be `Legacy`, so Sr25519 alone is enough. | Checks the proof of possession, holds the deposit, stores the record. The account becomes `Hybrid` from the next transaction. |
| `rotate_pqc_key(public, proof)` | Signed. The account is `Hybrid`, so the transaction also carries an ML-DSA signature by the **old** key. | Replaces the key. Checks the proof for the new key. Adjusts the deposit. |
| `unbind_pqc_key()` | Signed, `Hybrid`, so it carries an ML-DSA signature by the current key. | Removes the record and releases the deposit. The account returns to `Legacy`. |
| `request_unbind()` | Signed. Sr25519 only is enough, as an exception for a lost PQC key. Valid only when it would succeed; then feeless. | Records `now + UnbindDelay` in `PendingUnbind`. |
| `cancel_unbind()` | Signed, hybrid. | Removes the pending request and starts the cooldown. |
| `finish_unbind()` | Signed. Sr25519 only is enough. Valid only once the delay has passed; then feeless. | Like `unbind_pqc_key`. |
| `set_recovery_allowed(allowed)` (1.1) | Signed, hybrid. | `false` switches the recovery path off for the account and cancels a pending request; `true` switches it back on. |

`request_unbind` is the recovery path for a lost PQC key. A classical-only attacker can also use it. The delay is
therefore long: `UnbindDelay` = 30 days, 432,000 blocks. Every request emits an event, so wallets and the Report app
can warn the owner, who cancels with a hybrid transaction. This is the one place where hybrid protection reduces to
"Sr25519 plus an attentive owner". The trade-off needs explicit review.

During a pending unbind, the account stays `Hybrid`.

Rules, as implemented on `pqc-on-125` (version 1.1):
- The Sr25519-only exception applies to `request_unbind` and `finish_unbind` **as the top-level call only**. Wrapped in
  `multisig`, a proxy or any other call, they need the ML-DSA signature like everything else. The extension checks
  the outer call, so a wrapper cannot smuggle another call past it.
- `cancel_unbind` is hybrid. So are `rotate_pqc_key` and `unbind_pqc_key`, and both also remove a pending request. A
  rotation after an attacker's request would otherwise let the attacker finish against the new key.
- `request_unbind` needs a bound key, recovery switched on, no pending request and no running cooldown
  (`NotBound`, `RecoveryDisabled`, `UnbindPending`, `UnbindCooldown`).
- Without a PQC signature, the extension accepts `request_unbind` and `finish_unbind` only when the dispatch would
  succeed (`Pallet::request_allowed`, `Pallet::finish_due`); otherwise they are invalid (`BadProof`). When they are
  valid they are also feeless, through `pallet_skip_feeless_payment` around `ChargeTransactionPayment`. So the
  Sr25519 key alone gets exactly one valid transaction per recovery step, which costs the account nothing: it cannot
  spend the balance on fees or tips, and it cannot front-run the owner's top-ups (review finding C01). A hybrid
  `request_unbind` or `finish_unbind` follows the same feeless rule.
- After a cancellation (by `cancel_unbind`, a rotation or `set_recovery_allowed(false)`), the next request waits
  `UnbindCooldown` = 7 days (devnet: 10 blocks). An attacker can therefore make the owner cancel at most once a week
  (finding M01).
- `set_recovery_allowed(false)` is for cold storage and exchanges. With it, a lost PQC key cannot be recovered at
  all: the account stays hybrid. It also cancels a pending request and starts the cooldown, like `cancel_unbind`
  (since 1.2, PQC-V11-02; 1.1 removed the request without the cooldown). Unbinding clears the flag and the cooldown.
  Governance signers keep recovery on (section 14, M02): for them a lost key must stay recoverable, and their
  requests are watched by the other signers.
- Every call of the pallet except `set_binding_closed` must come from the account that signed the transaction:
  `CheckPqcSignature` records the signer in `OuterSigner` during dispatch, and the call compares it with its origin
  (`MustBeDirectSigner`). A multisig, a proxy or a `Utility::as_derivative` account is a different account and is
  refused, so it cannot bind a key that would never be checked, and a proxy cannot unbind or rotate the real
  account's key (finding H03). A direct `Utility::batch` keeps the signer's origin and works.
- Events: `UnbindRequested { who, executable_at }`, `UnbindCancelled { who }`, and `KeyUnbound { who }` when the
  unbind finishes.
- No deposit for `PendingUnbind`: only a bound account can request, so there is at most one entry per deposit.
- `UnbindDelay` is 30 days (`30 * DAYS`). Devnet builds with `devnet-fast-governance` use 20 blocks.
- The rollback cleanup migration clears the whole pallet prefix, so it removes pending requests too.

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
enum PqcPublicKey { MlDsa65(BoundedVec<u8, ConstU32<1952>>) }   // SCALE index 0
enum PqcSignature { MlDsa65(BoundedVec<u8, ConstU32<3309>>) }   // SCALE index 0
```

- **Not fixed-size arrays.** The first prototype used `[u8; 3309]`. polkadot.js then refused to initialise against the
  runtime metadata at all: "Only support for [Type; <length>], where length <= 2048". That would break every wallet,
  explorer and script, including those that never touch PQC.
- A bounded vector costs a 2-byte compact length prefix. Verification accepts only the exact FIPS 204 length, so a
  valid key or signature still has exactly one encoding.
- The scheme is the enum variant. A separate `PqcScheme` field is not needed.
- A new scheme adds an enum variant. Old variants are never reused.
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

The verification itself runs later (finding H02). `CheckPqcSignature` only computes the message and records the
check in a transient storage value, `PendingPqcVerification`. A second extension, `VerifyPqcSignature<T, S>`, wraps
the fee payment (`SkipCheckIfFeeless<ChargeTransactionPayment>`) and verifies the recorded check after the wrapped
extension has validated. The wrapper has the identifier, encoding, implicit data and metadata of the wrapped
extension, so clients see the same extension list and sign the same bytes as before, and `transaction_version` does
not change:

```
AuthorizeCall, CheckPqcSignature, CheckNonZeroSender, CheckSpecVersion, CheckTxVersion, CheckGenesis,
CheckEra, CheckNonce, CheckWeight, VerifyPqcSignature<SkipCheckIfFeeless<ChargeTransactionPayment>>,
CheckMetadataHash, WeightReclaim
```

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
   - No `PqcKeys[who]` and `Some(_)`: **invalid** (`BadProof`), in the pool and in a block alike. Version 1.0 kept such
     a transaction in the pool's future queue behind a `("pqc-bound", who)` tag; the review showed that one account
     could then fill the future queue and push unverified signatures into the ready queue for free (finding H01).
     The tag is gone. A wallet switches to hybrid transactions only after its binding is final, and after a reorg
     that retracts the binding it resubmits the binding first.
   - `PqcKeys[who]` and `None`: **invalid** (`BadProof`), except for top-level `request_unbind` and `finish_unbind`
     when they would succeed (section 4).
   - `PqcKeys[who]` and `Some(sig)`: `CheckPqcSignature` records the account, its key, the message and `sig` in
     `PendingPqcVerification`. `VerifyPqcSignature` takes the record before the payment check and verifies it only
     after the versions, genesis, era, nonce, weight and fee checks have passed; the signer must be the same
     account, the scheme of `sig` must match the key and the signature must verify. Since 1.2 (PQC-V11-05),
     `CheckPqcSignature` first removes any record left in the same storage overlay, and taking the record before the
     payment check means a refusal there leaves nothing behind either: a check can never reach another
     transaction. Otherwise the transaction is **invalid** (`BadProof`). A transaction that
     an earlier check refuses is refused with that check's error and costs no ML-DSA verification.
   - `prepare` refuses (`BadProof`) a transaction whose check is still pending, so a runtime that placed
     `CheckPqcSignature` without `VerifyPqcSignature` applies no hybrid transaction at all. `on_finalize` clears the
     value as well.
3. For every signed transaction, `prepare` writes the signer to `OuterSigner` and `post_dispatch` removes it; the
   pallet's `on_finalize` removes it as well. The extension weight includes both writes.
4. Verification failure is never a panic or a dispatch error. Invalid transactions do not enter a block and pay no
   fee. That matches how an invalid Sr25519 signature is treated today.

Denial of service (finding H02): the verification is reachable only by someone who can produce the account's valid
Sr25519 signature, because the Sr25519 check comes first and covers the PQC bytes, and only for a transaction that
already passed every cheap check, including the check that the account can pay the fee. A stale nonce, a wrong era or
genesis, an over-weight call or an account without funds is refused before the verification. Version 1.0 verified
first and relied on the pool's per-account limits; the review showed that invalid transactions then cost a
verification for free. What remains is the cost of transactions that are valid and pay their fee, which the fee for
`check_hybrid` covers (section 7), with one bounded exception: a hybrid `request_unbind` or `finish_unbind` is
feeless when valid, so its verification is not paid. It is valid only when the call would succeed, so one account
gets at most one such transaction per recovery step: one request per 7-day cooldown, one finish per 30-day delay.

### Proxies, multisig and utility batches

- A hybrid account protects only transactions **it signs**. The calls of `pallet_pqc_keys` itself accept only the
  transaction's own signer (section 4), so these paths cannot bind, rotate or unbind a key.
- `pallet_proxy` and `pallet_multisig` calls are signed by the proxy or by a signatory, and those accounts' own states
  apply.
- A hybrid account that keeps a legacy proxy with transfer rights is only as strong as that proxy.
- Wallets must warn about this. The `bind_pqc_key` documentation must state it.
- Delegated rights created **before** binding also stay classical (finding H05). Before or right after binding, the
  owner should check and, where needed, revoke them: `pallet_assets` approvals (`approve_transfer`), the `admin`,
  `issuer` and `freezer` roles of assets the account owns, and pending `pallet_multisig` operations it approved
  (`cancel_as_multi`). When the wallet offers binding it explains this and lists the proxies, asset roles and asset
  approvals it finds; pending multisig operations are covered by the notice only, because chain storage does not
  index them by signer.
- Runtime 123 adds `pallet_utility`. A batch is one extrinsic signed by the account itself, so the outer extrinsic
  carries the ML-DSA signature and every call inside it is covered. The Sr25519-only exception for `request_unbind`
  and `finish_unbind` does not apply inside a batch (section 4).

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
| Hybrid transaction | 3,313 | 0.0331 MFC | 1 read + verification |
| `bind_pqc_key` | whole extrinsic 5,375 in the prototype: key + proof | 0.054 MFC + 0.2075 MFC held deposit | 1 verification + 2 writes |

Weights in the runtime come from the reference validator machine, Node 1 (Intel Xeon E3-1240 v3, the Main Net
validator 1 host), measured on 2026-12-14 with the worst cases (pending recovery request, signed governance origin,
both halves of the H02 check). It is slower than every other machine measured (CI runners with AMD EPYC 7763, 9V45
and 9V74 processors, the earlier Apple M2 Pro run) on every call, so it sets each weight. Storage counts are the larger
of the benchmark and a count from the code:

| Call or check | Weight, `ref_time` | Storage |
|---|---|---|
| `check_hybrid` (both halves, H02) | 452 µs | 2 reads, plus 4 writes of transient values |
| `check_legacy` | 6 µs | 2 reads, plus 2 writes of a transient value |
| `bind_pqc_key` | 580 µs | 4 reads, 2 writes |
| `rotate_pqc_key` (with a pending request) | 502 µs | 4 reads, 4 writes |
| `unbind_pqc_key` (with a pending request) | 96 µs | 3 reads, 6 writes |
| `set_binding_closed` (governance account) | 19 µs | 1 read, 1 write |
| `request_unbind` | 35 µs | 4 reads, 1 write |
| `cancel_unbind` | 29 µs | 1 read, 2 writes |
| `finish_unbind` | 116 µs | 3 reads, 5 writes |
| `set_recovery_allowed` (1.2: also starts the cooldown) | 40 µs (Node 1: 39.7 µs) | 2 reads, 3 writes |

The transient values are `OuterSigner` (set and cleared for every signed transaction) and, for a hybrid transaction,
`PendingPqcVerification`; the extra read is the stale-record check of 1.2. The two recovery calls are feeless when
valid (section 4).

At these rates, the length fee dominates. A hybrid transfer costs about 0.035 MFC instead of about 0.0015 MFC.
**Decided (11.5, 2026-12-15): no discount.** A hybrid transaction pays the full length fee for its 3.3 KB, which are
real bandwidth and archive cost. Any change to the fee is a later runtime decision of its own.

## 8. Limits

- Block length: 5 MiB, 75% normal → about 3.75 MiB for normal transactions, so about 1,138 hybrid transactions per
  block by length.
- Weight: with the reference-machine weights (452 µs for `check_hybrid`), **weight binds first**. Measured on the
  1.2 candidate (`0cd56a3`, 2026-12-15, `pqc-devnet-fill.mjs`, 3,000 hybrid remarks of 3,454 bytes): 1,000 per block,
  3,373 KiB, below the length limit. The audit's estimate was about 1,017. A legacy remark padded to the same size
  still fills 1,139 per block by length. Version 1.1 said length binds first; that held for the earlier CI weights.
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
1. Testnet 2 (public since 2026-12-09), after every client above is released, for at least 14 days;
2. Main Net with binding closed from the first block. `BindingClosed` defaults to `true` (a `type_value` default),
   so no migration is needed: FRAME sets the storage version of a newly added pallet before any runtime migration
   runs, so a migration could not do it anyway. Storage version 1 is declared;
3. then governance opens binding with `set_binding_closed(false)`.

Runtime numbers: the devnet rehearsals in section 11 used spec versions 123 and 124 as labels. On the real networks,
runtime 122 reaches Main Net at block 228,294 (about 2026-12-14), and runtime 123 is a separate upgrade with audit
fixes, `pallet_utility` and a 1 s minimum block-timestamp period. The PQC pallet ships in a later runtime on top of
123, with its own spec version and `transaction_version` 2.

The extension exists from step 2, so the format change and the security change are separated.

### Considered and rejected: a wrapper call

`pqc_keys::hybrid(nonce, call, signature)` would carry the PQC signature inside a call. That keeps the extrinsic
format unchanged for legacy clients. However:
- the wrapper cannot see the transaction's nonce, era or genesis, so it has to repeat and recheck them;
- the PQC signature would not cover the tip or the mortality.

The extension design covers everything by construction. The roadmap requires that.

## 10. Failure modes and fallback

- **Verification bug found after accounts are hybrid.**
  - The governance multisig calls `set_binding_closed(true)` directly. It takes effect in the next block, with no
    timelock: the governance pallet cannot dispatch arbitrary Root calls, so the switch accepts the governance
    account as well as Root. New bindings stop; existing hybrid accounts keep working.
  - If the bug makes verification *reject* valid signatures, a governance call can switch the verifier to the second
    implementation, `libcrux`, compiled into the runtime only for that purpose. That is a runtime upgrade.
  - If it makes verification *accept* forgeries, hybrid accounts still have Sr25519, which is not broken today.
- **Rolling the runtime back to code without the pallet** (rehearsed, section 11). This is the last resort, because:
  - every bound account silently returns to Sr25519 only;
  - each binding deposit, 0.2075 MFC, stays reserved under a hold reason that the old runtime cannot decode, so it
    cannot be released;
  - the `PqcKeys` storage stays behind.
  A rollback runtime must therefore carry the one-off migration `pqc_cleanup::ClearPqcKeys` (branch
  `pqc-rehearsal-rollback`, `runtime/src/pqc_cleanup.rs`), and the change must be announced before it executes.
  - For each bound account, the migration removes the PQC entries from the raw `Balances::Holds`. It then unreserves
    the same amount through `pallet_balances`, which also drops the consumer reference. Finally it clears the
    `PqcKeys` prefix.
  - It runs in one block, about 3 reads and 3 writes per account. Count the bindings first; above a few thousand, use
    a multi-block migration.
  - Holds that do not parse as 2-byte reason + `u128` are left alone and counted.
  - Unit tests cover these cases: another pallet's hold on the same account is kept; unparsable holds are left alone;
    a second run does nothing.
- **Lost PQC key:** `request_unbind`, then wait 30 days. Not possible when the owner has switched recovery off.
- **Lost Sr25519 key:** as today, the account is lost. Hybrid does not add recovery.

## 11. Prototype results

The code is on two branches:
- `pqc-on-122` (current, `54e21cb`): the prototype ported onto the runtime 122 line, with the governance switch
  below. The upgrade rehearsal runs here.
- `pqc-keys-prototype`: the first version, on `main` (runtime 120 line). Kept for history.

Contents:
- `pallets/pqc-keys`: storage, `bind_pqc_key`, `rotate_pqc_key`, `unbind_pqc_key`, `set_binding_closed`, and the
  `CheckPqcSignature` extension, and the delayed-unbind recovery (`request_unbind`, `cancel_unbind`,
  `finish_unbind`).
- The extension is wired into the runtime directly after `AuthorizeCall`, with `transaction_version` 2.
- `scripts/pqc-devnet-e2e.mjs`: an end-to-end test on a local `--dev` node.

### Unit tests and benchmarks

24 tests pass with `runtime-benchmarks`, including the 9 benchmark tests. They cover:
- deposit and hold;
- a proof made for another account or with another key;
- double binding;
- closed binding;
- rotation and unbinding;
- the recovery unbind: the delay, the deposit release, cancelling by `cancel_unbind`, a rotation or an unbind, and
  which calls may skip the ML-DSA signature, in the pool and inside a block;
- legacy transactions on a hybrid account;
- a signature over another call, for another account, by another key or with another context;
- single-bit flips at 273 positions;
- a truncated signature.

### Weights

These are compiled Wasm measurements from the benchmark CLI: 50 steps, 20 repeats. The runtime uses the slower of the
two machines. **Neither is the reference validator machine;** version 1.1 replaces these with the Node 1 numbers
(section 7).

| Operation | Apple M2 Pro | AMD EPYC 9V74, 4 vCPU (GitHub runner) | Storage |
|---|---|---|---|
| `check_hybrid`: extension on a hybrid transaction | 204 µs | 352 µs | 1 read |
| `check_legacy`: extension on every other transaction | 3 µs | 4 µs | 1 read |
| `bind_pqc_key` | 265 µs | 438 µs | 4 reads, 2 writes |
| `rotate_pqc_key` | 221 µs | 381 µs | 2 reads, 1 write |
| `unbind_pqc_key` | 41 µs | 56 µs | 2 reads, 2 writes |
| For comparison: Sr25519 verification, native host function | 34.6 µs | 38.0 µs | — |

The x86 numbers come from workflow `pqc-weights.yml`, run 48138619546. It also ran the pallet tests and clippy.

- ML-DSA-65 verification inside the runtime costs 6 to 9 Sr25519 verifications.
  - A host function would make it native. That is a node change, so it goes through the release discipline of 11.1.
    For now, Wasm keeps the verifier inside the runtime artifact that governance enacts.
- Proof size: the `PqcKeys` read is estimated at 5,486 bytes, because a record can be 2,021 bytes. On a solochain
  this does not limit anything. It would matter as a parachain.

### Block fill, bandwidth and archive growth

`scripts/pqc-devnet-fill.mjs` ran on a local dev node with archive pruning. Each of the three phases submits 3,000
transactions from one sender:
- small legacy remarks;
- hybrid remarks;
- a control: legacy remarks padded to the hybrid size.

| | Legacy, 142 B | Hybrid, 3,454 B | Legacy padded to 3,451 B |
|---|---|---|---|
| Transactions per full block | 2,397, weight limit | 1,138, length limit 3.75 MiB | 1,139, length limit |
| Time to build a full block (M2 Pro) | 420 ms | 500 ms | 250 ms |
| Database growth per transaction, archive node | about 0.6 KB | about 6.6 KB | about 4.9 KB |

- **Length, not CPU, limits hybrid throughput.** A block fits the same number of hybrid transactions as legacy
  transactions of the same size.
- Verification doubles the time to build a full block of large transactions, to about 0.5 s.
- Archive growth: about 6.6 KB per hybrid transaction, about 11× a small legacy one. That is about 7.5 MB per full
  block of hybrid transactions. Database growth is measured on RocksDB and includes compaction noise.
- **Transaction pool finding, not PQC-specific.** In 4 of 7 phases with 3,000 large transactions from a single sender, the
  node's fork-aware pool silently dropped part of the burst. Every submission had returned success.
  - It happened to hybrid transactions in 3 of 5 runs and to the padded legacy control in 1 of 2.
  - The stuck remainder was 607 transactions. That matches the pool's 2 MiB future-queue limit (`--pool-kbytes`/10)
    at 3.4 KB per transaction. So a burst whose later nonces are validated before earlier ones overflows the future
    queue.
  - Small legacy transactions never hit this.
  - Consequence:
    - wallets, the relayer and exchanges must not assume a submitted large transaction is kept;
    - they should watch the transaction (`author_submitAndWatch`), or check the nonce and resubmit;
    - nodes that accept bulk hybrid traffic should raise `--pool-kbytes`.

### Finality stall, reorg and expiry on four nodes

`scripts/pqc-devnet-reorg.mjs` runs on `--chain local`, with PoW mining and four GRANDPA voters. A and B mine; C and D
only vote. Finality needs three voters.

| Check | Result |
|---|---|
| Alice binds a key; the block is finalized | pass |
| C and D stop: finality stalls at 2 of 4 voters, and a hybrid tx is still included | pass: included in #18, finalized stays #15 while best reaches #28 |
| C and D return: the block with the hybrid tx becomes final | pass |
| Partition by stopping nodes. Eve binds and sends a hybrid tx on fork A; B alone mines a longer fork | pass: fork A tip #31, fork B tip #47 |
| A restarts and reorgs onto fork B | pass |
| The pool re-includes the retracted `bind_pqc_key` on the new chain | pass: #48 (with the fix: #49) |
| The pool re-includes the retracted hybrid tx after it | before the fix: **nondeterministic**, dropped in one of two runs. With the fix: pass, #49, same block as the bind, after it |
| Mortal hybrid tx inside its era | accepted |
| Mortal hybrid tx after its era | rejected with 1010 "bad signature". This is the usual Substrate result for an expired era: the birth hash is no longer known, so the signed payload differs. |
| ML-DSA signature over another birth block hash | rejected, 1010 |

**Finding: a reorg can drop hybrid transactions that depend on a retracted binding.**

After the reorg, the pool revalidates the retracted hybrid tx against the new best block. If the re-included
`bind_pqc_key` is not yet in a block, the account is legacy there. Rule 2 in section 6, "no key and `Some(sig)`",
then returns **Invalid**, and the pool drops the transaction permanently.

The same happens if a wallet submits `bind_pqc_key` and its first hybrid transaction back to back, before the binding
is included.

Options, for the review:
1. **Wallet rule only.** Start signing hybrid transactions only after the binding is *final*. After a reorg, watch and
   resubmit. No runtime change, but every client must get it right.
2. **Pool dependency.**
   - `bind_pqc_key` provides the tag `("pqc-bound", who)`.
   - For "no key and `Some(sig)`", the extension returns a valid result that *requires* that tag instead of Invalid,
     and skips verification.
   - The pool then holds the hybrid tx in its future queue until a block contains the binding, then revalidates it
     with the key.
   - It costs one unverified, Sr25519-signed transaction per account in the future queue. That is the same exposure
     as any future-nonce transaction.
3. Treat "no key and `Some(sig)`" as **Future** without a tag. It is simpler, but the pool has no signal for when to
   retry.

Option 2 is recommended and is now implemented in the prototype (section 6):
- `bind_pqc_key` provides `("pqc-bound", who)`;
- a hybrid tx from an account without a key requires it in the pool;
- the same transaction is `BadProof` with `TransactionSource::InBlock`. A block author cannot include it unverified.

With the fix the four-node test is `REORG_OK`, 13 of 13 checks, in two runs on 2026-12-08: the retracted bind and
hybrid tx both come back in one block (#49, then #50), in nonce order. The test is the regression test for the fix. Unit tests cover the tags and the
InBlock check.

### End-to-end on a local dev node

`E2E_OK`, 2026-12-08, 9 of 9 checks, with the pool dependency from section 6:

| Step | Result |
|---|---|
| Legacy transaction from a legacy account | included, 115 bytes |
| `bind_pqc_key` | included, 5,375 bytes. `KeyBound`, deposit 0.2075 MFC held |
| Legacy transaction from the now hybrid account | rejected by the pool: 1010, bad signature |
| Hybrid transaction with a valid ML-DSA signature | included, 3,427 bytes |
| Hybrid transaction, one bit of the ML-DSA signature flipped | rejected, 1010 |
| Hybrid transaction, ML-DSA signature for another nonce | rejected, 1010 |
| Legacy account sending a PQC signature | accepted into the future queue, never included (it requires the binding tag) |
| Charlie's hybrid tx submitted *before* his `bind_pqc_key` | included after the binding, in a later block |
| Fee for a transfer, from `TransactionPaymentApi` | legacy: 147 bytes, 0.00148 MFC. Hybrid: 3,459 bytes, 0.0346 MFC, 23× |

The script builds extrinsics by hand. It therefore confirms the signed bytes independently of the runtime code:

```
msg = blake2_256(account ‖ 0x00 ‖ call ‖ era ‖ compact(nonce) ‖ compact(tip) ‖ metadata_mode
                 ‖ spec_version ‖ tx_version ‖ genesis ‖ era_block_hash ‖ metadata_hash_option)
```

The `0x00` is the extension version that the base implication carries for a v4 signed extrinsic. Wallets need exactly
this formula.

### Runtime upgrade and rollback on the runtime 122 line

`scripts/pqc-devnet-upgrade.mjs` on branch `pqc-on-122`. There are two `--dev` nodes: A mines and votes, B only
follows. The node binary and the genesis are runtime 122. All three runtimes are built with the devnet-only feature
`devnet-fast-governance`, which shortens the SetCode delay from two days to 10 blocks. Upgrades go through the real
path: a 2-of-3 governance multisig (Alice, Bob, Charlie) schedules `set_code`, and Dave, who has no special rights,
executes it.

`UPGRADE_OK`, 36 of 36 checks, 2026-12-08, commit `410dbfc`: the 28 checks below plus 8 for the lost-key recovery.
Earlier runs: 28 of 28 with the cleanup migration and the relayer, 24 of 24 without the relayer, 20 of 20 without the migration, and the scenario without
the governance switch passed twice.

| Step | Result |
|---|---|
| Governance schedules `set_code(123)`, 573 KB; `execute` before the delay | rejected, `DelayTooShort` |
| Dave executes after the delay | applied; A and B both switch to 123; finality continues |
| The PQC runtime on the unchanged runtime 122 node binary | works: no new host functions |
| A transaction signed on 122 and submitted after the upgrade | rejected, 1002 |
| A polkadot.js client that does not register `CheckPqcSignature` | cannot submit, 1002 |
| A client that registers it | legacy transfers and 2-of-3 multisig calls work |
| Eve binds a key and sends a hybrid transaction | included; her legacy transaction is rejected, 1010 |
| Governance closes bindings with one multisig call | in effect at once; Ferdie's bind fails; reopening works |
| Governance schedules `set_code(124)`, runtime 122's code; Dave executes | A and B switch to 124; finality continues |
| Eve after the rollback | sends Sr25519-only transactions again: protection gone |
| Eve's deposit after the rollback, without the migration | 0.2075 MFC still reserved; `Balances.Holds` no longer decodes |
| `PqcKeys` storage after the rollback, without the migration | left behind |
| With `ClearPqcKeys` in runtime 124 | deposit returned to free balance, reserved 0, no holds, consumers 0, `PqcKeys` prefix empty |
| The reward relayer from branch `pqc-on-122` on 122, 123 and 124 | finalizes releases on every runtime without a restart; it retried once at each upgrade |
| The deployed relayer source, started on 123 | cannot build any transaction: subxt `UnknownTransactionExtension(CheckPqcSignature)` |

Findings:
1. **Clients must upgrade before the runtime.** Any client that does not know `CheckPqcSignature` fails with an
   opaque 1002 (a decode trap), not a readable error. This includes wallets, the explorer, the reward relayer and
   governance scripts. Section 9's order, tooling first, is mandatory. Transactions signed before the upgrade are
   rejected too, as with any `transaction_version` bump.
2. Registering the extension in polkadot.js is enough for legacy accounts:
   ```js
   types: { PqcSignatureEnc: { _enum: { MlDsa65: 'Bytes' } } },
   signedExtensions: { CheckPqcSignature: { extrinsic: { pqcSignature: 'Option<PqcSignatureEnc>' }, payload: {} } }
   ```
   On a runtime without the extension it has no effect, so the same client works before and after the upgrade.
   - Done in mf-life: `MFC_API_OPTIONS` in `@mfcoin/mfc20/chain-options`, used by the SDK, the explorer and every
     script; a test fails if a new client skips it. On Main Net (spec 117) live blocks decode identically and fee
     estimates match, with and without it.
   - Done in the wallet: branch `pqc-extension-registration` of mfcoin-wallet, not released.
3. **The reward relayer (subxt 0.43) needed two changes.**
   - subxt refuses to build any transaction when the metadata has an extension it does not know and that carries
     data. The relayer now uses `MfcConfig`: Polkadot's configuration plus `CheckPqcSignature`, always `None`.
   - It did not follow runtime upgrades. It kept the metadata and spec version it connected with, so after *any*
     upgrade, including 117 to 122, every release failed until a restart. It now runs subxt's runtime updater and
     retries a release that failed because the runtime changed under it. This part does not depend on PQC. It is on
     branch `relayer-follow-upgrades` (runtime 122 line), with its own rehearsal, `RELAYER_UPGRADE_OK`.
4. **The emergency switch was unreachable.** `set_binding_closed` was Root-only, and the governance pallet can only
   reach Root through `set_code`. It now also accepts the governance account (fixed on `pqc-on-122`).
5. **A code rollback strands deposits and removes protection.** The cleanup migration in section 10 fixes the
   deposits and storage; the loss of protection has to be announced.
6. The new pallet's on-chain storage version is 0 after the upgrade, the same as its in-code version. A release
   should declare an explicit storage version.

### Compatibility findings

1. polkadot.js 16.4 rejects metadata containing arrays longer than 2,048. This is fixed by using bounded vectors.
2. polkadot.js does not know `CheckPqcSignature`. It treats the extension as having no effect, then **re-encodes the
   extrinsic without it**, even for raw submission through `api.rpc.author.submitExtrinsic`. The runtime then cannot
   decode the result.
   - The e2e script avoids this with raw JSON-RPC.
   - Real clients must register the extension. This confirms the rollout rule in section 9: tooling first, then the
     runtime.

### Lost-key recovery on the devnet

Part of the same rehearsal, on runtime 123 with `UnbindDelay` = 20 blocks (30 days on a real network). Ferdie binds a
key and then acts as if it were lost:

| Step | Result |
|---|---|
| `request_unbind`, Sr25519 only | included; pending until block #81 |
| A remark, Sr25519 only, while pending | rejected, `BadProof`: the account stays hybrid |
| `request_unbind` wrapped in `multisig.as_multi_threshold_1`, Sr25519 only | rejected, `BadProof` |
| `finish_unbind` at block #62, before the delay | included, dispatch fails; key still bound |
| `cancel_unbind`, hybrid | pending request removed |
| New request, then `finish_unbind` after the delay | key removed; held 0.2075 MFC returned |
| A remark, Sr25519 only | included: Ferdie is legacy again |

The SDK preview (`@mfcoin/mfc20/pqc`, mf-life branch `sdk-pqc`) repeats bind, request and finish through plain
polkadot.js `signAndSend`. The explorer then lists all three in the account's key history as Sr25519-only:
`PQC_EXPLORER_OK`, 23 of 23.

The weights of the three recovery calls were measured on x86 in run 48217104406. That run landed on an Intel Xeon
6975P-C runner, so the times are scaled by 1.317 to the EPYC runner used for the other calls.

## 12. Open questions for review

1. Is the 30-day `request_unbind` path an acceptable recovery trade-off, or should a lost PQC key need governance?
2. Should the binding transaction also commit to the current Sr25519 public key, in case account IDs and keys
   diverge in a later PQC-only stage?
3. Fee: no discount on PQC bytes, as proposed, or a reduced rate for the first year?
4. How should `Some(sig)` on a legacy account be handled? Resolved in 1.1: invalid everywhere (finding H01).
5. Should ML-DSA verification move to a native host function before Main Net? It would cut `check_hybrid` from about
   450 µs to native speed, but it is a node release (11.1) and every node must upgrade before the runtime uses it.

## 13. Before the Testnet stage

These are not open questions but required work, tracked here so that the review sees them:
1. Rerun all weights on the reference validator machine and use the slower of that and the CI runners. **Done
   2026-12-14:** Node 1 is the slowest on every call and sets the weights (section 7).
2. Done: an explicit storage version for `pallet_pqc_keys` (section 11, finding 6), with storage-version tests.
3. Done: the pallet runs on the runtime 125 line (spec 126); the upgrade and rollback rehearsal passes 46 of 46
   checks on the 1.2 candidate (CI run 49435145028).
4. For the Testnet step with binding closed: done. Every client registers the new transaction field; versions and
   results are in `docs/PQC-126-READINESS.md` (wallet 0.7.17, explorer, SDK 0.4.1, faucet, operator scripts, upgrade
   script). Hybrid signing in the released wallet waits for the 11.2 review and the key-derivation standard; it is
   needed only when the binding opens.
5. Done: no fee discount (section 7, decision of 2026-12-15).
6. Done: `BindingClosed` defaults to `true` (section 9); the unit test
   `binding_starts_closed_when_a_runtime_upgrade_adds_the_pallet` and the rehearsal check that binding fails right
   after the upgrade.
7. Apply the findings of the independent review and record how each was resolved.
8. Done in the wallet preview (findings H04, H05, M04, M06, M07, L01; section 14). Still required: an in-browser
   test of the background alert and the password prompts before the wallet release.
9. Done: `set_recovery_allowed` and the split extension (`check_hybrid` measures both halves) are benchmarked with
   the other weights.
10. The Testnet release build reads `UnbindDelay`, `UnbindCooldown` and `SetCodeDelay` from the built runtime's
    metadata and refuses an artifact with devnet values (finding L05).
11. Before any rollback, count the bindings: the cleanup migration runs in one block (finding M03). Its declared
    weight is 500 to 750 µs per bound account, so one 2-second block holds about 2,660 to 4,000; the rule is a
    single-block rollback only up to 2,000 bound accounts. Before the binding opens to everyone, a multi-block
    cleanup or a cap on bindings is required.
12. Before the binding opens on Testnet 2 (the audit's second step): the M01 and L01 remainder with tests, the N1–N3
    and feeless-in-pool checks, the M03 item above, the limits of the wallet's notifications and pre-bind rights
    search, and recovery drills.

## 14. Review of version 1.0 and changes in 1.1

The independent review of 2026-12-12 rated version 1.0 not ready for the Testnet. The team verified each finding
against the code. Status in version 1.1:

| Finding | Verified | Resolution in 1.1 |
|---|---|---|
| C01: Sr25519-only recovery calls spend the balance on tips; front-running of top-ups | Confirmed | The two calls are valid without a PQC signature only when they would succeed, and feeless then (section 4). A runtime test sends both with a 90 MFC tip: the balance does not change, and every other classical transaction is invalid. |
| H01: free filling of the future queue through the `("pqc-bound", who)` tag | Confirmed | Tag removed; `Some` without a bound key is invalid everywhere (section 6). |
| H02: verification before the cheap checks | Confirmed | `CheckPqcSignature` keeps its position, so the signature still covers every later extension, but only records the check; `VerifyPqcSignature`, a wrapper around the fee payment with the same identifier and encoding, verifies after the versions, genesis, era, nonce, weight and fee checks (section 6). Clients and `transaction_version` are unchanged. A runtime test sends a forged hybrid transaction with a stale nonce and from an account that cannot pay: both are refused by those checks, not by `BadProof`; moving the verification back in front makes the test fail. |
| H03: outer signer and inner origin differ (multisig, proxy, `as_derivative`) | Confirmed | `OuterSigner` check in every user call (section 4). A runtime test refuses `bind_pqc_key` through `as_derivative`. |
| H04: wallet hides a pending recovery; evacuation advice | Confirmed | Wallet (`pqc-wallet`): every account, watch-only included, is checked for a pending request, with a banner that cannot be hidden and badges in the account list; a background alarm repeats the check every 30 minutes while the wallet is closed and locked (public data only), sets a red badge on the extension icon and shows one system notification per request. A failed check shows an error with Retry instead of hiding the panel. The advice now says to bind a key on the new account and wait for finality before moving funds. Android has no background alarm and shows the in-app banner only. |
| H05: delegated rights created before binding | Trust assumption | Documented (section 6). When the wallet offers binding it explains which rights stay classical and lists what it finds on chain: proxies, asset owner/admin/issuer/freezer roles and asset approvals (assets are scanned while the chain has at most 100). Pending multisig operations the account approved cannot be found by signer in chain storage; the notice covers them. |
| M01: repeated requests force repeated cancellations | Confirmed | 7-day cooldown after a cancellation, and `set_recovery_allowed(false)` (section 4). |
| M02: a verifier bug that rejects valid signatures locks hybrid governance signers | Confirmed (operational) | Rule: at most one of the three governance signers becomes hybrid until a long soak on Main Net, and none switches recovery off. |
| M03: rollback cleanup migration | Partly | (1) Latent: every hold reason of runtimes 125/126 is two bytes, so parsing cannot fail today, but a skipped account must keep its `PqcKeys` entry and be logged. (2) Confirmed and documented: one block, a multi-block migration above a few thousand bindings. (3) Partly wrong: the index is a parameter of the migration, 14 on the runtime 122 → 125 line the pallet is built on, where Utility is 13. Version 1.1 said that `main` has no pallet 13; that was wrong: `main` (spec 120, a line that is not the base of 125) has `MfcAssetsMeta` at 13. The index must be read from the metadata of the PQC runtime being rolled back. |
| M04: wallet client checks | Partly | Fixed in the wallet: the extensions that must follow `CheckPqcSignature` are required in the metadata; a stored key the chain had bound blocks classical-only signing until the owner confirms the downgrade; a rotation is recorded before it is sent and promoted once the chain shows the new key. |
| M05: weights and spec text | Confirmed | Storage reads and writes recounted for the 1.1 maps; `rotate_pqc_key` and `unbind_pqc_key` are benchmarked with a pending recovery request, `set_binding_closed` as the signed governance account; `pqc-weights.yml` runs on `pqc-on-125`, together with the runtime tests. Times: measured on the reference validator machine, Node 1, the slowest of all machines on every call (section 7, commit `2c2e71d`). Section 9 text corrected (`BindingClosed` defaults to `true`). |
| M06: outer-signature malleability breaks history reconciliation | Confirmed, PQC-specific | Only an attacker with the broken Sr25519 key can re-sign, which is the hybrid threat model. Fixed in the wallet: history stores the nonce and call hash and matches by hash, then by sender and nonce; an expired entry whose nonce was used is `unknown`, not `dropped`. |
| M07: key separation and confirmations | Partly | Fixed in the wallet: the published test entropies are refused for real keys; PQC phrases and imported private keys are compared both ways; unbind, finishing a recovery, the recovery switch and a rotation to the next index require the wallet password, verified in the background before any chain access; PQC actions check for a pending transaction and appear in the history. A recovery request and its cancellation do not ask for the password: the cancellation must stay fast. |
| L01: era from the best block | Confirmed for orphans; quantisation claim wrong | The wallet anchors the era at the finalized head; the period is fixed at 64. |
| L02: proof replay after unbind; Ed25519 in `MultiSignature` | No impact now | Replaying an old proof needs the account's Sr25519 key, which can bind its own key anyway. The `MultiSignature` note matters for a future PQC-only stage. |
| L03: operator tools on `PolkadotConfig` | Confirmed | Every operator example (`reward_relayer`, `claim_validator_credit`, `register_validator_payout`, `freeland_devnet`, `validator_rewards`) uses the shared MFC config with `CheckPqcSignature`; none uses `PolkadotConfig`. |
| L04: key hash in events; monotonic `transaction_version` | Accepted | Add the key hash to `KeyBound`/`KeyRotated`; a rollback runtime takes `transaction_version` 3, not 1. |
| L05: devnet feature in a release build; weight not linear in length | Partly | `compile_error!` when `devnet-fast-governance` meets `on-chain-release-build`; the runtime test of the delays runs in CI on every push, and the Testnet release build must also read `UnbindDelay` from the built runtime's metadata (section 13). No per-byte weight: hashing the implication is a BLAKE2 pass over the transaction bytes, which the length fee already charges and the block length limit bounds; the verification is constant-time in the message length because it signs the 32-byte hash. |
| L06: no `integrity_test`/`try_state`; deposit by maximum size; replay of immortal transactions after reaping | Partly | (1) Added: `integrity_test` (non-zero delays and deposit) and `try_state` (deposits held, recovery requests only for bound keys, transient values empty between blocks), tested through bind, request, rotate and unbind. (2) With one key variant the maximum size is the actual size, so nobody overpays; `rotate_pqc_key` now records the deposit actually still held after a best-effort release. (3) General Substrate behaviour for immortal transactions after an account is reaped, not made worse by hybrid accounts; the wallet signs with a 64-block mortal era. |

Additional wallet findings from the verification, both fixed: a same-phrase rotation could pass the restore gap limit of 20 (now capped); PQC actions left no history entry (now recorded).

Answers to section 12, after the review:
1. The 30-day recovery stays, now with an opt-out per account. A registered independent PQ recovery key, as the
   review recommends, is a candidate for a later stage.
2. No: with direct Sr25519 accounts, the account ID already is the public key.
3. Full rate: decided on 2026-12-15 (section 7).
4. Invalid everywhere (H01).
5. Not required now; decided after the reference-machine measurements.

## 15. Follow-up reviews of version 1.1 and changes in 1.2

Two reviews of version 1.1 arrived on 2026-12-14. The reviewer of 1.0 found the fixes sufficient for a public Testnet
and listed five non-blocking remarks. An independent audit accepted most findings and set conditions: runtime 126
with binding closed only after the client releases are confirmed, the fee decided, hashes pinned and a rollback plan
written; the binding opens only after further checks (section 13, item 12).

| Item | Change in 1.2 | Test |
|---|---|---|
| PQC-V11-01 (wallet) | Transfers and asset operations start their era at the finalized head while finality lags less than 32 blocks, otherwise at the best block. | Wallet unit tests for both paths (mfcoin-wallet `pqc-wallet-v11` `fd4bf97`). |
| PQC-V11-02 (runtime) | `set_recovery_allowed(false)` cancels a pending request through the same path as `cancel_unbind`, so the 7-day cooldown starts (section 4). Weight: one more write; 40 µs, measured 39.7 µs on Node 1. | `v11_02_switching_recovery_off_starts_the_cooldown`; fails on 1.1. |
| PQC-V11-03 (wallet) | The key fingerprint is `blake2_256` of the SCALE-encoded `PqcPublicKey`, the value in `KeyBound` and `KeyRotated`. | Wallet test against the encoding. |
| PQC-V11-04 (wallet) | Signing without the post-quantum key after the chain dropped it needs the wallet password. | Wallet test: wrong or missing password refused before any chain access. |
| PQC-V11-05 (runtime) | `CheckPqcSignature` removes a stale `PendingPqcVerification` first; `VerifyPqcSignature` takes it before the payment check (section 6). `try_state` also checks `RecoveryDisabled ⊆ PqcKeys` and `NextUnbindRequest ⊆ PqcKeys`. The rehearsal checks that the rollback's transaction version (3) is above the PQC runtime's (2). | `v11_05_a_leftover_check_does_not_reach_the_next_transaction`; the runtime test through `Executive`; rehearsal 46/46. |
| Audit: fee 11.5 | Full length fee, no discount (section 7). | — |
| Audit: §8 block fill | 1,000 hybrid transactions per block, by weight (section 8). | `pqc-devnet-fill.mjs` on the 1.2 candidate. |
| Audit: §1 and §2 wording | The recovery path and `set_binding_closed` are stated as exceptions to the goal (section 1). | — |
| Audit: §6 wording | The feeless hybrid recovery calls are named as the one unpaid verification, with their bound (section 6). | — |
| Audit: clients, hashes, rollback | `docs/PQC-126-READINESS.md`: runtime 126 `0xf1dfff6a…8604`, rollback 127 `0xc3cbbddf…3595`, relayer and benchmark binary hashes; client versions and results; rollback plan; the M03 limit. | — |
