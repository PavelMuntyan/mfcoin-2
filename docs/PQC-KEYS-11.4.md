# MFCoin PQC key derivation and backup (stage 11.4) — DRAFT, revision 2

Status: **draft for external review. Not used on Main Net.** The derivation (section 3) and the test vectors (section 8)
were confirmed by two independent reviewers on 2026-12-15 and have not changed since. Revision 2 (2026-12-28) answers
their requests on recovery, rotation and storage; section 11 lists the changes. A preview implementation is in the wallet branch
`pqc-wallet` (mfcoin-wallet), checked against the vectors below and on a devnet; it is not released and waits for this
review.

This document defines how a wallet creates, backs up, restores and rotates the ML-DSA-65 key of a hybrid account
(see [PQC-SPEC-11.3.md](PQC-SPEC-11.3.md)). It follows two rules from [PQC-ROADMAP.md](PQC-ROADMAP.md):

- "A twelve-word Sr25519 seed must not silently be described as a PQC backup. Any PQC derivation needs a separately
  reviewed, domain-separated standard and an explicit user backup flow."
- "Do not implement the primitives or a seed-derivation standard in-house."

The draft therefore only *composes* existing standards: BIP-39 encoding, HKDF (RFC 5869) with SHA-256, and
ML-DSA.KeyGen from FIPS 204. It adds no new primitive. The composition itself is still ours, so it must pass the
external review (scope A in [PQC-REVIEW-REQUEST.md](PQC-REVIEW-REQUEST.md)) before any wallet ships it.

## 1. Goals and non-goals

Goals:
- A PQC backup that is separate from, and cannot be confused with, the Sr25519 seed phrase.
- One backup covers the current key and every future rotated key of the same account.
- Deterministic: the same backup always gives the same keys in every conforming wallet.
- Recovery can find the key bound on chain without any extra data from the user.
- Published test vectors, checked by more than one implementation.

Non-goals:
- Recovery of a lost Sr25519 key. As in 11.3, losing the Sr25519 key loses the account.
- A privileged or governance recovery path for a lost PQC key. The only path is `request_unbind` plus 30 days, and only
  while recovery is allowed for the account (section 5.1).
- Hardware wallets, multisig and shared keys. They need their own review.
- Passphrase ("25th word") support. A wallet must refuse a passphrase, not ignore it.

## 2. Terms

| Term | Meaning |
|---|---|
| Sr25519 phrase | The existing account seed phrase (12 words in the wallet today). Unchanged. |
| PQC phrase | A new, separate BIP-39 phrase of exactly 24 English words. 256 bits of entropy. |
| `E` | The 32-byte BIP-39 entropy of the PQC phrase. Not the PBKDF2 BIP-39 seed. |
| `i` | Key index, a `u32`. The first bound key is `i = 0`. A planned rotation uses the next index. A conforming wallet uses only `0..=20`. |
| `ξ_i` | The 32-byte seed passed to ML-DSA.KeyGen_internal (FIPS 204, Algorithm 6). |
| `(pk_i, sk_i)` | The ML-DSA-65 key pair at index `i`. `pk_i` is 1952 bytes. |

## 3. Derivation

```
E    = BIP39.mnemonic_to_entropy(pqc_phrase)            // 32 bytes; checksum must verify; exactly 24 words
ξ_i  = HKDF-SHA-256(IKM  = E,
                    salt = "mfcoin/pqc-keygen/v1",      // ASCII, 20 bytes
                    info = "ML-DSA-65" || u32_le(i),    // ASCII, 9 bytes, then 4 bytes
                    L    = 32)
(pk_i, sk_i) = ML-DSA-65.KeyGen_internal(ξ_i)           // FIPS 204, deterministic from ξ
```

Reasons:
- **Entropy, not the BIP-39 seed.** BIP-39's PBKDF2-HMAC-SHA512 step exists to stretch a passphrase. Without a
  passphrase it adds nothing to a 256-bit random value and only adds a second, slower code path to review. Substrate
  derives Sr25519 from the entropy too, via its own function; ours is different, see the separation below.
- **HKDF.** RFC 5869 is the standard extract-then-expand KDF. Node (`crypto.hkdfSync`), WebCrypto, Python and the
  RustCrypto `hkdf` crate all implement it. `E` is already uniform, so the extract step is a formality.
- **Domain separation.**
  - The salt names the project, the purpose and the version.
  - The info names the scheme and carries the index.
  - A future scheme, such as ML-DSA-87 or SLH-DSA, gets a new label under the same phrase and can never produce
    the same seed.
  - The scheme is also the `PqcSignature` enum variant on chain (11.3 section 5).
- **24 words.** ML-DSA-65 targets NIST category 3. A 128-bit phrase would be the weakest link. A fixed length also
  lets the wallet tell the two kinds of phrase apart: the wallet only creates 12-word Sr25519 phrases.
- **The secret key is never stored.** What a wallet stores is in section 9.1. It recomputes `sk_i` when signing and
  wipes it afterwards.
- **No genesis hash in the derivation.** The bind proof and the transaction message already contain it. The same phrase
  and index therefore give the same key on every network, which links the accounts publicly. Use separate phrases for
  Testnet and Main Net.

Alternative considered: use the 24-word entropy directly as `ξ` with one phrase per key. That has no derivation at
all, but every rotation would need a new paper backup, and a user who rotates without saving the new phrase loses the
key. Both reviewers preferred
the indexed form (section 10).

## 4. Separation from the Sr25519 phrase

The PQC phrase is generated from fresh randomness (`crypto.getRandomValues`, 32 bytes), never from the Sr25519 phrase
or secret. The wallet must:
- refuse a PQC phrase that is equal to the Sr25519 phrase of any account in the wallet;
- refuse an Sr25519 import that is equal to a stored PQC phrase;
- refuse a PQC phrase that is not exactly 24 words or whose checksum fails;
- label both phrases on every screen: "Account phrase (Sr25519)" and "Post-quantum phrase (ML-DSA)";
- never show or export the two phrases together on one screen, file or QR code.

One PQC phrase belongs to one account. This matches the wallet today, where every account has its own Sr25519 phrase.
Reusing one PQC phrase for two accounts would bind the same `pk_0` twice. The chain allows it, but it links the two
accounts publicly. The wallet must refuse it.

These checks prevent mix-ups inside one wallet. A wallet cannot prove where a phrase typed by the user was created. Both
secrets also live in the same unlocked wallet, so two phrases do not give the isolation of two devices.

## 5. Backup flow

1. The user opens "Enable post-quantum protection" on an account. Nothing is sent to the chain yet.
2. The wallet explains, in plain words:
   - the account needs a second phrase;
   - what happens if it is lost, with the exact promise of section 5.1;
   - someone who steals both phrases controls the account;
   - the 0.21 MFC deposit is returned on unbind.
3. The wallet shows the 24 words once. Copying to the clipboard is disabled.
4. The user confirms 4 random words. This is the same mechanism as the Sr25519 backup, with its own expiry.
5. Only then can the wallet build `bind_pqc_key(pk_0, proof)` with `ctx = "mfcoin/pqc-bind/v1"`.
6. After the bind is finalized, the wallet reads `PqcKeys[account]` and checks that the stored key equals `pk_0`.

A wallet must not offer `bind_pqc_key` for an account whose PQC backup has not been confirmed. It writes the encrypted
secret to its vault **before** it sends the bind.

### 5.1 What a wallet may promise about a lost PQC phrase

The answer depends on the account's recovery setting on chain (`RecoveryDisabled`, 11.3 section 4). A wallet reads the
setting at a finalized block and uses only the matching statement, in the backup flow, on restore and in every hint:

| Setting | What is true | What the wallet may say |
|---|---|---|
| Allowed (the default) | The Sr25519 key alone can call `request_unbind`, wait `UnbindDelay` (432,000 blocks, about 30 days at 6 s) and call `finish_unbind`. After a cancelled request a new one waits `UnbindCooldown` (7 days). | "If you lose this phrase, you can remove the post-quantum key with your account phrase after about 30 days." |
| Switched off | Without the PQC secret the key can be neither used, rotated nor removed. | "If you lose every copy of this phrase, you lose access to this account for good." |
| Unknown (node unreachable, storage item missing from the metadata, or not decodable) | Nothing can be promised. | "The recovery setting could not be read. Do not rely on recovery." |

- Before `set_recovery_allowed(false)` the wallet shows the second statement, asks for the wallet password and asks the
  user to re-enter the phrase or the requested words of it, so that the backup is proven at that moment.
- While recovery is allowed, anyone with the Sr25519 key can start it. The wallet must warn about a pending request.
- For a new account that is not bound yet, the default (allowed) applies.
- An account without an entry in a `RecoveryDisabled` map that exists has the default. A runtime whose metadata has no
  such map is "unknown", not "allowed".

## 6. Restore

The user enters both phrases. The wallet:
1. derives the account from the Sr25519 phrase as today;
2. reads `PqcKeys[account]` and the recovery setting, both at one finalized block hash;
3. if there is no record, the account is `Legacy`: the wallet stores the phrase with index 0 as **imported, not bound**.
   It has not proven that the phrase belongs to this account, says so, and never shows the account as protected;
4. if there is a record, it derives `pk_i` for `i = 0, 1, … 20` (21 keys) until all 1,952 bytes equal the stored key, and
   stores that `i`. A remembered index may be tried first, but only the comparison with the chain decides;
5. if none matches, it stores nothing and explains why. The statement of section 5.1 is about the phrase of the **bound**
   key, not about the one just entered, so the wallet says that first, for example: "This phrase does not produce the key
   bound to the account." and then "About the phrase of the bound key:" before the statement. It offers `request_unbind`
   only when recovery is allowed.

If the chain cannot be read, the wallet stops and asks to try again. It does not treat an unreadable answer as "no record".

A PQC phrase entered for an account whose bound key it does not produce is rejected. It is never silently stored.

## 7. Rotation

`rotate_pqc_key(pk_{i+1}, proof)` is signed by the current key `sk_i`, as 11.3 requires.

- Planned rotation keeps the same phrase and moves to the next index. No new backup is needed.
- If the user suspects the PQC phrase is exposed, the wallet generates a **new** PQC phrase and rotates to its
  `pk_0`, with the backup flow of section 5 first. Moving to the next index of an exposed phrase protects nothing.
- Index 20 is the last one. After it, only a rotation to a new phrase is possible, because a restore would not find a
  higher index.
- Before it sends the rotation, the wallet stores the pending change (new index or new phrase, transaction hash, last
  valid block) **next to** the current secret. Both stay until the outcome is known.
- The outcome is decided from one finalized block. The wallet takes a finalized hash once, and reads the block height and
  `PqcKeys[account]` at that hash:

| At the finalized block | Meaning | Action |
|---|---|---|
| Stored key = new key | Rotated | Switch to the new secret in one atomic write, then delete the old one |
| Stored key = current key, height ≤ last valid block | Not decided | Keep both, check again |
| Stored key = current key, height > last valid block | Expired | Drop the pending change, keep the current secret |
| Another key, or no record | Changed elsewhere, unbound or rolled back | Keep both, warn, sign nothing automatically |
| Not readable | Unknown | Keep both, check again |

- A best (not finalized) block never decides. The same table applies when the wallet is reopened after a restart.
- **Last valid block** is the last block that can include the transaction, taken from the era that was signed:
  `birth + period - 1`, one less than the `death` of the era. A transaction without an era that ends is not signed.
- **Older views.** The wallet stores the height of the finalized block of its last decision. A finalized block below it
  (a node that lags behind) decides nothing.
- **Giving up the new key.** If the last valid block is unknown (a record of an older version), or it has passed and the
  chain shows neither key, the table never ends. The wallet may then offer to drop the new key, only on an explicit action
  of the user confirmed with the wallet password. It never does this by itself.
- **Binding and removing.** The same rules apply. A bound phrase is stored before `bind_pqc_key` is sent and is not
  replaced until that transaction is decided. After `unbind_pqc_key` or `finish_unbind` the wallet keeps refusing Sr25519-only
  signatures until its own transaction is final and successful; a missing record alone is not enough.

## 8. Test vectors

The public key is given as SHA-256 of the 1952-byte encoding and its first 16 bytes.

| Entropy `E` | 24-word phrase | `i` | `ξ_i` | SHA-256(`pk_i`) | `pk_i` first 16 bytes |
|---|---|---|---|---|---|
| `00`×32 | abandon ×23, art | 0 | `f71de9b2c9dfe8c829ba8ef57e7b79870d63cb0bb7d70bee3f094d87ce092985` | `a6a4b6806cb31295305334b56297e436144dd11c649d0a2707f1e73291bcdfc3` | `29c8d7bd77aca50f632598b21e3fb5b5` |
| `00`×32 | same | 1 | `39d8a5223d37e4b4e72331cb7b04b3a514b770b4e0b7156471801af04dcd0dcb` | `fb5a3db64ac009ca9419091484e7f2494e86f57522e396b63df614d195d74c45` | `7a255a90ae5b9a3ecf1ef500f164ad0c` |
| `000102…1f` | abandon amount liar amount expire adjust cage candy arch gather drum bullet absurd math era live bid rhythm alien crouch range attend journey unaware | 0 | `94d84824d02d6bd11be6ea5d87e8955f791df260cce028312b7746130d9fefc1` | `cb5951c2f8583c5881fec0b4980f7cc7a228dd4e6d77a5697a07c670b0e5fe40` | `d620edbf6ca124da1ca23482c26d405b` |
| `000102…1f` | same | 1 | `d9a399b41b937b661b4d8d6193e903d87aa67ef5936e63d684ad38d5f908516d` | `2f1039ae4e5c49176f0f8bd9b88d04498867235cc37877ca1dc89af0823c8c14` | `554b83fce238ebb145ebe20d603e72c4` |
| `ff`×32 | zoo ×23, vote | 0 | `282314aa0389510dadbc5e63d55135398cf005e588aa72643b23934a11d34f40` | `88e69e621cff7ddc18a2ad4c5c1fee1ae138b4853ed9b12964ae8e46cc258603` | `9dbc51349679028a132e07593269f393` |
| `ff`×32 | same | 1 | `c5dcb36769b0c4ce2a53ee2f236b23f398fd1891807bc11f32f0615a1f29c0c1` | `2dc5d8bead914de5ff963071130faf986c74e1a30add83726317af7a5b07accd` | `d647aa29890c0b9607522e4d5618f35b` |

How they were checked:
- Phrase ↔ entropy: `@polkadot/util-crypto` BIP-39, round trip.
- `ξ_i`: Node `crypto.hkdfSync` and an independent HMAC-based HKDF in Python's standard library agree.
  `node scripts/pqc-keys-vectors.mjs` re-checks all six (`PQC_KEYS_VECTORS_OK 6`).
- `pk_i`: fips204 0.5.0, 0.5.1 and 0.5.2, RustCrypto ml-dsa 0.1.2 and libcrux-ml-dsa 0.0.12 agree.
  `cargo run --release --example keygen_vectors -- <ξ…>` in `pqc-lab/` re-checks this.
  The PQClean C reference has no seeded KeyGen in its API and is skipped.

All three entropies (all-zero, `000102…1f` and all-`ff`) are published test values: anyone can derive their keys. A wallet
must refuse all three as a real phrase; the "refuse" rules of section 4 do not catch them.

## 9. Implementation notes for the wallet (11.4)

### 9.1 What is stored

- One encrypted record per account: the 24-word phrase, the current index and, during a rotation, the pending change. The
  phrase is stored rather than `E`, because the wallet must be able to compare phrases and show the backup again. `ξ_i`,
  `sk_i` and any passphrase are never stored.
- Encryption in the current wallet: AES-256-GCM with a fresh 12-byte IV and additional data
  `pqc.<record id>:<accountId>`, which ties the record to its account. The key comes from the wallet password through
  PBKDF2-HMAC-SHA-256 with 600,000 iterations. The wallet password plays no part in the key derivation of section 3.

### 9.2 Libraries and secrets

- Libraries:
  - BIP-39 from `@polkadot/util-crypto`, already in the wallet;
  - HKDF-SHA-256 (`hkdf` and `sha2` crates) inside the same Wasm module as ML-DSA, so `ξ_i` never reaches
    JavaScript; the `info` suffix is always the 4-byte little-endian `u32` index (audit 2026-12-15, PQC-11.2-L03);
  - ML-DSA through a reviewed Wasm build of fips204 (0.5.2), the same crate and version as the runtime candidate. The
    wallet pins the SHA-256 of the file; two clean Linux container builds must reproduce it.
  - No hand-written crypto.
- Secret handling: secrets exist only in the background worker. `ξ_i` and `sk_i` exist only inside the Wasm module, which
  overwrites its buffers after each operation; this does not cover every stack slot, register or copy made by the engine.
  JavaScript overwrites the byte arrays of `E` and `rnd` in a `finally` block. The phrase itself is a JavaScript string:
  it cannot be erased and stays until garbage collection. Both reviewers accepted this for a browser extension if it is
  stated openly. Secrets must never reach logs, error reports or telemetry.
- For high-value keys a separate, isolated signer is the better choice. This document does not define one.
- Signing: hedged ML-DSA, with a fresh 32-byte `rnd` per signature. The 11.3 test helper `mldsa_sign` uses `rnd = 0`;
  that is for tests only.
- The Android build must pass the signing benchmark listed in 11.4 before this flow is enabled there.

## 10. Decisions on the open questions of revision 1

Both reviewers gave the same answer to every question.

| Question | Decision for v1 |
|---|---|
| One phrase with indexed keys, or one phrase per key? | Indexed keys for planned rotation. A new phrase when exposure is suspected: all indexes share one secret. |
| Gap limit | Fixed: indexes 0 to 20 inclusive, 21 keys. |
| Passphrase | None in v1. A wallet refuses it explicitly. |
| HKDF-SHA-256, or SHAKE256 / KMAC256? | HKDF-SHA-256. Another KDF changes every key and would need a new version and new vectors. |
| Genesis hash in the derivation? | No. The bind proof and the transaction message already contain it. |

FIPS 204 allows a key to be kept as its seed. How the seed is obtained is an MFCoin profile; this document claims no FIPS
validation of the random generator, the module or the composition.

## 11. Changes in revision 2

No byte of the derivation and no test vector changed.

- Section 5.1 (new), sections 1, 5 and 6: the 30-day recovery is promised only while the account allows it.
- Section 6: finalized reads, the status of a phrase imported for an account without a bound key, full key comparison.
- Section 7: the outcome of a rotation is decided at one finalized block; both secrets are kept until then. The last valid
  block, older views, giving up a new key, and binds and removals in flight are defined.
- Section 8: the third published entropy is refused too.
- Section 9: what is stored, where HKDF runs, what can and cannot be erased.
- Section 10: the open questions are decided.

Before this document can become the standard, a released wallet must implement sections 5.1, 6 and 7 as written, and the
reviewers must confirm this revision.
