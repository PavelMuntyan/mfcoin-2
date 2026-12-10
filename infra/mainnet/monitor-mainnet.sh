#!/usr/bin/env bash
set -euo pipefail

PORTS=${MFC_MAINNET_MONITOR_PORTS:-9980 9981 9984}
STATUS=${MFC_MAINNET_MONITOR_STATUS:-/var/lib/mfcoin-monitor/monitor-status.json}
STATE=${MFC_MAINNET_MONITOR_STATE:-/var/lib/mfcoin-monitor/monitor-last-finalized}
REWARD_STATE=${MFC_MAINNET_REWARD_STATE:-/var/lib/mfcoin-monitor/monitor-rewards.json}
REWARD_PORT=${MFC_MAINNET_REWARD_PORT:-9984}
MIN_PEERS=${MFC_MAINNET_MIN_PEERS:-1}
VALIDATOR_STALL_SECONDS=${MFC_MAINNET_VALIDATOR_STALL_SECONDS:-3600}
TREASURY_STALL_SECONDS=${MFC_MAINNET_TREASURY_STALL_SECONDS:-900}
# State lives outside the node data directory: install -d -m 700 on /var/lib/mfcoin-mainnet
# once removed the mfcoin group access a validator needs and stopped it.
install -d -m 700 "$(dirname "$STATUS")" "$(dirname "$STATE")" "$(dirname "$REWARD_STATE")"

# chain_getHeader must receive the finalized hash; without params it returns the best block
# and a GRANDPA stall would look like progress.
rpc() {
  local port=$1 method=$2 params=${3:-[]}
  curl -fsS --max-time 5 -H 'content-type: application/json' \
    --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$method\",\"params\":$params}" \
    "http://127.0.0.1:$port"
}

previous=$(cat "$STATE" 2>/dev/null || echo 0)
maximum=0
results=''
for port in $PORTS; do
  health=$(rpc "$port" system_health)
  peers=$(node -pe 'JSON.parse(require("fs").readFileSync(0, "utf8")).result.peers' <<< "$health")
  syncing=$(node -pe 'JSON.parse(require("fs").readFileSync(0, "utf8")).result.isSyncing' <<< "$health")
  hash=$(rpc "$port" chain_getFinalizedHead | node -pe 'JSON.parse(require("fs").readFileSync(0, "utf8")).result')
  finalized=$(rpc "$port" chain_getHeader "[\"$hash\"]" | node -pe 'parseInt(JSON.parse(require("fs").readFileSync(0, "utf8")).result.number, 16)')
  if ((peers < MIN_PEERS)) || [[ "$syncing" == "true" ]]; then
    echo "Main Net RPC $port is unhealthy: peers=$peers syncing=$syncing" >&2
    exit 1
  fi
  if ((finalized > maximum)); then maximum=$finalized; fi
  results="$results{\"port\":$port,\"peers\":$peers,\"finalized\":$finalized},"
done
if ((maximum <= previous)); then
  echo "Main Net finality did not advance: previous=$previous current=$maximum" >&2
  exit 1
fi

rewards=$(rpc "$REWARD_PORT" mfc_rewardTotals '[null]')
validator_paid=$(node -pe 'JSON.parse(require("fs").readFileSync(0, "utf8")).result.validatorPaid' <<< "$rewards")
treasury_paid=$(node -pe 'JSON.parse(require("fs").readFileSync(0, "utf8")).result.treasuryPaid' <<< "$rewards")
now=$(date +%s)
read -r previous_validator_time previous_treasury_time previous_validator_paid previous_treasury_paid <<< "$(node -e 'const fs=require("fs");const file=process.argv[1];if(!fs.existsSync(file)){console.log("0 0 0 0");process.exit(0)}const value=JSON.parse(fs.readFileSync(file,"utf8"));console.log(value.validatorTime,value.treasuryTime,value.validatorPaid,value.treasuryPaid)' "$REWARD_STATE")"
node -e 'if(BigInt(process.argv[1])<BigInt(process.argv[2]))process.exit(1)' "$validator_paid" "$previous_validator_paid" || { echo "validatorPaid decreased: previous=$previous_validator_paid current=$validator_paid" >&2; exit 1; }
node -e 'if(BigInt(process.argv[1])<BigInt(process.argv[2]))process.exit(1)' "$treasury_paid" "$previous_treasury_paid" || { echo "treasuryPaid decreased: previous=$previous_treasury_paid current=$treasury_paid" >&2; exit 1; }
validator_time=$previous_validator_time
treasury_time=$previous_treasury_time
if ((validator_paid > previous_validator_paid)); then validator_time=$now; fi
if ((treasury_paid > previous_treasury_paid)); then treasury_time=$now; fi
validator_stall=$((now - validator_time))
treasury_stall=$((now - treasury_time))
if ((validator_stall > VALIDATOR_STALL_SECONDS)); then
  echo "validatorPaid did not increase for $validator_stall seconds" >&2
  exit 1
fi
if ((treasury_stall > TREASURY_STALL_SECONDS)); then
  echo "treasuryPaid did not increase for $treasury_stall seconds" >&2
  exit 1
fi

printf '%s\n' "$maximum" > "$STATE"
chmod 600 "$STATE"
printf '{"validatorTime":%s,"treasuryTime":%s,"validatorPaid":"%s","treasuryPaid":"%s"}\n' "$validator_time" "$treasury_time" "$validator_paid" "$treasury_paid" > "$REWARD_STATE.tmp"
chmod 600 "$REWARD_STATE.tmp"
mv "$REWARD_STATE.tmp" "$REWARD_STATE"
printf '{"checkedAt":"%s","endpoints":[%s],"rewards":{"validatorPaid":"%s","treasuryPaid":"%s","validatorStallSeconds":%s,"treasuryStallSeconds":%s}}\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "${results%,}" "$validator_paid" "$treasury_paid" "$validator_stall" "$treasury_stall" > "$STATUS.tmp"
chmod 600 "$STATUS.tmp"
mv "$STATUS.tmp" "$STATUS"
cat "$STATUS"
