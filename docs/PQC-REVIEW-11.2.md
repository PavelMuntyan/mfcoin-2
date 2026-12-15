# Review package 11.2: the cryptographic layer of hybrid accounts

- Status: prepared 2026-12-15 for the 11.2 review. Nothing in scope is deployed.
- Earlier reviews covered the protocol: specification 1.0 and 1.1, roadmap stage 11.3. This package covers the layer
  under it: the ML-DSA library, the key derivation and the wallet's use of the primitive (roadmap 11.2 and 11.4).
- The general request with the full background is `docs/PQC-REVIEW-REQUEST.md` (2026-12-09). This file supersedes
  its commit table and narrows the scope to parts A and C.

## 1. Pinned material

Repository https://github.com/PavelMuntyan/mfcoin-2 unless stated otherwise.

| Item | Where | Commit |
|---|---|---|
| Decision record 11.2: ML-DSA-65, verified by `fips204` 0.5.0, `libcrux-ml-dsa` as the second implementation; section 6 lists what moves it to *Accepted* | `docs/PQC-DECISION-11.2.md`, branch `pqc-lab` | `931ffa9` |
| Lab: pinned NIST ACVP vectors (210 of 210, native and Wasm), benchmarks, differential and coverage-guided fuzzing, timing, Valgrind ctgrind of signing, secret wiping | `pqc-lab/`, `docs/PQC-LAB.md`, workflow `pqc-ctgrind.yml` | `931ffa9` |
| Key derivation and backup standard (draft 11.4): a separate 24-word phrase, HKDF-SHA-256, FIPS 204 KeyGen_internal, test vectors from three implementations | `docs/PQC-KEYS-11.4.md`, `scripts/pqc-keys-vectors.mjs`, `pqc-lab/examples/keygen_vectors.rs` | `931ffa9` |
| Wallet ML-DSA module 0.2.0: `fips204` =0.5.0, `hkdf` =0.12.4, `sha2` =0.10.9, `no_std` Wasm; derives, signs with a context, self-verifies, wipes. 140 lines of Rust | `pqc-lab/wasm-wallet/`, reproducibility workflow `pqc-wasm-wallet-repro.yml` | `931ffa9` |
| Wallet key code: phrase to entropy, the module loader with its pinned checksum, message construction (about 350 lines of TypeScript in `src/pqc/`), and the signing paths in `src/background/pqc.ts` | https://github.com/PavelMuntyan/mfcoin-wallet branch `pqc-wallet-v11`: `src/pqc/derive.ts`, `src/pqc/mldsa.ts`, `src/pqc/chain.ts`, `src/background/pqc.ts` | `fd4bf97` |
| Runtime use of the verifier (one call behind a small internal trait) | `pallets/pqc-keys/src/lib.rs`, branch `pqc-on-125-v11` | `0cd56a3` |

The wallet module's checksum pinned in the wallet is
`ba852e28d0bb048a4640d0f589ad8502e98fdd0e41104aa2b4c9aa3b4f6d7a6c` (macOS arm64 build, reproduced on a clean
macos-15 runner). At the wallet release the pin moves to the Linux container build, `feaa9a4d…`, so that anyone with
Docker can reproduce it. Cargo mixes the host triple into crate metadata, so the two hosts give different bytes.

## 2. Scope

### A. `fips204` 0.5.0 (decision record, section 6.1)

1. The verification path: decoding of the signature and the public key, norm checks, hint checks, context handling.
   It must never panic and must reject every malformed encoding: a wrong accept would split consensus.
2. Constant-time behaviour of key generation and signing, used by wallets. Review our ctgrind classification
   (`PQC-LAB.md`, "Per-function analysis": six secret-dependent sites, all classified as expected), and the open item:
   the timing of SampleInBall on the c̃ of rejected attempts, which are never published.
3. Zeroization of keys and intermediates.
4. The maintainer's release and signing process, as far as it can be judged from outside.

### B. Key derivation (`PQC-KEYS-11.4.md`)

1. Is the composition BIP-39 entropy → HKDF-SHA-256 → ξ → KeyGen_internal(ξ) sound?
2. The open questions in its section 10: one phrase with indexed keys, the gap limit of 20, passphrase support,
   HKDF-SHA-256 or a FIPS 202 KDF, and binding the genesis hash.
3. Is the backup flow safe: a separate 24-word phrase, refused if it equals the account phrase or a published test
   entropy?

### C. The wallet's use of the primitive

1. Hedged signing with 32 bytes from `crypto.getRandomValues`, and the self-verification before a signature leaves
   the wallet.
2. Secret handling: the phrase and the entropy are in JavaScript memory while signing (the entropy is overwritten
   afterwards; the decrypted phrase is a string and cannot be wiped); ξ and the secret key exist only inside the
   module, which wipes them. A fresh module instance is used for each operation.
3. Storage: the post-quantum phrase and key index are encrypted in the same password vault as the Sr25519 secret,
   with the account as additional data.
4. The module loader refuses any module whose SHA-256 differs from the pin.

### D. Operations (decision record, section 6.2)

1. Version pinning, vendoring and reproducible builds of the runtime and the wallet module.
2. The update procedure for a new `fips204` version.
3. The incident response if an advisory is published against the pinned version, and the fallback once hybrid
   accounts exist. Today's lever: governance closes new bindings (`set_binding_closed`) at once, and a rollback
   runtime that removes the pallet and releases the deposits is built and rehearsed. Is that enough?

### Out of scope

The protocol: binding, the transaction extension, pool rules, fees and recovery. It was reviewed under 11.3.

## 3. Known open questions

1. SampleInBall timing on rejected attempts.
2. RustCrypto `ml-dsa` wipes secrets only with the opt-in `zeroize` feature, and `libcrux` has none.
3. The `libcrux` AVX2 path could not run under Valgrind (VEX aborts), so only its portable path was analysed.
4. Moving the BIP-39 step into the module too would need a wordlist and an allocator there. Is the remaining exposure
   of the phrase in JavaScript acceptable?

## 4. What we ask for

- A written report with findings ranked by severity, and a fix review afterwards.
- A verdict on the conditions of decision record section 6: can the record move to *Accepted*, and what is missing?
- A verdict on the key-derivation draft: can it be published as the 11.4 standard?
- Permission to publish the report, or a summary of it, after fixes.
