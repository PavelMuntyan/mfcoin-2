# MFCoin PQC key derivation and backup (stage 11.4) — DRAFT

Status: **draft for external review. Not used on Main Net.** A preview implementation is in the wallet branch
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
- A privileged or governance recovery path for a lost PQC key. The only path is `request_unbind` plus 30 days.
- Hardware wallets, multisig and shared keys. They need their own review.
- Passphrase ("25th word") support. See open question 3.

## 2. Terms

| Term | Meaning |
|---|---|
| Sr25519 phrase | The existing account seed phrase (12 words in the wallet today). Unchanged. |
| PQC phrase | A new, separate BIP-39 phrase of exactly 24 English words. 256 bits of entropy. |
| `E` | The 32-byte BIP-39 entropy of the PQC phrase. Not the PBKDF2 BIP-39 seed. |
| `i` | Key index, a `u32`. The first bound key is `i = 0`. Every rotation uses the next index. |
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
- **The secret key is never stored.** A wallet stores `E`, encrypted in its vault like the Sr25519 secret, and the
  index of the current key. It recomputes `sk_i` when signing and wipes it afterwards.

Alternative considered: use the 24-word entropy directly as `ξ` with one phrase per key. That has no derivation at
all, but every rotation would need a new paper backup, and a user who rotates without saving the new phrase loses the
key. Reviewers may prefer it; see open question 1.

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
accounts publicly. The wallet should refuse it.

## 5. Backup flow

1. The user opens "Enable post-quantum protection" on an account. Nothing is sent to the chain yet.
2. The wallet explains, in plain words:
   - the account needs a second phrase;
   - losing it does not lose the funds, but it costs a 30-day wait (`request_unbind`);
   - someone who steals both phrases controls the account;
   - the 0.21 MFC deposit is returned on unbind.
3. The wallet shows the 24 words once. Copying to the clipboard is disabled.
4. The user confirms 4 random words. This is the same mechanism as the Sr25519 backup, with its own expiry.
5. Only then can the wallet build `bind_pqc_key(pk_0, proof)` with `ctx = "mfcoin/pqc-bind/v1"`.
6. After the bind is finalized, the wallet reads `PqcKeys[account]` and checks that the stored key equals `pk_0`.

A wallet must not offer `bind_pqc_key` for an account whose PQC backup has not been confirmed.

## 6. Restore

The user enters both phrases. The wallet:
1. derives the account from the Sr25519 phrase as today;
2. reads `PqcKeys[account]`;
3. if there is no record, the account is `Legacy`, and the wallet stores `E` with index 0 for a future bind;
4. if there is a record, it derives `pk_i` for `i = 0, 1, …` until one equals the stored key, and stores that `i`;
5. it gives up after `i = 20` (the gap limit; see open question 2), and then offers `request_unbind` and says why.

A PQC phrase entered for an account whose bound key it does not produce is rejected. It is never silently stored.

## 7. Rotation

`rotate_pqc_key(pk_{i+1}, proof)` is signed by the current key `sk_i`, as 11.3 requires.

- Planned rotation keeps the same phrase and moves to the next index. No new backup is needed.
- If the user suspects the PQC phrase is exposed, the wallet generates a **new** PQC phrase and rotates to its
  `pk_0`, with the backup flow of section 5 first. Moving to the next index of an exposed phrase protects nothing.
- The wallet updates its stored index only after the rotation is finalized and `PqcKeys[account]` shows the new key.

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
- `pk_i`: fips204 0.5.0 and 0.5.1, RustCrypto ml-dsa 0.1.2 and libcrux-ml-dsa 0.0.12 agree.
  `cargo run --release --example keygen_vectors -- <ξ…>` in `pqc-lab/` re-checks this.
  The PQClean C reference has no seeded KeyGen in its API and is skipped.

The all-zero and all-`ff` entropies are test values only. A wallet must never accept them as a real phrase; the
"refuse" rules of section 4 do not catch them, so the wallet also needs a known-test-phrase list.

## 9. Implementation notes for the wallet (11.4)

- Libraries:
  - BIP-39 from `@polkadot/util-crypto`, already in the wallet;
  - HKDF-SHA-256 (`hkdf` and `sha2` crates) inside the same Wasm module as ML-DSA, so `ξ_i` never reaches
    JavaScript; the `info` suffix is always the 4-byte little-endian `u32` index (audit 2026-12-15, PQC-11.2-L03);
  - ML-DSA through a reviewed Wasm build of fips204 (0.5.1), the same crate and version as the runtime.
  - No hand-written crypto.
- Secret handling: `E`, `ξ_i` and `sk_i` live only in the background worker. They are zeroized after use where the
  language allows it. JavaScript cannot guarantee it; the review should say whether that is acceptable for a browser
  extension.
- Signing: hedged ML-DSA, with a fresh 32-byte `rnd` per signature. The 11.3 test helper `mldsa_sign` uses `rnd = 0`;
  that is for tests only.
- The Android build must pass the signing benchmark listed in 11.4 before this flow is enabled there.

## 10. Open questions for reviewers

1. Is one phrase with indexed keys (section 3) better than one phrase per key (the alternative in section 3)?
2. Is a gap limit of 20 indexes right, or should the wallet store the index in the backup flow and scan less?
3. Should a passphrase be supported? If yes, through BIP-39's PBKDF2 seed, or as a second HKDF input?
4. Is HKDF-SHA-256 the right KDF, or should it be SHAKE256 / KMAC256 (SP 800-185) to stay inside the FIPS 202 family
   that ML-DSA already uses?
5. Should the derivation bind the chain genesis hash? This draft says no: the bind proof already includes it
   (11.3 section 4), and a key that works on Testnet and Main Net is easier to recover.
