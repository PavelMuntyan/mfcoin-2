#!/usr/bin/env bash
set -euo pipefail
umask 077

INDEX=${MFC_MAINNET_VALIDATOR_INDEX:?Set MFC_MAINNET_VALIDATOR_INDEX to 1, 2, 3 or 4}
[[ "$INDEX" =~ ^[1-4]$ ]] || { echo "Only one of validators 1, 2, 3 and 4 can be migrated at a time" >&2; exit 1; }
((EUID == 0)) || [[ "${MFC_SYSTEMD_ALLOW_NON_ROOT:-0}" == "1" ]] || { echo "Root is required for the PM2 to systemd migration" >&2; exit 1; }
for command in pm2 node systemctl systemd-analyze curl; do
  command -v "$command" >/dev/null || { echo "Required command is missing: $command" >&2; exit 1; }
done

NAME="mfc-mainnet-validator-$INDEX"
SERVICE="$NAME.service"
UNIT_DIR=${MFC_SYSTEMD_UNIT_DIR:-/etc/systemd/system}
UNIT="$UNIT_DIR/$SERVICE"
ENV_DIR=${MFC_SYSTEMD_ENV_DIR:-/etc/mfcoin-mainnet}
ENV_FILE="$ENV_DIR/$NAME.env"
DATA_ROOT=${MFC_MAINNET_DATA_ROOT:-/var/lib/mfcoin-mainnet}
DATA=${MFC_MAINNET_VALIDATOR_DATA:-$DATA_ROOT/validator-$INDEX}
LOG_DIR=${MFC_MAINNET_LOG_DIR:-/var/log/mfcoin-mainnet}

rollback() {
  systemctl stop "$SERVICE" 2>/dev/null || true
  pm2 start "$NAME" || true
  pm2 save || true
}
trap rollback ERR

id -u mfcoin >/dev/null 2>&1 || useradd --system --home /var/lib/mfcoin-mainnet --shell /usr/sbin/nologin mfcoin
install -d -m 700 "$ENV_DIR"
install -d -m 755 "$UNIT_DIR"
node - "$NAME" "$ENV_FILE" <<'NODE'
const fs = require('fs');
const { execFileSync } = require('child_process');
const [name, output] = process.argv.slice(2);
const apps = JSON.parse(execFileSync('pm2', ['jlist'], { encoding: 'utf8' }));
const app = apps.find(item => item.name === name);
if (!app) throw new Error(`PM2 process not found: ${name}`);
const args = Array.isArray(app.pm2_env.args) ? app.pm2_env.args : String(app.pm2_env.args || '').split(' ');
if (!args.length || args.some(value => /[\r\n]/.test(value))) throw new Error('Unsafe PM2 arguments');
const rpcIndex = args.indexOf('--rpc-port');
if (rpcIndex < 0 || !/^\d+$/.test(args[rpcIndex + 1])) throw new Error('Validator RPC port is missing');
const baseIndex = args.indexOf('--base-path');
if (baseIndex >= 0 && !args[baseIndex + 1]?.startsWith('/')) throw new Error('Validator base path must be absolute');
const quote = value => `'${value.replaceAll("'", "'\\''")}'`;
fs.writeFileSync(output, `MFC_NODE=${quote('/opt/mfcoin-mainnet/target/release/solochain-template-node')}\nMFC_ARGS=${quote(args.join(' '))}\nRPC_PORT=${quote(args[rpcIndex + 1])}\nDATA_PATH=${baseIndex >= 0 ? quote(args[baseIndex + 1]) : "''"}\n`, { mode: 0o600 });
NODE
. "$ENV_FILE"
[[ "$MFC_NODE" == "/opt/mfcoin-mainnet/target/release/solochain-template-node" ]]
((RPC_PORT == 9979 + INDEX))
if [[ -z "${MFC_MAINNET_VALIDATOR_DATA:-}" && -n "$DATA_PATH" ]]; then DATA="$DATA_PATH"; fi
case "$DATA" in "$DATA_ROOT"/*) ;; *) echo "Validator data is outside $DATA_ROOT: $DATA" >&2; exit 1 ;; esac

cat > "$UNIT" <<EOF
[Unit]
Description=MFCoin Main Net validator $INDEX
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=mfcoin
Group=mfcoin
WorkingDirectory=/opt/mfcoin-mainnet
Environment=MFCOIN_GRANDPA_JUSTIFICATION_PERIOD=1
Environment=MFCOIN_POW_LEGACY_UNTIL=4294967295
EnvironmentFile=$ENV_FILE
ExecStart=/bin/sh -c 'exec "\$MFC_NODE" \$MFC_ARGS'
Restart=always
RestartSec=5
TimeoutStopSec=30
KillSignal=SIGINT
UMask=0077
LimitNOFILE=65536
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=strict
ProtectHome=yes
ProtectKernelModules=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
RestrictNamespaces=yes
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
ReadWritePaths=$DATA_ROOT $DATA $LOG_DIR

[Install]
WantedBy=multi-user.target
EOF
chmod 644 "$UNIT"
systemd-analyze verify "$UNIT"
pm2 stop "$NAME"
install -d -m 750 "$DATA_ROOT" "$LOG_DIR"
chown root:mfcoin "$DATA_ROOT" "$LOG_DIR"
chmod 750 "$DATA_ROOT" "$LOG_DIR"
chown -R mfcoin:mfcoin "$DATA"
for log in "$LOG_DIR/$NAME-out.log" "$LOG_DIR/$NAME-error.log"; do
  if [[ -f "$log" ]]; then
    chown mfcoin:mfcoin "$log"
  fi
done

systemctl daemon-reload
systemctl enable --now "$SERVICE"
AUTHORITY=$(curl -fsS --max-time 3 -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"grandpa_authorities","params":[]}' "http://127.0.0.1:$RPC_PORT" | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{const value=JSON.parse(input);const authority=value.result?.[Number(process.argv[1])-1]?.[0];if(!authority)process.exit(1);process.stdout.write(authority.replace(/^0x/,""))})' "$INDEX")
[[ -f "$DATA/chains/mfcoin2-mainnet-mfc20/keystore/6772616e$AUTHORITY" ]]
for attempt in $(seq 1 40); do
  if [[ "$(systemctl is-active "$SERVICE" || true)" == "active" ]] && curl -fsS --max-time 3 -H 'content-type: application/json' --data '{"jsonrpc":"2.0","id":1,"method":"system_health","params":[]}' "http://127.0.0.1:$RPC_PORT" | node -e 'let input="";process.stdin.on("data",chunk=>input+=chunk).on("end",()=>{const value=JSON.parse(input);if(value.result&&value.result.peers>=1)process.exit(0);process.exit(1)})'; then
    pm2 save
    systemctl status "$SERVICE" --no-pager
    trap - ERR
    exit 0
  fi
  sleep 2
done
echo "Validator $INDEX failed its systemd health check; restoring PM2" >&2
rollback
trap - ERR
exit 1
