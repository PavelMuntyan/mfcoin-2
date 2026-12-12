# Review request: hybrid post-quantum accounts for MFCoin

- Status: open, updated 2026-12-12. The specification is at version 1.0 (commit `8fe00e0`). A reviewer has been
  invited for the protocol part (section 3 B against the specification); the library (A) and operations (C) parts are
  still open.
- For: an independent cryptographic and operational reviewer.
- Nothing in scope is deployed. MFCoin Main Net runs without any of this code.

## 1. Context

MFCoin is a Polkadot SDK (Substrate) chain: PoW block production, GRANDPA finality, Sr25519 accounts. Stage 11 of the
roadmap adds **hybrid accounts**:
- an account keeps its address and binds one ML-DSA-65 (FIPS 204) public key;
- from then on, every transaction from it needs both an Sr25519 and an ML-DSA signature.

Two documents set the design:
- the **decision record** chooses the library: ML-DSA-65, verified in the runtime by `fips204` 0.5.0, with `libcrux-ml-dsa`
  as the second, independent implementation. It stays *Proposed* until this review is done;
- the **specification** describes the pallet, the transaction extension, encoding, fees and rollout. A working
  prototype exists on a local devnet.

## 2. Material

Repository: https://github.com/PavelMuntyan/mfcoin-2 (public).

| Item | Where | Commit |
|---|---|---|
| Lab: ACVP vectors, benchmarks, differential and coverage-guided fuzzing, timing, Valgrind ctgrind harness | `pqc-lab/`, branch `pqc-lab` | `8187917` |
| Lab results | `docs/PQC-LAB.md` | same |
| Decision record 11.2 | `docs/PQC-DECISION-11.2.md` | same |
| Specification 11.3, version 1.0 | `docs/PQC-SPEC-11.3.md` | `8fe00e0` |
| Key derivation and backup, draft for 11.4: a separate 24-word phrase, HKDF-SHA-256, FIPS 204 KeyGen, test vectors | `docs/PQC-KEYS-11.4.md`, `scripts/pqc-keys-vectors.mjs`, `pqc-lab/examples/keygen_vectors.rs` | same |
| Prototype pallet `pqc-keys`, transaction extension `CheckPqcSignature`, runtime wiring, on the runtime 122 line that Main Net is moving to. Includes the lost-key recovery calls (`request_unbind`, `cancel_unbind`, `finish_unbind`) and measured weights | `pallets/pqc-keys/`, `runtime/`, branch `pqc-on-122` | `54e21cb` |
| Devnet tests: end-to-end, block fill, finality stall, reorg, expiry, runtime upgrade and rollback through governance | `scripts/pqc-devnet-*.mjs`, same branch | same |
| CI: ctgrind, weights on x86 | `.github/workflows/pqc-ctgrind.yml`, `pqc-weights.yml` | both branches |
| Wallet ML-DSA module: `fips204` 0.5.0 with `hkdf` 0.12.4 and `sha2` 0.10.9 as a `no_std` Wasm module. It takes the BIP-39 entropy `E` and the key index, runs the 11.4 HKDF and KeyGen inside, signs with a context, verifies and wipes; ξ and the secret key never leave it. Two clean builds on one machine (rustc 1.88.0) gave the same SHA-256, which the wallet pins. A clean GitHub macOS arm64 runner rebuilds it byte for byte (workflow `pqc-wasm-wallet-repro.yml`, run 49025907368). The build is reproducible per host triple: Cargo mixes the host from `rustc -vV` into crate metadata, so Linux x86_64 gives a different, equally deterministic file | `pqc-lab/wasm-wallet/`, branch `pqc-lab` | `a1894dd` |
| Wallet preview (11.4, not released): the 11.4 derivation and backup flow, key binding, hybrid signing, rotation, restore, unbind and recovery. Its message encoding is the same as in our TypeScript SDK 0.4.0 (`signHybrid`), which we can share on request | https://github.com/PavelMuntyan/mfcoin-wallet, branch `pqc-wallet`: `src/pqc/`, `src/background/pqc.ts`, `tests/pqc.test.mjs`, `scripts/pqc-devnet.mjs` | `348e309` |

Size: about 1,600 changed lines in the prototype (about 850 in the pallet, including tests), 730 lines of lab Rust,
the wallet preview (about 720 lines of key and signing code, 110 lines of Wasm module Rust), and `fips204` 0.5.0 itself,
about 4,300 lines.

## 3. Scope

### A. Cryptography: `fips204` 0.5.0 (decision record, section 6.1)

1. Verification path: signature and public key decoding, norm checks, hint checks, context handling. The verifier
   must never panic and must reject every malformed encoding. A wrong accept would split consensus.
2. Constant-time behaviour of key generation and signing, used by wallets.
   - Review our ctgrind results (`PQC-LAB.md`, "Per-function analysis"). Six secret-dependent sites were found and
     classified as expected.
   - Open item: timing of SampleInBall on the c̃ of *rejected* attempts, which are never published.
3. Zeroization of keys and intermediates.
4. The key-derivation draft (`PQC-KEYS-11.4.md`). It composes BIP-39, HKDF and FIPS 204 KeyGen. Is the
   composition sound, and is the backup flow safe? Its section 10 lists five open questions.
5. The wallet preview's use of the primitive (`src/pqc/`, `pqc-lab/wasm-wallet/`):
   - BIP-39 phrase to entropy in JavaScript; HKDF to ξ and KeyGen_internal(ξ) inside the Wasm module;
   - hedged signing with 32 bytes from `crypto.getRandomValues`, and a self-verification before a signature leaves
     the wallet;
   - secret handling: the phrase and `E` exist in JavaScript memory while signing (`E` is overwritten afterwards; the
     decrypted phrase is a string and cannot be wiped); ξ and the secret key exist only in the module, which wipes
     them. Stack copies inside `fips204`, `hkdf` and `sha2` are out of our reach; a fresh instance is used for each
     operation;
   - storage: the wallet stores the PQC phrase (equivalent to `E`) and the key index, encrypted in the same
     password vault as the Sr25519 secret, with the account as additional data.

### B. Protocol and Substrate integration (specification)

1. Binding: proof of possession over `SCALE(genesis, account, public)` with context `mfcoin/pqc-bind/v1`. Is it
   enough against key substitution and cross-chain replay?
2. Transaction message: `blake2_256` over the account, the call and every later extension's explicit and implicit
   data, context `mfcoin/tx/v1`. Is anything that should be signed missing? Is the extension order safe?
3. Validation rules (spec section 6), including the pool dependency added after the reorg test:
   - a hybrid transaction from an account with no key yet *requires* the pool tag that `bind_pqc_key` provides, and is
     not verified while it waits;
   - the same transaction is rejected with `TransactionSource::InBlock`.
   Is the future-queue exposure acceptable? Can a block author get an unverified hybrid transaction into a block?
4. Downgrade: after binding, can a classical-only attacker (one who can forge Sr25519) move funds, unbind, or
   rotate the key? Pay attention to the 30-day `request_unbind` path, proxies, multisig and `utility` batches.
5. Denial of service: verification cost before fees, weights (`pallets/pqc-keys/src/weights.rs`), length fees and
   block limits.
6. Storage, deposits and migration safety, including the rollback finding in spec section 11: a rollback strands
   binding deposits under an undecodable hold reason.
7. The emergency switch `set_binding_closed`, which the governance account can call directly.
8. Client-side message construction (wallet `src/pqc/chain.ts`, the same as SDK `signHybrid`). Clients rebuild the
   signed message from the runtime's extension list and refuse to sign if an unknown extension follows
   `CheckPqcSignature`. Is that the right failure mode, and is anything in the signed payload left to the client
   that the runtime does not re-derive?

### C. Operations (decision record, section 6.2)

1. Version pinning, vendoring and reproducible runtime builds.
2. The update procedure for a new `fips204` version.
3. Incident response if an advisory is published against the pinned version, and the fallback when hybrid accounts
   already exist.

### Out of scope

- Main Net node, PoW, GRANDPA, rewards and the relayer. They are unchanged by this work.
- Wallet UI and the rest of the wallet. The wallet's post-quantum key code *is* in scope (A.4, A.5, B.8).
- PQC-only accounts, SLH-DSA governance keys, PQC session keys.

## 4. Known open questions

From the decision record and section 12 of the specification:
1. SampleInBall timing on rejected attempts.
2. RustCrypto `ml-dsa` wipes secrets only with the opt-in `zeroize` feature; `libcrux` has none. This matters for the
   wallet choice in 11.4.
3. The `libcrux` AVX2 path could not run under Valgrind (VEX aborts); only its portable path was analysed.
4. Is the 30-day unbind path an acceptable recovery trade-off, or should a lost PQC key need governance?
5. Should the binding also commit to the current Sr25519 public key?
6. No fee discount on PQC bytes, or a reduced rate for the first year?
7. The wallet now derives ξ inside the Wasm module, so only the phrase and `E` pass through JavaScript. Moving the
   BIP-39 step into the module too would need a wordlist and an allocator there. Is the remaining exposure acceptable?

## 5. What we ask for

- A written report with findings ranked by severity, and a fix review afterwards.
- Permission to publish the report, or a summary of it, after fixes.
- An estimate of effort, cost and the earliest start date.

We can provide a devnet with the prototype, the test scripts (the wallet's `scripts/pqc-devnet.mjs` runs its own
code against one), and answers from the team during the review.

---

## Request letter (English)

Subject: Review request — hybrid ML-DSA accounts on a Substrate chain

Hello,

We are preparing hybrid post-quantum accounts for MFCoin, a public Polkadot SDK chain (PoW blocks, GRANDPA finality).
An existing account binds an ML-DSA-65 key; from then on every transaction needs both its Sr25519 and its ML-DSA
signature. Verification in the runtime uses the Rust crate `fips204` 0.5.0.

We are looking for an independent review of:
1. `fips204` 0.5.0: the verification path, constant-time signing and zeroization;
2. our protocol and Substrate integration: key binding, the signed message, a transaction extension and pool rules;
3. the wallet's key derivation, backup and signing code (a preview, not released);
4. the operational side: pinning, updates and incident response.

The design, test results and code are public:
https://github.com/PavelMuntyan/mfcoin-2/blob/pqc-lab/docs/PQC-REVIEW-REQUEST.md

The prototype is about 1,600 lines, the wallet's key code about 830; `fips204` is about 4,300. Nothing is deployed yet. Could you tell us whether this
fits your team, with a rough estimate of effort, cost and the earliest start date?

Best regards,  
The MFCoin team

## Письмо-запрос (русский)

Тема: Запрос на ревью — гибридные ML-DSA аккаунты в сети на Substrate

Здравствуйте,

Мы готовим гибридные постквантовые аккаунты для MFCoin — публичной сети на Polkadot SDK (блоки PoW, финальность
GRANDPA). Существующий аккаунт привязывает ключ ML-DSA-65, и после этого каждая транзакция требует обе подписи:
Sr25519 и ML-DSA. Проверку в рантайме выполняет Rust-библиотека `fips204` 0.5.0.

Нам нужно независимое ревью:
1. `fips204` 0.5.0: путь проверки подписи, постоянное время подписи, затирание секретов;
2. нашего протокола и интеграции в Substrate: привязка ключа, подписываемое сообщение, расширение транзакций и
   правила пула;
3. кода кошелька для вывода ключа, резервной копии и подписи (превью, не выпущен);
4. эксплуатационной части: фиксация версий, обновления, реакция на уязвимости.

Дизайн, результаты тестов и код открыты:
https://github.com/PavelMuntyan/mfcoin-2/blob/pqc-lab/docs/PQC-REVIEW-REQUEST.md

Прототип — около 1 600 строк, код ключей в кошельке — около 830, `fips204` — около 4 300. Ничего ещё не развёрнуто. Подскажите, пожалуйста, подходит ли
это вашей команде, и примерную оценку трудозатрат, стоимости и ближайшую дату начала.

С уважением,  
Команда MFCoin
