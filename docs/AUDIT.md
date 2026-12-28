# Public security review summary

Last updated: 2026-11-29.

> **Status note, 2026-12-28.** This is a record of the review of 2026-11-29; the text below is unchanged and describes the networks as they were on that date. Since then Testnets 115 and 116 have been retired, and both proposals mentioned below (runtime 119 and the validator-4 migration) expired without execution. Main Net runs runtime 125 since block 312,347 (2026-12-19), and the public test network is Testnet 2. Current state: [README](../README.md) and [mf.life/alerts](https://mf.life/alerts/).

This document records manual and automated project review, including AI-assisted review. It is not a third-party security certification and does not guarantee the absence of vulnerabilities.

## Reviewed scopes

| Component | Reviewed revision or evidence |
| --- | --- |
| Active runtime 117 | `7cf7e48a30eb084c14e51325839e3ea5bfc8f0c1` (`0xb7f166eb…19378bf`) |
| Runtime 118/119 source | `d2fc04665e5140527b2128214c196c698a591d82` |
| Runtime upgrade tooling | `8267a6415e9f09125ad679f0c6e0f13e059b8ad4` |
| Wallet 0.7.15 | `8566a7a75349de6f11ac32b5ee5cb723b2fa1d73` |
| Website, Explorer, assistant and release content | `5d23205a44bd165dc0309c1a9c55426c245d49e7` |
| On-chain runtime-119 proposal | `0xda7e8503622d306ffd41ced4eebf9db0ef4e5813c8733bf92af1ac3c1f93e38e` |

Main Net is live with runtime 117. Testnet 116 is live with runtime 118, while Testnet 115 remains online with runtime 117. Main Net runtime-119 proposal is scheduled for block 52731 and is not active yet. The validator-4 migration proposal `0x37a3dd295140b05ad98da112288905db7db9c7c6b1cfbd744f135b524ecbeb7d` is scheduled for block 40384 and is not active yet.

## Confirmed hardening

- Governance supports proposal cancellation, delayed execution, expiry, bounded scheduling and stale-epoch rejection. Runtime upgrades require multisig approval and a timelock; no sudo or admin-mint call remains in the production runtime.
- Main Net uses a separately generated validator and governance set, local-only validator RPC and keyless public archive endpoints. Public RPC health checks enforce genesis, peer and finality requirements.
- Wallet secrets are encrypted with AES-GCM. Backup confirmation, password-gated export, watch-only signing rejection, genesis checks, fee caps and mortal-transaction reconciliation are implemented.
- The dApp provider is limited to `https://mf.life` and structured token methods. Account sharing requires approval, and each operation requires a separate confirmation. Arbitrary signing, seed export and automatic transaction submission are not exposed.
- Asset creation now revalidates the reviewed asset ID, name, symbol and decimals immediately before signing. A changed next asset ID aborts the operation instead of creating an asset different from the confirmed preview.
- Community-asset Burn in the wallet transfers only the holder's own balance to zero without reducing supply. Complete removal exists only in Created by me and never changes another holder's balance.
- Explorer metadata is sanitized before database storage and JSON rendering. Indexing remains reorg-aware and enforces the configured genesis.
- Private community archives, raw passport/MRZ payloads and production credentials are not included in public chain storage or tracked public source.

## Verification evidence

- Wallet 0.7.15: 56 tests and TypeScript checking passed; Android build and lint passed.
- Website: 101 tests passed and one optional PostgreSQL migration test was skipped.
- MFC20 SDK: TypeScript checking and clean package verification passed.
- Runtime: the complete Rust workspace test suite passed. The runtime-119 CI run also passed.
- On-chain proposal verification used an isolated chain whose genesis code was extracted directly from proposal `0xda7e8503622d306ffd41ced4eebf9db0ef4e5813c8733bf92af1ac3c1f93e38e`. It reported `specVersion=119` and exposed `setProjectMetadata`, `clearProjectMetadata` and `burnOwned`. Real signed calls stored project metadata, minted 100 units to Bob and burned 40 through `burnOwned`: Bob's final balance was 60 and total supply was 60.
- A separate runtime-117 zero-account test transferred 40 of 100 units from Bob to zero: Bob had 60, zero had 40 and total supply remained 100.
- Dependency audit reported zero known production vulnerabilities for the website, wallet and MFC20 SDK. No `cargo-audit` executable was available locally, so this is not a Rust advisory-database claim.
- Public links and live health checks passed: Main Net and Testnet 116 were synced, Main Net Explorer matched the finalized head, and encrypted backup status was current.

## Findings resolved in this review

- Landing and assistant text no longer describes Main Net as an unlaunched candidate or Testnet 112 as current.
- Burn guidance distinguishes zero-account transfers from supply-reducing `pallet_assets.burn` and runtime-119 `burnOwned`.
- Roadmap and release content now identify Testnet 116, Wallet 0.7.15, 10-event Tokens Activity pages and the scheduled runtime-119 upgrade.
- The asset-creation review race described above is fixed and covered by dedicated tests.

## Remaining gates and limitations

1. At block 40384, verify the validator-4 rotation, finality and payout registration before calling the fourth host independent.
2. At Testnet 116 block 32405, verify the scheduled runtime-119 activation and post-upgrade behavior. Repeat activation checks after Main Net block 52731. Direct isolated validation of the proposal does not replace these live checks. At the review-time block rates, Main Net reaches its target about one hour before Testnet 116, so Testnet cannot serve as an advance rehearsal. If a strict Testnet-first policy is required, Main Net execution must be rescheduled through governance rather than performed merely because block 52731 arrived.
3. The on-chain proposal has Blake2-256 hash `0xcc0e5d10c2e6c1c1ce4e5a4f89408ab2c96932d97b5c19ccd96ddeb4ea5b7e38`. A local compressed rebuild had a different hash even though runtime/pallet source is unchanged between `d2fc046` and `8267a64`. The exact on-chain artifact was executed and passed the tests above, but byte-for-byte reproducibility across build environments remains unproven. Preserve that artifact and continue reproducibility work rather than claiming a matching local hash.
4. Android packages remain debug-signed test builds. Physical-device biometric, persistence, signing and distribution checks, protected release signing and production distribution remain separate milestones.
5. `lockMint` sets issuer to zero, so it also prevents later issuer-approved project-metadata changes. Custom project metadata is not automatically removed when an asset is fully destroyed. These are design limitations for a future cleanup/metadata lifecycle review, not evidence of unauthorized access.
6. Per-block PoW retargeting with bounded +5%/−10% changes and issuer-bound Freeland subjects remain a separate hardening track, not active Main Net behavior.
7. A local formatting check reports existing Rust formatting drift; it does not change runtime behavior and was not mass-rewritten during this security review.

Further independent review, including external security professionals and reproducible build specialists, remains welcome. Report vulnerabilities through the process in `SECURITY.md`.

## Public evidence

- [GitHub Actions](https://github.com/PavelMuntyan/mfcoin-2/actions)
- [Regression scripts](https://github.com/PavelMuntyan/mfcoin-2/tree/main/scripts)
- [Main Net operations runbook](https://github.com/PavelMuntyan/mfcoin-2/blob/main/infra/mainnet/RUNBOOK.md)
- [Reproducible build verification](REPRODUCIBLE-BUILDS.md)
- [Main Net configuration](https://github.com/PavelMuntyan/mfcoin-2/blob/main/production.mainnet.json)
