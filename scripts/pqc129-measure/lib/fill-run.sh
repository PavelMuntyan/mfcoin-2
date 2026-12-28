# shellcheck shell=bash disable=SC2015,SC2153
# Block fill, sourced by 20-fill-remarks.sh and 30-fill-transfers.sh with KIND and LIMIT set.
#   natural  the unmodified node builds blocks: how many hybrid transactions fit into its 0.9 s on this machine
#   full     the same runtime in a node that may build for 4.5 s ("producer"): blocks filled up to the weight limit
#   replay   the unmodified node executes those full blocks again on one core (`benchmark block`): time against weight
# shellcheck source=lib/common.sh
source "$HERE/lib/common.sh"
SECTION=fill-${KIND}s # after common.sh, which clears it
WANT=3
parse_args "$@"
check_binary node "$NODE" "$NODE_SHA"
check_binary producer "$PRODUCER" "$PRODUCER_SHA"
check_binary signer "$SIGNER" "$SIGNER_SHA"
[[ $CODE_HASH =~ ^0x[0-9a-f]{64}$ ]] || die "--code-hash must be the Blake2-256 of the candidate runtime"
[[ -d $HERE/node_modules/@polkadot/api ]] || die "node_modules is missing next to the scripts (it comes with the CI bundle)"
enter_scope
check_commit node "$NODE"
check_commit producer "$PRODUCER"
start_section
{ echo "node_sha256=$NODE_SHA"; echo "producer_sha256=$PRODUCER_SHA"; echo "signer_sha256=$SIGNER_SHA"
  echo "code_hash=$CODE_HASH"; echo "kind=$KIND"; echo "model_limit=$LIMIT"; } >> "$OUT/$SECTION/meta.txt"

port_free() { [[ -z $(ss -Hltn "sport = :$1") ]]; }

# phase MODE BINARY
phase() {
  local mode=$1 bin=$2 dir="$OUT/$SECTION" node_pid ready=0
  port_free "$RPC_PORT" && port_free "$P2P_PORT" || die "port $RPC_PORT or $P2P_PORT is in use"
  measured "$NODE_CPUS" "$bin" --dev --base-path "$WORK/$mode" --state-pruning archive --blocks-pruning archive \
    --rpc-port "$RPC_PORT" --port "$P2P_PORT" --listen-addr "/ip4/127.0.0.1/tcp/$P2P_PORT" --in-peers 0 --out-peers 0 \
    --no-mdns --no-prometheus --no-telemetry --pool-limit 40000 --pool-kbytes 204800 --wasm-execution compiled \
    > "$dir/node-$mode.log" 2>&1 9>&- &
  node_pid=$!
  CHILD=$node_pid
  for _ in $(seq 1 120); do
    check_guard
    kill -0 "$node_pid" 2>/dev/null || die "the dev node ended, see node-$mode.log"
    curl -sf -m 3 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"system_health","params":[]}' \
      "http://127.0.0.1:$RPC_PORT" >/dev/null && { ready=1; break; }
    sleep 1
  done
  ((ready)) || die "the dev node did not answer in 120 s, see node-$mode.log"
  # The node stays CHILD, so the guard and the cleanup reach it; the client ends by itself when the node is gone.
  local client code=0 begin=$SECONDS
  nice -n 19 node "$HERE/lib/fill.mjs" "$KIND" "$mode" "ws://127.0.0.1:$RPC_PORT" "$SIGNER" "$CODE_HASH" "$LIMIT" "$WANT" \
    "$dir/node-$mode.log" "$dir/fill-$mode.json" > "$dir/fill-$mode.txt" 2>&1 9>&- &
  client=$!
  while kill -0 "$client" 2>/dev/null; do
    if [[ -e $STOP ]] || ! kill -0 "$node_pid" 2>/dev/null || ((SECONDS - begin > 1800)); then
      kill "$client" 2>/dev/null || true
      check_guard
      die "$mode: the dev node ended or the 1800 s limit was reached"
    fi
    sleep 2
  done
  wait "$client" || code=$?
  stop_child
  ((code == 0)) || die "$mode: the client failed ($code), see fill-$mode.txt"
  log "$mode: $(tail -n 1 "$dir/fill-$mode.txt")"
}

phase natural "$NODE"
phase full "$PRODUCER"
read -r FROM TO < <(node -e 'const b=JSON.parse(require("fs").readFileSync(process.argv[1])).blocks.filter(b=>b.full).map(b=>b.number);console.log(Math.min(...b),Math.max(...b))' "$OUT/$SECTION/fill-full.json")
[[ $FROM =~ ^[0-9]+$ && $TO =~ ^[0-9]+$ ]] || die "no full block to replay"
for i in $(seq 1 "$RUNS"); do
  t=$SECONDS
  echo "run_${i}_started=$(date -u +%Y-%m-%dT%H:%M:%SZ) load $(cut -d' ' -f1-3 /proc/loadavg)" >> "$OUT/$SECTION/meta.txt"
  guarded 1800 "$OUT/$SECTION/replay-$i.txt" measured "$CPU" "$NODE" benchmark block --dev --base-path "$WORK/full" \
    --state-pruning archive --blocks-pruning archive --wasm-execution compiled --from "$FROM" --to "$TO" --repeat 20 \
    || die "replay $i failed, see $OUT/$SECTION/replay-$i.txt"
  echo "run_${i}_seconds=$((SECONDS - t))" >> "$OUT/$SECTION/meta.txt"
  log "replay $i of $RUNS done in $((SECONDS - t)) s"
done
echo "complete=1" >> "$OUT/$SECTION/meta.txt"
log "FILL_MEASURED $OUT/$SECTION"
