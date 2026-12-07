#!/usr/bin/env bash
set -euo pipefail
umask 077

NAME=${MFC_MAINNET_NODE_NAME:?Set MFC_MAINNET_NODE_NAME}
NEW_BINARY=${MFC_MAINNET_NEW_BINARY:?Set MFC_MAINNET_NEW_BINARY}
EXPECTED_SHA=${MFC_MAINNET_EXPECTED_SHA256:?Set MFC_MAINNET_EXPECTED_SHA256}
RPC_PORT=${MFC_MAINNET_RPC_PORT:?Set MFC_MAINNET_RPC_PORT}
MANAGER=${MFC_MAINNET_NODE_MANAGER:-systemd}
TARGET=${MFC_MAINNET_NODE_TARGET:-/opt/mfcoin-mainnet/target/release/solochain-template-node}
BACKUP=${MFC_MAINNET_ROLLBACK_BINARY:-$TARGET.rollback}

# Main Net (mfc-mainnet-*) and Testnet (mfc115-*, mfc116-*) process names; Testnet rehearses every upgrade first.
[[ "$NAME" =~ ^mfc(-mainnet|11[0-9])-[a-z0-9-]+$ ]] || { echo "Unsafe node name" >&2; exit 1; }
[[ "$RPC_PORT" =~ ^[0-9]+$ ]] || { echo "Invalid RPC port" >&2; exit 1; }
[[ "$EXPECTED_SHA" =~ ^[0-9a-f]{64}$ ]] || { echo "Invalid binary SHA-256" >&2; exit 1; }
[[ "$MANAGER" == systemd || "$MANAGER" == pm2 ]] || { echo "Use systemd or pm2" >&2; exit 1; }
((EUID == 0)) || [[ "${MFC_NODE_UPGRADE_ALLOW_NON_ROOT:-0}" == "1" ]] || { echo "Root is required" >&2; exit 1; }
for command in curl node sha256sum; do command -v "$command" >/dev/null || { echo "Missing command: $command" >&2; exit 1; }; done
[[ -f "$NEW_BINARY" && -x "$TARGET" ]] || { echo "New or current binary is missing" >&2; exit 1; }
[[ "$(sha256sum "$NEW_BINARY" | awk '{print $1}')" == "$EXPECTED_SHA" ]] || { echo "Binary hash mismatch" >&2; exit 1; }
# With a release manifest, the new binary must be the release binary (scripts/node-preflight.sh).
if [[ -n "${MFC_RELEASE_MANIFEST:-}" ]]; then
  PREFLIGHT=${MFC_NODE_PREFLIGHT:-$(dirname "$0")/../../scripts/node-preflight.sh}
  bash "$PREFLIGHT" --manifest "$MFC_RELEASE_MANIFEST" --binary "$NEW_BINARY" || { echo "New binary is not the release binary" >&2; exit 1; }
fi

MIN_PEERS=${MFC_MAINNET_GUARD_MIN_PEERS:-1}
rpc() {
  curl -fsS --max-time 3 -H 'content-type: application/json' --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[]}" "http://127.0.0.1:$RPC_PORT"
}
rewards() {
  rpc mfc_rewardTotals | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{const value=JSON.parse(input).result;console.log(value.powPaid,value.treasuryPaid,value.validatorPaid)})'
}
healthy() {
  local health peer_id current_pow current_treasury current_validator
  health=$(rpc system_health) || return 1
  peer_id=$(rpc system_localPeerId | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{try{process.stdout.write(JSON.parse(input).result)}catch{process.exit(1)}})') || return 1
  read -r current_pow current_treasury current_validator <<< "$(rewards)" || return 1
  [[ "$peer_id" == "$BEFORE_PEER_ID" ]] || { echo "Peer ID changed: $BEFORE_PEER_ID -> $peer_id" >&2; return 1; }
  BEFORE_PEERS="$BEFORE_PEERS" BEFORE_POW="$BEFORE_POW" BEFORE_TREASURY="$BEFORE_TREASURY" BEFORE_VALIDATOR="$BEFORE_VALIDATOR" MIN_PEERS="$MIN_PEERS" HEALTH="$health" CURRENT_POW="$current_pow" CURRENT_TREASURY="$current_treasury" CURRENT_VALIDATOR="$current_validator" node -e 'const health=JSON.parse(process.env.HEALTH).result;const beforePeers=Number(process.env.BEFORE_PEERS);const peers=health.peers;if(peers<Number(process.env.MIN_PEERS))throw new Error(`Too few peers: ${beforePeers} -> ${peers}`);const drop=beforePeers-peers;if(drop>5&&drop*10>beforePeers)throw new Error(`Peer count dropped sharply: ${beforePeers} -> ${peers}`);for(const key of ["POW","TREASURY","VALIDATOR"]){if(BigInt(process.env[`CURRENT_${key}`])<BigInt(process.env[`BEFORE_${key}`]))throw new Error(`${key} reward counter regressed`)}'
}

BEFORE_PEER_ID=$(rpc system_localPeerId | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{process.stdout.write(JSON.parse(input).result)})')
BEFORE_PEERS=$(rpc system_health | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{console.log(JSON.parse(input).result.peers)})')
read -r BEFORE_POW BEFORE_TREASURY BEFORE_VALIDATOR <<< "$(rewards)"

start_node() {
  if [[ "$MANAGER" == systemd ]]; then systemctl start "$NAME"; else pm2 restart "$NAME" >/dev/null; fi
}
stop_node() {
  if [[ "$MANAGER" == systemd ]]; then systemctl stop "$NAME"; else pm2 stop "$NAME" >/dev/null; fi
}
rollback() {
  if [[ -f "$BACKUP" ]]; then
    cp -p "$BACKUP" "$TARGET.restore-$NAME" && mv -f "$TARGET.restore-$NAME" "$TARGET" || true
    start_node || true
  fi
}
# After a rollback the node must answer again with its own Peer ID; the reward and peer-drop
# guards are not repeated because the node is still reconnecting.
recovered() {
  local peer_id
  for attempt in $(seq 1 45); do
    peer_id=$(rpc system_localPeerId 2>/dev/null | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{try{process.stdout.write(JSON.parse(input).result)}catch{process.exit(1)}})') &&
      [[ "$peer_id" == "$BEFORE_PEER_ID" ]] &&
      [[ "$(sha256sum "$TARGET" | awk '{print $1}')" == "$BEFORE_SHA" ]] && return 0
    sleep 2
  done
  return 1
}
# Always back up the binary that is running now, never an older leftover backup. The rollback
# trap is armed only after the backup is verified, so a failed copy cannot be restored.
BEFORE_SHA=$(sha256sum "$TARGET" | awk '{print $1}')
cp -p "$TARGET" "$BACKUP.tmp-$NAME" && mv -f "$BACKUP.tmp-$NAME" "$BACKUP"
[[ "$(sha256sum "$BACKUP" | awk '{print $1}')" == "$BEFORE_SHA" ]] || { echo "Backup copy is corrupt" >&2; exit 1; }
trap rollback ERR
stop_node
install -m 755 "$NEW_BINARY" "$TARGET.next-$NAME"
mv -f "$TARGET.next-$NAME" "$TARGET"
start_node

for attempt in $(seq 1 45); do
  if last_error=$(healthy 2>&1); then
    trap - ERR
    echo "Node upgraded and healthy: $NAME"
    exit 0
  fi
  sleep 2
done
echo "Node health check failed ($(grep -m1 -o "Error: .*" <<< "$last_error" || echo "${last_error##*$'\n'}")); restoring the previous binary: $NAME" >&2
trap - ERR
rollback
if recovered; then
  echo "ROLLBACK OK: $NAME runs the previous binary $BEFORE_SHA again" >&2
else
  echo "ROLLBACK FAILED: $NAME did not come back on $BEFORE_SHA; intervene manually" >&2
  exit 2
fi
exit 1
