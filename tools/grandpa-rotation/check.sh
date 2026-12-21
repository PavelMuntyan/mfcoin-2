#!/bin/bash
# H-01 / L-05 check on a local copy of the Testnet 2 genesis.
# Genesis GRANDPA set = {Alice}; Grandpa::PendingChange schedules {Bob} at block 5 with delay 5,
# so pallet_grandpa deposits a ScheduledChange digest in block 5. A node that runs the GRANDPA
# block import must switch its voter to set 1 and keep finalizing; node 0.2.0 stays on set 0.
# Usage: check.sh <node binary> <Testnet 2 raw spec> <work dir>
set -euo pipefail
BIN=$1; SPEC=$2; W=$3; rm -rf "$W"; mkdir -p "$W"
here=$(cd "$(dirname "$0")" && pwd)
pub() { "$BIN" key inspect --scheme ed25519 "$1" --output-type json | python3 -I -c 'import json,sys;print(json.load(sys.stdin)["publicKey"])'; }
python3 -I "$here/local_spec.py" "$SPEC" "$W/local.json" "$(pub //Alice)" "$(pub //Bob)"
for s in //Alice //Bob; do "$BIN" key insert --chain "$W/local.json" --base-path "$W/db" --scheme ed25519 --suri "$s" --key-type gran; done
payout=0x$(printf '11%.0s' $(seq 1 32))
"$BIN" --chain "$W/local.json" --base-path "$W/db" --validator --unsafe-force-node-key-generation --pow-mining-threads 2 \
  --pow-payout-account "$payout" --rpc-port 39955 --port 30455 --no-mdns --no-telemetry --no-prometheus --name grot \
  -lgrandpa=debug >"$W/node.log" 2>&1 &
PID=$!; trap 'kill $PID 2>/dev/null || true' EXIT
for i in $(seq 1 240); do
  sleep 5
  if grep -qE "concluded round [0-9]+ in set 1\. .*Finalized in round = Some\((2[0-9]|[3-9][0-9])\)" "$W/node.log"; then
    echo "GRANDPA_ROTATION_OK: voter moved to set 1 and finalized past block 20"; break
  fi
  kill -0 $PID || { tail -30 "$W/node.log"; exit 1; }
done
grep -qE "in set 1\." "$W/node.log" || { echo "voter never left set 0" >&2; grep -o "SetId([0-9]*)" "$W/node.log" | sort | uniq -c; exit 1; }
kill $PID; wait $PID 2>/dev/null || true; trap - EXIT

methods() {
  "$BIN" --chain "$W/local.json" --base-path "$W/db-$1" --pow-mining-threads 0 --pow-payout-account "$payout" \
    --rpc-port 39966 --port 30466 --no-mdns --no-telemetry --no-prometheus --name l05 $2 >"$W/l05-$1.log" 2>&1 &
  local p=$!
  for _ in $(seq 1 30); do sleep 1; curl -fsS -o /dev/null http://127.0.0.1:39966/health 2>/dev/null && break; done
  curl -fsS -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"rpc_methods","params":[]}' http://127.0.0.1:39966 \
    | python3 -I -c 'import json,sys;m=json.load(sys.stdin)["result"]["methods"];print(int("mfc_powWork" in m)+int("mfc_submitPowSeal" in m))'
  kill $p; wait $p 2>/dev/null || true
}
[ "$(methods local "")" = 2 ] || { echo "L-05: localhost node must serve the PoW RPC" >&2; exit 1; }
[ "$(methods ext "--rpc-external --rpc-methods safe")" = 0 ] || { echo "L-05: public RPC must not serve the PoW RPC" >&2; exit 1; }
[ "$(methods flag "--rpc-external --rpc-methods safe --enable-pow-rpc")" = 2 ] || { echo "L-05: --enable-pow-rpc must serve the PoW RPC" >&2; exit 1; }
echo "POW_RPC_GATE_OK"
