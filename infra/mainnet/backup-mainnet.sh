#!/usr/bin/env bash
set -euo pipefail
umask 077

ROOT=${MFC_MAINNET_ROOT:-/opt/mfcoin-mainnet}
DATA=${MFC_MAINNET_DATA:-/var/lib/mfcoin-mainnet}
BACKUP_ROOT=${MFC_MAINNET_BACKUP_ROOT:-/var/backups/mfcoin-mainnet}
KEEP=${MFC_MAINNET_BACKUP_KEEP:-14}
PUBLIC_KEY=${MFC_MAINNET_BACKUP_PUBLIC_KEY:-/opt/mfcoin-mainnet/backup-public.pem}
GPG_HOME=${MFC_MAINNET_BACKUP_GPG_HOME:-/opt/mfcoin-mainnet/backup-gnupg}

if [[ ! "$KEEP" =~ ^[1-9][0-9]*$ ]]; then
  echo "MFC_MAINNET_BACKUP_KEEP must be a positive integer" >&2
  exit 1
fi
for required in "$ROOT/production.mainnet.json" "$ROOT/chain-spec-raw.json" "$ROOT/secrets" "$PUBLIC_KEY"; do
  if [[ ! -e "$required" ]]; then
    echo "Required Main Net backup input is missing: $required" >&2
    exit 1
  fi
done

install -d -m 700 "$BACKUP_ROOT" "$GPG_HOME"
GNUPGHOME="$GPG_HOME" gpg --batch --import "$PUBLIC_KEY" >/dev/null 2>&1
RECIPIENT=${MFC_MAINNET_BACKUP_GPG_RECIPIENT:-$(GNUPGHOME="$GPG_HOME" gpg --list-keys --with-colons | awk -F: '$1 == "pub" { print $5; exit }')}
if [[ -z "$RECIPIENT" ]]; then
  echo "No GPG recipient found in $PUBLIC_KEY" >&2
  exit 1
fi
timestamp=$(date -u +%Y%m%dT%H%M%SZ)
stage=$(mktemp -d "$BACKUP_ROOT/.staging-$timestamp.XXXXXX")
plaintext="$BACKUP_ROOT/.mainnet-$timestamp.tar.gz"
archive="$BACKUP_ROOT/mainnet-$timestamp.tar.gz.gpg"
trap 'rm -rf "$stage"; rm -f "$plaintext"' EXIT
chmod 700 "$stage"
mkdir -p "$stage/config" "$stage/network-keys"
cp -a "$ROOT/production.mainnet.json" "$ROOT/chain-spec-raw.json" "$ROOT/secrets" "$stage/config/"
if [[ -f "$ROOT/founder-payouts.mainnet.json" ]]; then
  cp -a "$ROOT/founder-payouts.mainnet.json" "$stage/config/"
fi
if [[ -f "$ROOT/target/release/solochain-template-node" ]]; then
  "$ROOT/target/release/solochain-template-node" --version > "$stage/node-version.txt"
fi
if [[ -d "$DATA" ]]; then
  while IFS= read -r -d '' key; do
    validator=$(basename "$(dirname "$(dirname "$(dirname "$(dirname "$key")")")")")
    install -D -m 600 "$key" "$stage/network-keys/$validator-secret_ed25519"
  done < <(find "$DATA" -path '*/chains/*/network/secret_ed25519' -type f -print0)
fi
if [[ -f "$HOME/.pm2/dump.pm2" ]]; then
  cp -a "$HOME/.pm2/dump.pm2" "$stage/pm2-dump.pm2"
fi
chmod -R go-rwx "$stage"
tar -C "$stage" -czf "$plaintext" .
chmod 600 "$plaintext"
tar -tzf "$plaintext" >/dev/null
GNUPGHOME="$GPG_HOME" gpg --batch --yes --trust-model always --recipient "$RECIPIENT" --encrypt --output "$archive" "$plaintext"
chmod 600 "$archive"
packets=$(gpg --list-packets "$archive" 2>&1)
grep -q ':pubkey enc packet:' <<< "$packets"
grep -Eq ':(aead encrypted packet|encrypted data packet):' <<< "$packets"
shred -u "$plaintext" 2>/dev/null || rm -f "$plaintext"
sha256sum "$archive" > "$archive.sha256"
chmod 600 "$archive.sha256"

archives=()
while IFS= read -r archive_path; do
  archives+=("$archive_path")
done < <(find "$BACKUP_ROOT" -maxdepth 1 -name 'mainnet-*.tar.gz.gpg' -type f | sort -r)
for ((index = KEEP; index < ${#archives[@]}; index++)); do
  rm -f "${archives[$index]}" "${archives[$index]}.sha256"
done
printf 'Main Net backup created: %s\n' "$archive"
