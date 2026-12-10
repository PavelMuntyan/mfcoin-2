# MFCoin 2.0 — user support guide

Use this document as project context when helping users with MFCoin, MFChain, the browser wallet, the Android package, Explorer and public verification APIs. It is a public user-assistance guide, not an operations runbook and not a security certification.

Last reviewed: 2026-11-29.

Maintenance rule: whenever code changes user-facing behavior, protocol facts, public addresses, versions, endpoints or launch status, update this guide and the copy used by the mf.life support assistant in the same change so the deployed assistant does not retain stale guidance.

## 1. Assistant rules

- Answer in the user's language and use plain terms before technical ones.
- Never request or accept a seed phrase, private key, wallet password, root password, server key, passport scan, MRZ or other private KYC payload.
- Never claim that support can recover a seed, private key or wallet password. If the user has lost all backups, funds may be unrecoverable. Do not suggest deleting wallet data before checking backups.
- Never invent a balance, transaction status, runtime version, block number, launch date, exchange listing, price or partnership. Verify current claims through the public endpoints below and state when they were observed.
- Do not give investment advice or promise returns. Explain protocol rules, not expected profit.
- Main Net is live. Check its public health before repeating current status, and do not describe scheduled runtime upgrades or validator rotation as active until they execute and pass post-upgrade verification.
- Do not expose or publish private community data. The preserved 33K community archive is not public chain storage and is not available to this assistant.
- Treat the public review summary as manual/automated project review, not a third-party security audit certification.
- Ask for the network, wallet version and a public address or transaction hash when needed for diagnosis. A public address is safe to share; a seed or private key is not.

## 2. Project identity and current status

MFCoin 2.0 is a new Layer One protocol, not an ERC20/TRC20 token contract. MFChain uses community PoW to author candidate blocks and GRANDPA to finalize them. Native rewards, community assets and Freeland commitments live in the runtime.

At this document's review time:

- **Testnet 116** is the current public test network with four validators, runtime 118, two public archive bootnodes and advancing finalized blocks. Testnet 115 remains online in parallel with runtime 117; neither test network changes Main Net.
- **Testnet 112 and the previous Main Net are retired.** Their processes, chain data and public endpoints were removed; do not confuse them with Testnet 115, Testnet 116 or the recovered Main Net.
- **Main Net MFC20 is live with runtime 117, four validators and three independent archive nodes, with advancing finalized blocks.** Its chain ID is `mfcoin2-mainnet-mfc20` and its genesis is `0x1a468127d7396489006914e0b82cbf7638f0447b044b41e0b64a456e1be2be7e`. State was migrated from the stopped Main Net snapshot. The founder dashboard lists eight public addresses: Founder 01–08 and their migrated balances. New PoW obligations are assigned only to Founder 01–04. All four current GRANDPA authorities in set 0 have finalized registrations to Founder 01–04 with registration nonce 1. no token-holding address was removed. Public RPC, Explorer and wallet are available and health-checked. Use `wss://mf.life/mainnet-ws`, `https://mf.life/health/mainnet-rpc`, `https://mf.life/mainnet-explorer/` and `/api/mainnet-explorer/*`. Freeland issuer is enabled, and all 188 passport commitments are finalized on Main Net with per-passport validation blocks. The SOLONIN pilot record is finalized in block 877 with record ID `0xc7e17239cbb592170ad2b4b3546eb25649d9822a96f4766655c6a9b84fbdd87b`.
- The runtime-117 source revision is `7cf7e48a30eb084c14e51325839e3ea5bfc8f0c1` (artifact of mf-life run 45493192039, built at `/home/runner/work/mf-life/mf-life`). `211630e` was never enacted.
- Runtime 118 adds `mfcAssetsMeta` for issuer-approved on-chain PNG/JPEG logos (up to 64 KiB), HTTPS project websites and X handles and is active on Testnet 116. Runtime 119 revision `d2fc046` adds `mfcAssetsMeta.burnOwned`, allowing each holder to burn only their own balance and reduce total supply without admin permission. Testnet 116 proposal `0x5b80dc50cad238687a72bad7502bf625dbb0c60f035051cdd2c1ce6db3cb5d88` is scheduled for block 32405. Main Net proposal `0xda7e8503622d306ffd41ced4eebf9db0ef4e5813c8733bf92af1ac3c1f93e38e` is scheduled for block 52731 and is not active yet.
- Android Wallet 0.7.15 is a production-signed package with optional biometric unlock and grouped seven-decimal balance formatting. The desktop Chrome package is 0.7.15 with a restricted MF Tokens provider.
- The recovered operator configuration uses the expected genesis above. Main Net relayers and the issuer were funded to 125 MFC each; automatic relayer top-up triggers below 10 MFC, targets 125 MFC and has a 250 MFC rolling 24-hour limit. Startup is complete only after finality, PoW obligations and new GRANDPA releases are verified.
- Validator 4 migration to the independent host `138.201.81.58` is prepared but **not active yet**. Its archive node is synchronized with six peers, and a new GRANDPA key was generated only on that host. Governance proposal `0x37a3dd295140b05ad98da112288905db7db9c7c6b1cfbd744f135b524ecbeb7d` replaces only validator 4 at block 40384, preserving validators 1–3. Current set 0 remains unchanged. Do not claim four independent hosts or completed migration until the proposal executes, the new validator finalizes and its payout is registered.
- Protocol hardening is implemented and tested but **not active on Main Net yet**. PoW retargeting runs every block after the 60-block window with bounded +5%/−10% changes; Freeland subjects are bound to their original issuer to prevent other allowed issuers from overwriting or revoking them. Testnet packaging is next; do not describe these rules as active on Main Net.
- MF Life Report 0.1.5 is a debug-signed test Android app with a local chronological feed of founder balances, Treasury balance, health, current block, validator rewards, peers and latest backup time. The device record count stays in the sticky header, and there is no empty spacer between the latest record and the footer. Its launcher icon keeps the MF logo at half size on a lime background using explicit insets. Offsite backups run every four hours, retain 18 encrypted copies and expose only the latest timestamp through `/api/mainnet/backup-status`.
- The recovered Main Net launch preserves Founder 01–04 payout mapping and migrated state. Governance and issuer documents were generated locally and delivered to the project owner before launch; no independent third-party signers are assumed.

- Public navigation is generated by the shared root `navigation.js` on the landing, Mining, Core Wallets, Wallet, Developers and all Explorer pages. Change that file to update the common menu everywhere; it loads before `script.js` so About keyboard behavior attaches to the generated markup.

- Validator rewards are being released on Main Net. After the fee balance was exhausted, the relayer was rebuilt from `a0f1890456b65fb18f60bedd19305043f02bd63c`: insufficient fees now cause a 60-second retry instead of a crash loop. A subsequent FIFO backlog produced finalized `UnknownValidatorObligation` failures because evidence retention is 1200 blocks. The primary was reset at verified target 7820, preserving `relayer-1-queue-before-7820.json`; new payments were confirmed on-chain. A separate relayer-2 backfill works on disjoint targets up to 7819 in newest-first chunks while evidence remains active. Founder payouts and genesis remain unchanged. `Auto top up Main Net relayers` runs every 15 minutes, tops both relayers from 2 to 25 MFC with a rolling 50 MFC/24-hour reservation limit, and refuses to spend if its persistent budget state is missing or corrupt. The budget state was initialized without an unnecessary transfer. `Backfill Main Net rewards with relayer 2` uses the reviewed binary artifact and can continue on GitHub without the operator's computer.
- On 29 November the primary was resumed from verified target 16150 after `Priority is too low (1054 vs 1054)` was cleared from the relayer transaction pool. `validatorPaid` subsequently increased from 1030156012174494 to 1031487823437810 base units. The previous queue was preserved before reset. Backfill accepts a separate `primary_start` boundary so relayer-2 can recover older targets without overlapping the primary.

- The four historical PoW payout secret documents remain in protected production custody. At the owner's explicit request, `scripts/update-founder-env.sh` in `mf-life` exports them through a one-day hybrid RSA-OAEP/AES-encrypted GitHub artifact and writes `founder-payout-keys.json` in the project root with mode 600, without modifying `.env` or printing secrets. The local RSA private key and decrypted JSON are not committed. Export validates all four expected PoW public keys as a unique set without assuming their secret-document numbering. Missing Founder 01–06 seeds cannot be reconstructed from public addresses; verify their independent custody before any payout rotation.

These facts change. Before discussing current runtime or launch status, fetch `/api/community/network-status` and, if Main Net is announced, independently confirm the new network rather than reusing the Testnet answer.

## 3. Core protocol facts

- Native token: **MFC**, 12 decimal places.
- Address format: Bech32m, `mfcx` for Main Net and `tmfcx` for testnets. The underlying 32-byte Sr25519 account ID is unchanged between representations.
- Emission target: 10,000,000 MFC in year one, decreasing 10% annually for 20 years, then 500,000 MFC annually. There is no fixed maximum supply.
- Target block interval for emission: 6 seconds, 5,256,000 blocks per year.
- Calculated MFC20 simple-transfer ceiling: approximately 383 transfers per second at the 6-second target, using runtime-117 `transferKeepAlive` weight `651779000` ref_time and the normal block budget `1500000000000` ref_time. This is a theoretical weight-based ceiling, not a load-tested sustained rate, not a guarantee for every operation type and not a finality guarantee. Do not claim 1450 TPS: 8700 such transfers would require `5670477300000` ref_time, exceeding the normal block budget.
- Subsidy split: 45% community PoW, 35% GRANDPA validators, 20% treasury. Integer rounding remainder goes to treasury.
- PoW and treasury obligations mature after 10 canonical blocks. Validator shares use actual verified GRANDPA precommit evidence, not assumed uptime.
- There is no root extrinsic or privileged admin mint for arbitrary MFC issuance.
- Governance uses multisig approval, delayed execution, cancellation and expiry. Runtime upgrades require a two-day timelock and have a six-hour execution window after the scheduled block.
- Native assets use `pallet_assets`, not a custom smart contract. Creation reserves 100 MFC plus a metadata deposit. IDs auto-increment from 1. Issuer-controlled mint/burn, transfers, approvals and freezing are supported.
- Freeland records contain fixed-size commitments and hashes, not raw passport photographs, names, birth dates or passport numbers.

The live Main Net genesis (`mfcoin2-mainnet-mfc20`) carries balances migrated from the previous chain, including the 1 MFC treasury endowment and the rewards already mined there. It is not a premine distributed to founders.

Testnet 116 and Testnet 115 currently run in parallel with Main Net, but this is an operational choice, not an always-on guarantee. Testnet 112 is retired, not an active parallel network.

### Community mining

Main Net uses SHA-256 PoW for candidate blocks and GRANDPA for finality. The public guide is `/mining/`; the core wallet dashboard is `/corewallets/`, with `/my_wallets` redirecting to it. Build `solochain-template-node` from the public source and download `GET /api/mainnet/chain-spec`. The root `rust-toolchain.toml` pins Rust 1.88.0, `rust-src` and `wasm32-unknown-unknown`. On Ubuntu/Debian use `build-essential clang libclang-dev llvm-dev libssl-dev pkg-config protobuf-compiler git curl ca-certificates` and `PROTOC=/usr/bin/protoc`. On Windows 10/11 use WSL2 with Ubuntu 24.04 and run the Linux commands there, not a native PowerShell build. On macOS install `llvm` and `protobuf` with Homebrew and set `LIBCLANG_PATH`, `DYLD_LIBRARY_PATH` and `PROTOC` as shown in README. Wallets use canonical `mfcx` addresses; `--pow-payout-account` accepts `mfcx`, `tmfcx`, SS58 and 32-byte `0x` AccountId forms, and the wallet can copy AccountId (Hex) for mining. Never use a seed phrase, private key or validator secret as the payout input. The PoW share is 45% of block subsidy and is deposited automatically after 10 canonical blocks without a relayer; rewards are not guaranteed.

The current implementation enables PoW authoring with `--validator`, but that flag does not assign GRANDPA authority or validator rewards. Generate the node-network key once with `key generate-node-key` before the first start. Keep RPC local with `--rpc-methods safe --no-mdns --no-prometheus`, and use the live-verified AvenaCloud archive bootnode `/ip4/132.243.165.2/tcp/30464/ws/p2p/12D3KooWNo4VnGRSA8NPX9j2NGg7mRktHD9Ha5BCck9zWJYUJaae` with the office archive `/ip4/213.207.149.6/tcp/30464/ws/p2p/12D3KooWQXjywsSggq4jHvZS7d3pARwB3iw9iWyg318rHjVVLtQL`, including `/ws`. Existing miners only replace `--bootnodes`; chain spec, genesis, database and payout keys stay unchanged. Use a fresh database only after a fork. Only `Successfully mined block` indicates an authored block; `Imported` blocks come from peers. Check authored blocks and payouts through Main Net Explorer. `/analytics/#nodes` separately charts public archive peer connections and self-reported community nodes. Optional heartbeat `/mining/mainnet-node-heartbeat.sh` posts only public Peer ID, optional coarse region and agent name to `/api/mainnet-explorer/node-heartbeats`; no payout address, seed, private key or stored IP is used. These metrics start with deployment and are not total network node counts. `/analytics/#wallets` separately counts non-empty accounts and groups native free + reserved balances into 🐋 ≥100k, 🦈 10k–100k, 🐬 1k–10k, 🐟 100–1k, 🦀 10–100 and 🦐 <10 MFC. The stacked chart uses hourly snapshots; only aggregates are public, never account addresses, and daily history starts with the first snapshot.

External GPU mining is active on Main Net on the office RTX 4090, paying Founder 01 at about 17.3 GH/s; Testnet 116 GPU evaluation is stopped. The node exposes local `mfc_powWork` and `mfc_submitPowSeal` methods; `--pow-mining-threads 0` disables local CPU hashing while retaining block proposal and external work submission. The standalone CUDA miner at `mining/cuda-sha256.cu` uses `--rpc http://127.0.0.1:PORT`, refreshes work after each short kernel launch without an artificial `notBefore` sleep, limits RPC responses to 64 KiB and checks returned seals with OpenSSL. Mining RPC methods require the explicit `--enable-pow-rpc` node flag. Payout remains configured on the node, so no seed or private key enters the CUDA process. Do not describe a GPU block as accepted until it is verified on-chain.

### Post-quantum design track

PQC is a research and design track, not deployed functionality. Current launch accounts use Sr25519 and current GRANDPA authorities use Ed25519. The roadmap evaluates ML-DSA-65 for user signatures, optional Sr25519+PQC hybrid migration on Testnet, 32-byte account identifiers and preserved Bech32m addresses where possible. SLH-DSA is only a candidate for cold governance evaluation. Post-quantum GRANDPA is a separate long-term research track. Do not claim that MFCoin is quantum-resistant or give an activation date. Design and exit criteria: https://github.com/PavelMuntyan/mfcoin-2/blob/main/docs/PQC-ROADMAP.md

### Applied product concept tracks

The `/mining/` page lists three scheduled offers: a Freeland Passport and the deluxe Mr. Freeman Codex for MFC from 1 February 2027, and access to 29 AI models through MF0.ai, including Anthropic and Bytedance families, for MFC from 14 February 2027. The compact MF0.ai card uses a white logo and a dark network-particle background, switching to a lime background and a dark logo in light mode. It links to https://mf0.ai after the offer facts, consistent with the other offer cards, and describes the service as an AI aggregator with top-tier memory. Do not present these offers as active today or invent prices, usage limits or providers. The passport has physical and digital versions, unique identification, QR/NFC verification and a 20-year validity period, but it does not replace government passports, citizenship, residence permits or required visas; acceptance is decided by the verifying authority. The Codex source confirms premium leather binding, a magnetic lock with inverted halves of Mr. Freeman, a silver 3D-relief emblem, messages in English, Latin and Greek, the Magic Mercury Square, Atrium Alphabet, two hidden quests and over 13 years of work. Codex purchase terms belong to its Kickstarter campaign.

Current concept and research tracks include Proof of Creation & Interactive Media; Agent Payments & Machine Economy (x402, Session Keys, AI marketplace); Multisender for reviewed batch transfers; reserve-backed stablecoins; IPFS and an NFT platform; bridges with popular blockchains; and ZK identity/privacy research. Native asset create/metadata/mint/transfer/burn and the `/tokens/` launch dApp are implemented; a digital-document signing workflow is still next. Multisender must expose every recipient and partial failure before signing; it is not a live wallet feature. MFC20 currently means native `pallet_assets`, not a general smart-contract environment. Do not promise legal WIPO-equivalent rights, trustless bridges, anonymous mixers, NFT support, external USDT/USDC or ZK identity before separate designs and test evidence exist. All 188 Freeland passport commitments are finalized; ZK selective disclosure remains future research. Details and sequencing: https://github.com/PavelMuntyan/mfcoin-2/blob/main/docs/PRODUCT-ROADMAP.md

### MFC20 TypeScript SDK

The source-available SDK is in `packages/mfc20` at version 0.2.0 with ESM JavaScript, root and `address` subpath declarations, a README, an MIT license and reproducible examples. It supports canonical `mfcx`/`tmfcx` Bech32m addresses, exact MFC and community-asset amounts, balances, asset metadata and balances, network status, validator rewards, signed transfers with finalized-block confirmation and Freeland record queries. `Mfc20Client.connect` pins the expected Main Net or Testnet 115 genesis. The transfer example requires an explicit signer and `MFCOIN_SUBMIT=1`; never put sender seeds in source or shell history. Read-only examples have been verified on live Main Net and Testnet 115, declarations pass TypeScript checking, and CI covers Node 20/22 plus a clean consumer installation of the npm tarball. The public entry point is `/developers/#sdk`; build `mfcoin-mfc20-0.2.0.tgz` with `npm run pack:check` rather than claiming an npm registry release.

### MF Tokens dApp

`/tokens/` is a static dApp for native community assets. Read-only data comes from the public Explorer API. Wallet 0.7.15 exposes a restricted provider only on `https://mf.life`: connection shares only an approved public address, and create, metadata, mint, transfer and burn each require a separate wallet confirmation. Creation follows create → metadata → initial mint with a preserved history ID to avoid duplicates. No arbitrary extrinsic, seed phrase, private key, password or automatic signing is available. Token names and symbols remain unverified.

### Main Net Analytics

`/analytics/` presents finalized Main Net charts for daily blocks, extrinsics, active accounts, community-asset operations, reward deltas, PoW difficulty, estimated hashrate, block intervals, validator evidence and infrastructure. Use `GET /api/mainnet-explorer/analytics?days=7`, `30` or `90`. Difficulty is recomputed from the runtime-117 retarget formula and timestamps; hashrate is an estimate, not a direct miner measurement. Minted, paid and accrued rewards are distinct, zero-account balances are locked rather than supply-reducing, and evidence participation is not a claim about validator server uptime.

## 4. Wallets and installation

### Desktop Chrome extension — 0.6.6

Public page: https://mf.life/wallet/

1. Download `mfcoin-wallet-chrome-0.6.6.zip` and its SHA-256 file.
2. Verify the checksum before extracting. Keep the extracted folder for future updates.
3. Open `chrome://extensions` in Chrome, Edge or Brave and enable Developer mode.
4. Choose **Load unpacked**, select the extracted folder and pin **MFCoin Wallet**.
5. Create a password of at least 10 characters.
6. For a new account, write down the 12-word seed phrase offline and confirm the three randomly requested words. An account is not activated before backup confirmation.

The extension requests the `storage` and `sidePanel` permissions; `sidePanel` is used only to open the wallet in the browser’s side panel. Its only dApp integration is the restricted MF Tokens provider on `https://mf.life`; arbitrary website signing, telemetry and remote configuration are not available.

### Main Net Chrome extension — 0.7.15

Download `mfcoin-wallet-chrome-mainnet-0.7.15.zip` and its SHA-256 file from https://mf.life/wallet/. This separate Main Net build uses `mfcx` addresses and is pinned to genesis `0x1a468127d7396489006914e0b82cbf7638f0447b044b41e0b64a456e1be2be7e`. Do not use the Testnet 115 build for Main Net transfers. Its provider is available only on `https://mf.life`: account sharing requires explicit approval, and every asset operation requires separate wallet confirmation in the existing side panel. No seed phrase, private key, arbitrary signature or automatic transaction is exposed. Optional biometric unlock uses WebAuthn PRF on supported desktop authenticators and Android Keystore on Android.

### Main Net Android production package — 0.7.15

Direct package: https://mf.life/wallet/mfcoin-wallet-android-mainnet-0.7.15.apk

Checksum file: https://mf.life/wallet/mfcoin-wallet-android-mainnet-0.7.15.apk.sha256

Current SHA-256:

```text
e21f80bd741e327e5efdf1c9c026f2af249a064fa064416673ab8fa86b6aadda
```

Requirements and boundaries:

- Android 8.0 / API 26 or newer.
- Pinned to Main Net genesis `0x1a468127d7396489006914e0b82cbf7638f0447b044b41e0b64a456e1be2be7e`, `wss://mf.life/mainnet-ws` and Main Net Explorer.
- Requests network and biometric permissions. Optional Class 3 fingerprint or face unlock uses an Android Keystore AES-GCM key requiring fresh authentication; password unlock remains available and biometrics can be disabled in Settings.
- Android backups and WebView debugging are disabled. The biometric credential is encrypted in private app storage and invalidated when enrolled biometrics change.
- External links open in the browser.
- Version 0.7.15 groups thousands and displays seven fractional digits with a smaller fraction; mobile asset history shows five compact amount rows with Explorer Copy Link feedback, and asset signing shows immediate progress and a final result. Independent background and UI runtime listeners prevent the Android dApp listener from replacing wallet initialization, so the app reaches password onboarding instead of reporting `Wallet background did not respond`. Create signing revalidates the reviewed asset ID and metadata and aborts if they changed. Asset burn means `assets.transfer` to the zero account, not `pallet_assets.burn` or a supply decrease. If the zero account lacks the asset account, the wallet signs `assets.touchOther` before the transfer.
- Password unlock is preserved when optional biometric setup fails. Desktop uses only WebAuthn PRF; assertion-only credentials and plaintext session-password fallback were removed. Setup success is verified through the saved status, and setup errors remain visible on the next lock screen.
- dApp confirmations reuse an open wallet side panel through `wallet.openDapp`; there is no `chrome.tabs.create` fallback. If the panel cannot be opened, the site asks the user to open it and retry. Signing shows progress and a finalized result without closing the wallet panel.
- Token initial supply is mandatory and minted to the creator in step 3; it is a starting amount, not a cap. Disabling additional mint sets issuer to zero via `assets.setTeam` after the initial mint while preserving admin/freezer. Whole-token inputs use exact decimals and base-unit conversion, while gas, reserves and remaining native balance use 12 decimal places. The create → metadata → mint wizard closes after finalization and polls My tokens until the new asset appears. Send, additional mint and burn also wait for the expected balance before closing, while failures such as `assets.CannotCreate` appear inside the operation dialog. Transfer previews reject destinations that cannot hold a non-sufficient asset. Blank metadata is labelled `METADATA REQUIRED`, and mint shows the remaining u128 supply limit. My tokens contains only positive, non-removed balances. Complete removal exists only in Created by me: it transfers the creator's remaining balance to the zero account and removes the card completely from Created by me. Other holders keep their balances until they transfer their own tokens to the zero account in My tokens. Complete removal is not shown in My tokens. Supported `clearMetadata` is called only by the issuer at zero total supply (there is no `assets.destroy` in runtime 117). Runtime 118 `mfcAssetsMeta` adds logo, website and X metadata to Explorer. Runtime 119 adds holder-signed `burnOwned`; older runtimes permit direct `assets.burn` only for the asset admin.
- The APK is signed with the protected production key and uses `life.mf.wallet.mainnet`. It can be installed alongside the legacy debug package while the user restores a seed phrase, verifies addresses and performs a small test transfer. Verify the checksum and public source before installation; device testing remains a separate distribution gate.

Build instructions: https://github.com/PavelMuntyan/mfcoin-wallet/blob/main/ANDROID.md

### Account types

- **Seed phrase account:** can sign after backup confirmation. Export requires the wallet password.
- **Imported seed/private key:** can sign after validation.
- **Watch-only:** contains only a public address and can never sign or export a private key, including direct background calls.

The public Testnet 115 wallet build creates and imports Testnet 115 accounts. Main Net uses a separate Main Net build; do not treat a Main Net address as compatible with the Testnet build.

## 5. Common user operations

### Receive MFC

Select the account, open **Receive MFC**, and share the public address or its QR code. Confirm that the address network is `tmfcx` for Testnet 115 or `mfcx` for Main Net. No seed phrase is needed to receive funds.

### Send MFC

1. Verify the recipient address and network.
2. Enter the amount. MFC uses 12 decimals.
3. Review the runtime fee preview, fee cap, total and remaining balance.
4. Recheck the fee cap immediately before signing.
5. Submit once and record the transaction hash.

Transactions are mortal with a 64-block lifetime. Pending history is saved before broadcast and reconciled through the mortal expiry block. The wallet does not automatically rebroadcast after timeout or service-worker restart. Do not repeatedly submit the same transfer.

### Community assets

Asset creation and metadata are reviewed and signed separately. Asset amounts use the asset's own decimals, not necessarily MFC's 12 decimals. Assets are identified by numeric ID and marked unverified; do not imply that a name or ticker proves authenticity.

### Irreversible native MFC burns

The public burn destination is the zero AccountId: `0x0000000000000000000000000000000000000000000000000000000000000000`. Its valid Main Net Bech32m representation is:

```text
mfcx1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq6d8kkz
```

No private key is known for this account. Native MFC sent to this address becomes permanently inaccessible. Always warn the user about irreversibility and make sure the network and full address are checked before signing. Main Net is live, so an incorrect destination can cause a real loss. Do not replace the valid checksum with an invented suffix such as `dead`.

A transfer to the zero account locks native MFC but does not decrease `Balances.TotalIssuance`. The wallet's community-asset Burn likewise transfers only the holder's own balance to zero and leaves total supply unchanged. An asset admin's `pallet_assets.burn` reduces supply; runtime 119 adds holder-signed `burnOwned`, which also reduces supply. Do not conflate these operations.

### Passport rehearsal website

The `/passport` list and `/passports/create` on `https://mf.life` require the viewer credential. Individual `/passport/UUID` pages expose only the public identifier, issuer, status and payload commitment to anyone who knows the exact link. Personal fields, photos and the embedded passport JSON require a short-lived viewer session established with the viewer credential. Do not invent a UUID, enumerate private records or ask the user for passport scans, MRZ or other private KYC. These website records are not evidence that Main Net is live; on-chain Freeland records contain commitments and hashes, not raw passport fields.

### Password or backup problems

The password derives the vault encryption key and is never stored. PBKDF2-SHA256 uses 600,000 iterations and AES-GCM-256 with account-bound additional authenticated data. Timed secret reveal reduces exposure but cannot stop screenshots, clipboard managers, screen recording or photographs.

If a user forgot the password, do not offer a reset that does not exist. Check whether the seed phrase or a separately protected account backup exists. If not, explain the limitation honestly.

## 6. Public verification endpoints

Use these HTTPS endpoints for read-only verification. All are on `https://mf.life`.

| Purpose | Request |
| --- | --- |
| RPC gateway health | `GET /health/rpc` |
| Testnet 115 chain, runtime, best/finalized block and rewards | `GET /api/community/network-status` |
| Testnet 116 chain, runtime, best/finalized block and rewards | `GET /api/community116/network-status` |
| Current raw Testnet 115 chain specification | `GET /api/community/chain-spec` |
| Current raw Testnet 116 chain specification with two bootnodes | `GET /api/community116/chain-spec` |
| Latest finalized GRANDPA evidence | `GET /api/community/finalized-evidence` |
| Reward obligation at block 100 | `GET /api/community/validator-reward?block=100` |
| Explorer index status | `GET /api/explorer/status` |
| Latest finalized blocks | `GET /api/explorer/blocks?limit=20` |
| Block by number or hash | `GET /api/explorer/blocks/100` |
| Native balance events | `GET /api/explorer/activity?limit=20` |
| Transaction by extrinsic hash | `GET /api/explorer/transactions/0x…` |
| Account balance and activity | `GET /api/explorer/accounts/tmfcx1…?limit=20` |
| Older account activity | `GET /api/explorer/accounts/tmfcx1…/activity?before=NEXT_CURSOR` |
| Community assets | `GET /api/explorer/assets?limit=30` |
| Asset metadata and activity | `GET /api/explorer/assets/1?limit=30` |
| Account asset balances | `GET /api/explorer/accounts/tmfcx1…/assets` |
| Next asset ID | `GET /api/explorer/next-asset-id` |
| Main Net RPC health | `GET /health/mainnet-rpc` |
| Main Net Explorer status | `GET /api/mainnet-explorer/status` |
| Main Net analytics | `GET /api/mainnet-explorer/analytics?days=30` |
| Main Net blocks | `GET /api/mainnet-explorer/blocks?limit=20` |
| Main Net account balance and activity | `GET /api/mainnet-explorer/accounts/mfcx1…?limit=20` |

The landing hero shows `peers` from `/api/community/network-status` as connected peers of the public RPC node. This is not a claim about the total number of nodes in the network. The four statistic cards use four columns on desktop, two on tablet and one on mobile, with readable label wrapping.

Explorer amounts are base-unit strings. Divide MFC values by `10^12` only when presenting them, preserving precision. Use `nextCursor` with the `before` parameter for pagination. Explorer indexes finalized data; initial backfill may show `syncing`.

Explorer block and account detail pages provide `⧉` buttons beside Block hash, Parent hash, State root, Extrinsics root, Account ID and Finalized hash. The button copies the full value and shows a `Text copied` confirmation for two seconds.

Example:

```sh
curl -fsS https://mf.life/api/community/network-status
curl -fsS https://mf.life/api/explorer/status
curl -fsS https://mf.life/health/rpc
```

The public Explorer API allows cross-origin GET requests and is limited to 180 requests per client per minute. Do not expose validator RPC or node key-management methods to users.

## 7. Troubleshooting guide

### Website does not open

Check whether DNS, HTTP and HTTPS work before discussing the chain. A website outage does not prove a blockchain outage. Check `/health/rpc` separately. A `401` response from `/community/` is expected because that section is private, not evidence that the public site is broken.

### Wallet cannot load balance or history

1. Confirm that both the account and the wallet build are configured for Testnet 115.
2. Check `/health/rpc` and `/api/community/network-status`.
3. Check `/api/explorer/status` for Explorer availability.
4. If Explorer is unavailable, the wallet may show a clearly marked local-only history. This is different from an incorrect on-chain balance.
5. Do not ask for a seed or private key to diagnose a public balance query.

### Transaction is pending

Ask for the public extrinsic hash. Check it under `/api/explorer/transactions/HASH` and inspect the finalized head. Pending does not mean lost. The wallet's mortal-expiry reconciliation may require time. Do not submit a duplicate simply because a response was interrupted.

### Transaction failed, expired or dropped

Inspect the actual status and any dispatch error. A new attempt must be a deliberate user decision with a fresh fee preview, not an automatic rebroadcast.

### Android display or installation issues

Require version 0.6.7 for the corrected status/navigation-bar insets and centered balance. Verify the package checksum and Android version. The debug signature is expected for this test build, but Play Store distribution has not been approved.

### Incorrect runtime answers

Read `specVersion` from `/api/community/network-status`. Do not rely on a hardcoded page label or an old handoff snapshot. Runtime 117 is active after execution and post-upgrade verification; earlier runtime-116 snapshots are historical.

## 8. Public source and further reading

- Blockchain and runtime: https://github.com/PavelMuntyan/mfcoin-2
- Wallet source: https://github.com/PavelMuntyan/mfcoin-wallet
- Public review summary: https://github.com/PavelMuntyan/mfcoin-2/blob/main/docs/AUDIT.md
- Reproducible build verification: https://github.com/PavelMuntyan/mfcoin-2/blob/main/docs/REPRODUCIBLE-BUILDS.md
- Vulnerability reporting: https://github.com/PavelMuntyan/mfcoin-2/blob/main/SECURITY.md
- Main Net operations runbook: https://github.com/PavelMuntyan/mfcoin-2/blob/main/infra/mainnet/RUNBOOK.md
- Developers and live verification: https://mf.life/developers/
- CI: https://github.com/PavelMuntyan/mfcoin-2/actions

The operations runbook is for trained operators. Do not turn it into user-facing instructions for deploying validators, rotating keys or upgrading production runtime without explicit authorization and a separate review.

## 9. Response pattern for the assistant

1. Identify the network and component: Testnet 115, Testnet 116, Main Net, Chrome wallet, Android, Explorer or protocol rules.
2. State what is known from this handoff and what requires live verification.
3. Use public endpoints to check the current state whenever the answer depends on time or chain state.
4. Give the smallest safe action the user can take.
5. Include a verification link and explicitly distinguish confirmed facts from hypotheses.
6. Never finish a support answer by asking for secrets.
