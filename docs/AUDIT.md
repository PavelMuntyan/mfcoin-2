# Public security review summary

Last updated: 2026-12-03.

This document records manual and automated project review, including AI-assisted review. It is not a third-party security certification and does not guarantee the absence of vulnerabilities.

## Reviewed scopes

| Component | Reviewed revision or evidence |
| --- | --- |
| Active runtime 117 | `211630eb3aad4b6e986422a7ddc24cde44d9aa9e` |
| Runtime 120 and Substrate SDK candidate | `10243635df4ae25e956bd26a0c6b806765bf25b8` (`sdk-upgrade`) |
| Runtime upgrade tooling | `a3b56b4322b6ecaa04cc5fd8460002d1bb02bb81` |
| Wallet 0.7.15 | `6e97257` |
| Website, Explorer, assistant and release content | `a3b56b4322b6ecaa04cc5fd8460002d1bb02bb81` |

Main Net remains on runtime 117. The runtime-119 and validator-4 proposals at blocks 52731 and 40384 expired without execution. Runtime 120 and the SDK candidate are not active on Main Net.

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

- Wallet 0.7.15: 57 tests and TypeScript checking passed; Android release build and lint passed in the protected workflow.
- Website: 148 tests passed and one optional PostgreSQL migration test was skipped.
- MFC20 SDK: TypeScript checking and clean package verification passed.
- SDK candidate `1024363`: 94 Rust tests passed, one large synthetic test remained ignored, Clippy passed for default and all features, and documentation plus locked release examples built successfully.
- Isolated production-candidate, validator-release, durable-relayer, delayed-finality, quorum-loss/recovery and reorg scenarios passed. The multinode test finalized again after quorum recovery and adopted the canonical branch.
- Runtime 120 source `1c0c6c6dace8e65d30409b9f99f9c4af31e1916c` built reproducibly with srtool in run `47036793588`; no runtime has been activated from that artifact.
- JavaScript dependency review reported zero known production vulnerabilities for the website, wallet and MFC20 SDK. `cargo audit` reported 25 advisories in the Rust lockfile and 15 in the recovered node-binary dependency set; these are disclosed upstream remainder, not a zero-vulnerability claim.
- Public links and live health checks passed: Main Net remained synced on runtime 117 with two public peer series and increasing validator payouts.

## Findings resolved in this review

- Landing and assistant text no longer describes Main Net as an unlaunched candidate or Testnet 112 as current.
- Burn guidance distinguishes zero-account transfers from supply-reducing `pallet_assets.burn` and runtime-119 `burnOwned`.
- Roadmap and release content now identify the live Main Net, Wallet 0.7.15 and Runtime 120 as an inactive candidate.
- The asset-creation review race described above is fixed and covered by dedicated tests.

## Remaining gates and limitations

1. Two independent governance signer documents must be restored offline before the expired proposals can be cancelled or any runtime upgrade can be signed. New validator keys must not be generated as a substitute for governance recovery.
2. The SDK candidate remains on `sdk-upgrade` until its remote CI and reproducible-build evidence is reviewed; merging it is separate from activating Runtime 120 through governance.
3. The remaining Rust advisories come from the latest published upstream Substrate/libp2p dependency set. They were not hidden by disabling `cargo audit`; a compatible patched upstream set or a reviewed backport is still required.
4. Android 0.7.15 has a protected production-signed package with application ID `life.mf.wallet.mainnet`, installable beside the legacy debug package. Physical-device biometric, persistence, signing and distribution checks remain separate milestones.
5. `lockMint` sets issuer to zero, so it also prevents later issuer-approved project-metadata changes. Custom project metadata is not automatically removed when an asset is fully destroyed. These are design limitations for a future cleanup/metadata lifecycle review, not evidence of unauthorized access.
6. Validators 1 and 2 now run as `mfcoin` under sandboxed systemd services. Validator 3/4 process isolation and the office-local plaintext snapshot still need a working deployment credential; offsite copies are OpenPGP-encrypted and were verified in R2. GRANDPA equivocation reporting remains open.
7. Historical unissued validator obligations require an explicit governance accounting policy; new payouts must not be presented as recovery of the historical gap.

Further independent review, including external security professionals and reproducible build specialists, remains welcome. Report vulnerabilities through the process in `SECURITY.md`.

## Public evidence

- [GitHub Actions](https://github.com/PavelMuntyan/mfcoin-2/actions)
- [Regression scripts](https://github.com/PavelMuntyan/mfcoin-2/tree/main/scripts)
- [Main Net operations runbook](https://github.com/PavelMuntyan/mfcoin-2/blob/main/infra/mainnet/RUNBOOK.md)
- [Reproducible build verification](REPRODUCIBLE-BUILDS.md)
- [Main Net candidate configuration](https://github.com/PavelMuntyan/mfcoin-2/blob/main/production.mainnet.json)
