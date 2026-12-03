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

[[ "$NAME" =~ ^mfc-mainnet-[a-z0-9-]+$ ]] || { echo "Unsafe node name" >&2; exit 1; }
[[ "$RPC_PORT" =~ ^[0-9]+$ ]] || { echo "Invalid RPC port" >&2; exit 1; }
[[ "$EXPECTED_SHA" =~ ^[0-9a-f]{64}$ ]] || { echo "Invalid binary SHA-256" >&2; exit 1; }
[[ "$MANAGER" == systemd || "$MANAGER" == pm2 ]] || { echo "Use systemd or pm2" >&2; exit 1; }
((EUID == 0)) || [[ "${MFC_NODE_UPGRADE_ALLOW_NON_ROOT:-0}" == "1" ]] || { echo "Root is required" >&2; exit 1; }
for command in curl node sha256sum; do command -v "$command" >/dev/null || { echo "Missing command: $command" >&2; exit 1; }; done
[[ -f "$NEW_BINARY" && -x "$TARGET" ]] || { echo "New or current binary is missing" >&2; exit 1; }
[[ "$(sha256sum "$NEW_BINARY" | awk '{print $1}')" == "$EXPECTED_SHA" ]] || { echo "Binary hash mismatch" >&2; exit 1; }

start_node() {
  if [[ "$MANAGER" == systemd ]]; then systemctl start "$NAME"; else pm2 restart "$NAME"; fi
}
stop_node() {
  if [[ "$MANAGER" == systemd ]]; then systemctl stop "$NAME"; else pm2 stop "$NAME"; fi
}
rollback() {
  if [[ -f "$BACKUP" ]]; then
    cp -p "$BACKUP" "$TARGET" || true
    start_node || true
  fi
}
trap rollback ERR

if [[ ! -f "$BACKUP" ]]; then cp -p "$TARGET" "$BACKUP"; fi
stop_node
install -m 755 "$NEW_BINARY" "$TARGET.next-$NAME"
mv -f "$TARGET.next-$NAME" "$TARGET"
start_node

for attempt in $(seq 1 45); do
  if curl -fsS --max-time 3 -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"system_health","params":[]}' "http://127.0.0.1:$RPC_PORT" 2>/dev/null | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{try{const value=JSON.parse(input);process.exit(value.result&&value.result.peers>=1?0:1)}catch{process.exit(1)}})'; then
    trap - ERR
    echo "Node upgraded and healthy: $NAME"
    exit 0
  fi
  sleep 2
done
echo "Node health check failed; restoring the previous binary: $NAME" >&2
rollback
trap - ERR
exit 1
