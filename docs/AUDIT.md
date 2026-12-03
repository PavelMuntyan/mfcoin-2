# Public security review summary

Last updated: 2026-12-03.

This document records manual and automated project review, including AI-assisted review. It is not a third-party security certification and does not guarantee the absence of vulnerabilities.

## Reviewed scopes

| Component | Reviewed revision or evidence |
| --- | --- |
| Active runtime 117 | `211630eb3aad4b6e986422a7ddc24cde44d9aa9e` |
| Runtime 120 and Substrate SDK candidate | `8fc5dbbd7414273570cbc809550d3aa2c2300324` (`sdk-upgrade`) |
| Runtime upgrade tooling | `a3b56b4322b6ecaa04cc5fd8460002d1bb02bb81` |
| Wallet 0.7.15 | `6e97257` |
| Website, Explorer, assistant and release content | `15b8db3` |

Main Net remains on runtime 117. The expired runtime-119 and validator-4 proposals at blocks 52731 and 40384, plus the duplicate rotation, were cancelled through the recovered 2-of-3 governance account. Runtime 120 is scheduled as proposal `0x26f070944b17d437e6fb1428702b65ac5a5d8cbc308b5f81ad3fddedd2e4cfe9` for block 111479, with expiry at block 115079; it is not active yet. The SDK candidate remains a separate branch decision.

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
- Website: 154 tests passed and one optional PostgreSQL migration test was skipped. Validator migration tests cover all four indices and verify PM2 rollback after a failed systemd health check.
- MFC20 SDK: TypeScript checking and clean package verification passed.
- SDK candidate `8fc5dbb`: 94 Rust tests passed, one large synthetic test remained ignored, Clippy passed for default and all features, and documentation plus locked release examples built successfully.
- Isolated production-candidate, validator-release, durable-relayer, delayed-finality, quorum-loss/recovery and reorg scenarios passed. The multinode test finalized again after quorum recovery and adopted the canonical branch.
- Candidate CI run `47214173668` passed the isolated production rehearsal and published source-pinned binaries for `847493d`. A fresh candidate rehearsal again passed quorum loss/recovery and canonical reorg. The artifact manifest self-checksum defect was corrected separately in mf-life `5a430b8`.
- Runtime 120 source `8fc5dbbd7414273570cbc809550d3aa2c2300324` built reproducibly with srtool in run `47048396734`; the scheduled proposal's code hash was verified against that artifact, but no runtime has been activated from it.
- JavaScript dependency review reported zero known production vulnerabilities for the website, wallet and MFC20 SDK. A fresh `cargo audit` on 2026-12-03 still reported 25 vulnerabilities and 26 allowed warnings in the Rust lockfile, plus 15 advisories in the recovered node-binary dependency set; these are disclosed upstream remainder, not a zero-vulnerability claim.
- Public links and live health checks passed: Main Net remained synced on runtime 117 with two public peer series and increasing validator payouts.

## Findings resolved in this review

- Landing and assistant text no longer describes Main Net as an unlaunched candidate or Testnet 112 as current.
- Burn guidance distinguishes zero-account transfers from supply-reducing `pallet_assets.burn` and runtime-119 `burnOwned`.
- Roadmap and release content now identify the live Main Net, Wallet 0.7.15 and Runtime 120 as an inactive candidate.
- The asset-creation review race described above is fixed and covered by dedicated tests.

## Remaining gates and limitations

1. Governance custody was restored from the signers' offline documents and verified against the on-chain 2-of-3 account without generating replacement keys. Runtime 120 still must execute inside its scheduled window and pass production smoke tests before the upgrade can be considered complete.
2. The SDK candidate remains on `sdk-upgrade`; its CI and reproducible-build evidence is reviewed, but merging that branch is separate from activating Runtime 120 through governance.
3. The remaining Rust advisories come from the latest published upstream Substrate/libp2p dependency set. They were not hidden by disabling `cargo audit`; a compatible patched upstream set or a reviewed backport is still required.
4. Android 0.7.15 has a protected production-signed package with application ID `life.mf.wallet.mainnet`, installable beside the legacy debug package. Physical-device biometric, persistence, signing and distribution checks remain separate milestones.
5. `lockMint` sets issuer to zero, so it also prevents later issuer-approved project-metadata changes. Custom project metadata is not automatically removed when an asset is fully destroyed. These are design limitations for a future cleanup/metadata lifecycle review, not evidence of unauthorized access.
6. Validators 1 and 2 run as `mfcoin` under sandboxed systemd services. Validators 3 and 4 run under PM2 after an emergency rollback restored finality and payments. A future migration requires a multinode production rehearsal. Office creates OpenPGP-encrypted local snapshots; offsite copies are separately encrypted and verified in R2. GRANDPA equivocation reporting remains open.
7. Historical unissued validator obligations require an explicit governance accounting policy; new payouts must not be presented as recovery of the historical gap.

Further independent review, including external security professionals and reproducible build specialists, remains welcome. Report vulnerabilities through the process in `SECURITY.md`.

## Public evidence

- [GitHub Actions](https://github.com/PavelMuntyan/mfcoin-2/actions)
- [Regression scripts](https://github.com/PavelMuntyan/mfcoin-2/tree/main/scripts)
- [Main Net operations runbook](https://github.com/PavelMuntyan/mfcoin-2/blob/main/infra/mainnet/RUNBOOK.md)
- [Reproducible build verification](REPRODUCIBLE-BUILDS.md)
- [Main Net candidate configuration](https://github.com/PavelMuntyan/mfcoin-2/blob/main/production.mainnet.json)
