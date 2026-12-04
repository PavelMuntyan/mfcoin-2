# MFCoin Main Net runbook

Main Net must not start until Testnet 115 has executed runtime 117 after its scheduled block and passed finality, reward, Explorer and wallet checks. Staging files and exporting a chain spec do not start a chain.

## Layout and trust boundaries

| Server | Validators | Validator RPC | Validator P2P | Archive RPC / P2P |
| --- | --- | --- | --- | --- |
| Moldova `132.243.165.2` | 1, 2 | 9980, 9981 | 30460, 30461 | 9984 / 30464 |
| Office `213.207.149.6` | 3, 4 | 9982, 9983 | 30462, 30463 | 9984 / 30464 |
| Primary web host `65.108.230.60` | stopped | stopped | stopped | stopped |

Active hosts stage files in `/opt/mfcoin-mainnet`. Chain data is in `/var/lib/mfcoin-mainnet`. Validators 1 and 2 run as the unprivileged `mfcoin` user under systemd with `ProtectSystem=strict`, `ProtectHome=yes`, `NoNewPrivileges=yes`, `PrivateTmp=yes` and `AF_NETLINK` permitted for litep2p interface discovery. Validators 3 and 4 run under PM2 after an emergency rollback restored finality. A future non-root migration requires a multinode production rehearsal and immediate PM2 rollback on any health failure.

Each host stores only its own two validator and historical payout documents. After the reward-relayer launch, each host also stores only its own relayer document with mode 600 for the persistent local process. Treasury documents stay in the protected deployment secret store and are exposed only to short-lived jobs. Governance documents remain in independent signer vaults and must not be uploaded to GitHub, workflow artifacts or either host. Bootstrap needs only the public governance addresses from `production.mainnet.json`. Never print secret JSON, seed phrases or private keys. Validator RPC ports 9980–9985 are local-only. Public clients use the archive gateway, never a validator. On a host that also serves the website, set `MFC_WEB_PORTS="80 443"` when configuring UFW; never enable default-deny incoming without preserving existing public services.

## Governance custody

Before launch, at least two signers must each hold their own document in an independent 1Password or Bitwarden vault under their control, not a shared project vault. Each signer creates an encrypted offsite backup, stores its decryption passphrase separately and performs a restore onto a clean device. The restored document is valid only when its public key matches the corresponding `governanceSignatories` entry; never compare or transmit the secret phrase in chat or logs. Remove the governance documents from the shared GitHub environment after these restores are confirmed. Runtime approvals must use the independent signer copies.

## Pre-launch

1. Confirm the Testnet 115 runtime-117 proposal executed and all post-upgrade checks passed.
2. Run `scripts/check-mainnet-config.mjs` and export the raw spec on both servers with `MFCOIN_PRODUCTION_CONFIG` pointing to `production.mainnet.json`.
3. Compare raw-spec SHA-256 hashes. Run `scripts/verify-mainnet-genesis.mjs`; it must report runtime 117, the exact four configured authority IDs, the configured governance 2-of-3 account, exactly one funded account, zero reserved/frozen balances and `1000000000000` base units (1 MFC).
4. Record the expected genesis hash after starting validator 1. Every other node and every launch check must use the same hash.
5. Confirm both servers pass `pm2 status`, have time synchronized, have at least 20 GiB free, and have a fresh backup. Confirm UFW and the local-only RPC rules.

## Start

Run backup commands as `root`, not as the web deployment user. Check validators 1 and 2 with `systemctl status` and validators 3 and 4 with `pm2 status`, then verify every local RPC port independently.

```bash
MFC_MAINNET_START=1 MFC_MAINNET_DATA=/var/lib/mfcoin-mainnet \
  bash /opt/mfcoin-mainnet/deploy-mainnet-validators.sh
```

Read validator 1's public peer ID from its node key, then start validators 3 and 4 on failover with:

```bash
MFC_MAINNET_START=3 MFC_MAINNET_BOOTNODE=/ip4/65.108.230.60/tcp/30460/p2p/PEER_ID \
  bash /opt/mfcoin-mainnet/deploy-mainnet-validators.sh
```

Do not start a validator with an empty or reused chain database from another network. PoW payout destinations come only from the four active public `founderPayouts` entries in `founder-payouts.mainnet.json`, which is deliberately separate from the strict genesis config: validator indices 1–4 map to Founder 01–04. The older `payout-*.json` documents remain protected custody/backups for historical recipients but are not read by the Main Net validator start script. After the four validators finalize blocks, start one archive per server with `MFC_MAINNET_BOOTNODE` set to a validator multiaddress. Primary uses RPC/P2P 9984/30464 and failover 9985/30465.

Run the protected bootstrap job after finality is confirmed. It verifies the genesis hash and runtime, then uses `transferKeepAlive` to fund two relayers with 0.05 MFC each and three governance signers with 0.01 MFC each. Already funded recipients are skipped on a retry; fresh zero-balance recipients can be resumed after a partial failure, while partial balances and used empty accounts require manual review. Each submission pins the treasury nonce and verifies it after finalization. Register validator payouts and start reward relayers only after this succeeds. The protected `Register Main Net founder payouts` workflow pins the reviewed `mfcoin-2` revision and expected genesis, uses each host's validator documents without printing them, obtains the current registration nonce through RPC and confirms the Founder 01–04 destination at the finalized block. The protected `Start Main Net reward relayers` workflow builds `reward_relayer` from the pinned revision, verifies the binary hash and genesis on both hosts, starts independent persistent queues from target 100 and waits for `validatorPaid > 0`. If the fee account is exhausted, `Auto top up Main Net relayers` raises accounts below 10 MFC to 125 MFC within a 250 MFC rolling 24-hour budget and confirms a new validator payment. Its missing budget state must be initialized explicitly once through `initialize_state`; the manual `Top up Main Net relayers` workflow remains available for a separately approved amount. Run only one active relayer at a time unless their block ranges are partitioned; concurrent duplicate releases cause `Priority is too low` conflicts. After verified targets 3400–3410, primary remained online with zero restarts while the duplicate relayer was intentionally stopped. The updated relayer skips `Missing justifications` and `No FRNK justification in target block` with an explicit log instead of exiting and entering a restart loop; malformed proofs remain hard failures. On the primary host it connects to Validator 1 RPC and fails over to Validator 2 and then the archive when `MFC_RELAYER_FALLBACK_WS_URLS` is configured. Only transport and timeout errors trigger failover. Outdated or lower-priority duplicate transactions wait six seconds on the same endpoint so the earlier nonce can finalize; invalid or unpaid transactions exit for a controlled PM2 restart instead of cycling through endpoints. Failed submission batches and obligations whose RPC status cannot be refreshed remain in the persistent queue. Deployment verifies a new increase in `validatorPaid`, not merely a value above zero. Finally run `Verify Main Net launch` with the expected genesis hash; it checks all six nodes, finality, GRANDPA evidence, rewards, archive synchronization and `author_submitExtrinsic`.

## Routine checks and backups

`monitor-mainnet.sh` checks local RPC health, peers, synchronization, advancing finality, monotonic `validatorPaid` and `treasuryPaid`, and stalls of more than 60 minutes for validator payments or 15 minutes for Treasury payments. It writes a mode-600 JSON status file and exits nonzero on failure. Run it every five minutes from root's crontab and send nonzero exits to the system logger.

`backup-mainnet.sh` stores configuration, that server's validator/payout secrets, network keys and PM2 state in `/var/backups/mfcoin-mainnet`. Each snapshot is encrypted as `mainnet-*.tar.gz.gpg` with the public OpenPGP key in `/opt/mfcoin-mainnet/backup-public.pem`; the corresponding private key remains only in the owner's offline storage. Archives and checksums are mode 600, the directory is mode 700, and the unencrypted temporary tar is removed after GPG encryption. It keeps 14 local encrypted archives. Copy backups to separate encrypted offline storage through a controlled process; never upload them to GitHub artifacts or the public web root.

Before upgrading or replacing a node, create a backup, validate its OpenPGP packets with `gpg --list-packets ARCHIVE`, and verify its checksum with `sha256sum -c`. Restore and `tar -tzf` verification require the owner's offline private key.

## Mandatory change guard

Treat finality, payouts and public-node connectivity as production invariants, not optional observations. A change is rejected when a public Peer ID changes, either public node has fewer than 20 peers, either node loses more than 10% of its peers and more than 5 peers at once, finalized height or any paid counter decreases, finality lag exceeds 50 blocks, or runtime changes without explicit approval. The delayed check also requires finalized height and all three paid counters to increase.

`upgrade-node-binary.sh` enforces the local Peer ID, peer-count and reward checks and restores the previous binary on failure. Its health check must not be bypassed. Before any node replacement, record both snapshots from the `mf-life` checkout and require the transition check to pass:

```bash
node scripts/mainnet-change-guard.mjs capture /tmp/mainnet-before.json NODE1_PEER_ID NODE2_PEER_ID
node scripts/mainnet-change-guard.mjs capture /tmp/mainnet-after.json NODE1_PEER_ID NODE2_PEER_ID
node scripts/mainnet-change-guard.mjs check /tmp/mainnet-before.json /tmp/mainnet-after.json
# Repeat after the observation window:
node scripts/mainnet-change-guard.mjs check /tmp/mainnet-before.json /tmp/mainnet-after.json --require-growth
```

Binary or database changes require an isolated replay of real historical blocks before the canary. Start with one archive, never all nodes or a validator first, and preserve its previous binary and database. Do not update working miners merely to match a new candidate. A reset of a node base path requires separate approval and a prior copy of `network/secret_ed25519`; restoring the same public Peer ID is mandatory. Never treat an RPC `200` response alone as proof that miners reconnected.

## Controlled restart

A controlled stop targets validators 1 and 2 through systemd and validators 3 and 4 through PM2, plus archives and relayers through PM2 on the corresponding hosts, without deleting chain data or relayer queues. Restart with the same expected genesis and `founder-payouts.mainnet.json`, then start only one relayer with the reviewed binary. Do not treat the restart as complete until finality advances and fresh PoW and GRANDPA payouts are verified on-chain.

## Stop, cancel and recover

For a planned stop, stop archives and relayers with `pm2 stop`, then stop validators 1 and 2 with `systemctl stop` and validators 3 and 4 with `pm2 stop`. Run `pm2 save`. Stop archives before validators. Do not delete chain data.

To cancel a not-yet-public launch, stop all `mfc-mainnet-*` processes on both servers, disable any Main Net gateway virtual host, and preserve data and backups for diagnosis. Do not reuse the same genesis after a public launch; a restart requires an explicitly versioned chain ID and newly reviewed configuration.

To replace a server, stage the same reviewed binary and raw spec, restore only that server's validator/payout documents and network keys, verify file modes, then start its validators with the surviving server as bootnode. Confirm finality before starting the archive. If validator keys are lost or compromised, stop and use the governance GRANDPA-rotation procedure; never silently substitute new authorities.

For data recovery, restore into a separate directory first, compare configuration and key hashes with the backup, and avoid running two copies of the same validator key simultaneously.

## Owner-requested payout-key export

The four historical PoW payout documents remain in the protected production secret store. In the `mf-life` checkout, the owner can run `bash scripts/update-founder-env.sh`. The command uses the local RSA key pair in `.founder-export`, publishes only a hybrid RSA-OAEP/AES-encrypted one-day artifact, decrypts locally and writes `founder-payout-keys.json` in the project root with mode 600. It does not modify `.env`. Never print or commit the decrypted file, `.env`, `.founder-export` or their backups. Missing Founder 01–06 seeds cannot be recovered from public addresses.

## Runtime upgrade

Prepare and test the new runtime on Testnet first. Use the reviewed governance 2-of-3 workflow with a pinned artifact run ID and proposal ID. Verify the proposal's code hash, execution block and expiry before signing. After execution, check `specVersion`, best and finalized block progress, GRANDPA evidence, reward totals, archive synchronization, Explorer and wallet. A failed Testnet upgrade blocks Main Net launch or the corresponding Main Net upgrade.
