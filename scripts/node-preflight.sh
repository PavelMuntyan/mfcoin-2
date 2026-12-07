#!/usr/bin/env bash
# Refuse to run a node build that does not match the release manifest.
#
# File checks (safe as systemd ExecStartPre, the node is not started yet):
#   node-preflight.sh --manifest releases/mainnet.json --binary PATH --chain-spec PATH [--check-env]
# Running-node checks (genesis and checkpoint hashes over local RPC):
#   node-preflight.sh --manifest releases/mainnet.json --rpc http://127.0.0.1:9944
# Exit code 0 means every requested check passed; anything else means do not start.
set -euo pipefail

MANIFEST="" BINARY="" SPEC="" RPC="" CHECK_ENV=0
while (($#)); do
  case "$1" in
    --manifest) MANIFEST=${2:?}; shift 2 ;;
    --binary) BINARY=${2:?}; shift 2 ;;
    --chain-spec) SPEC=${2:?}; shift 2 ;;
    --rpc) RPC=${2:?}; shift 2 ;;
    --check-env) CHECK_ENV=1; shift ;;
    *) echo "PREFLIGHT FAIL: unknown argument $1" >&2; exit 2 ;;
  esac
done

fail() { echo "PREFLIGHT FAIL: $*" >&2; exit 1; }
[[ -f "$MANIFEST" ]] || fail "manifest not found: $MANIFEST"
[[ -n "$BINARY$SPEC$RPC" ]] || fail "nothing to check; pass --binary/--chain-spec or --rpc"
command -v python3 >/dev/null || fail "python3 is required"

field() {
  python3 -c 'import json,sys
value=json.load(open(sys.argv[1]))
for key in sys.argv[2].split("."):
    value=value[int(key)] if isinstance(value,list) else value[key]
print(value if not isinstance(value,(dict,list)) else json.dumps(value))' "$MANIFEST" "$1"
}

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

RELEASE=$(field release)

if [[ -n "$BINARY" ]]; then
  [[ -f "$BINARY" ]] || fail "binary not found: $BINARY"
  actual=$(sha256 "$BINARY")
  rejected=$(python3 -c 'import json,sys;print(" ".join(item["sha256"] for item in json.load(open(sys.argv[1])).get("rejectedBinaries",[])))' "$MANIFEST")
  for bad in $rejected; do [[ "$actual" != "$bad" ]] || fail "binary $BINARY is a rejected build ($actual)"; done
  [[ "$actual" == "$(field binary.sha256)" ]] || fail "binary $BINARY sha256 $actual does not match release $RELEASE"
  echo "binary ok $actual"
fi

if [[ -n "$SPEC" ]]; then
  [[ -f "$SPEC" ]] || fail "chain spec not found: $SPEC"
  actual=$(sha256 "$SPEC")
  if [[ "$actual" == "$(field chainSpec.sha256)" ]]; then
    echo "chain spec ok $actual"
  else
    # Another copy of the spec (for example with different bootNodes) is accepted only when
    # every consensus field is identical.
    consensus=$(python3 -c 'import json,hashlib,sys
manifest=json.load(open(sys.argv[1]))["chainSpec"]
spec=json.load(open(sys.argv[2]))
fields={key: spec.get(key) for key in manifest["consensusFields"]}
print(hashlib.sha256(json.dumps(fields,sort_keys=True,separators=(",",":")).encode()).hexdigest())' "$MANIFEST" "$SPEC") || fail "chain spec $SPEC is not valid JSON"
    [[ "$consensus" == "$(field chainSpec.consensusSha256)" ]] || fail "chain spec $SPEC consensus fields $consensus do not match release $RELEASE (file sha256 $actual)"
    echo "chain spec ok by consensus fields $consensus (file sha256 $actual differs in bootNodes, telemetry or names)"
  fi
fi

if ((CHECK_ENV)); then
  while IFS='=' read -r name expected; do
    [[ -n "$name" ]] || continue
    [[ "${!name-}" == "$expected" ]] || fail "environment $name='${!name-}' must be '$expected'"
    echo "env ok $name=$expected"
  done < <(python3 -c 'import json,sys
for key,value in json.load(open(sys.argv[1])).get("environment",{}).items(): print(f"{key}={value}")' "$MANIFEST")
fi

if [[ -n "$RPC" ]]; then
  command -v curl >/dev/null || fail "curl is required for --rpc"
  rpc() {
    curl -fsS --max-time 5 -H 'content-type: application/json' \
      --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" "$RPC" |
      python3 -c 'import json,sys;r=json.load(sys.stdin).get("result");print("" if r is None else (r if isinstance(r,str) else json.dumps(r)))'
  }
  genesis=$(rpc chain_getBlockHash '[0]') || fail "RPC $RPC is not answering"
  [[ "$genesis" == "$(field network.genesisHash)" ]] || fail "genesis $genesis does not match release $RELEASE"
  echo "genesis ok $genesis"
  spec=$(rpc state_getRuntimeVersion '[]' | python3 -c 'import json,sys;print(json.load(sys.stdin)["specVersion"])')
  [[ "$spec" == "$(field runtime.specVersion)" ]] || fail "runtime specVersion $spec does not match release $RELEASE"
  echo "runtime ok specVersion $spec"
  best=$(rpc chain_getHeader '[]' | python3 -c 'import json,sys;print(int(json.load(sys.stdin)["number"],16))')
  count=$(python3 -c 'import json,sys;print(len(json.load(open(sys.argv[1])).get("checkpoints",[])))' "$MANIFEST")
  for ((i = 0; i < count; i++)); do
    number=$(field "checkpoints.$i.number"); expected=$(field "checkpoints.$i.hash")
    if ((best < number)); then echo "checkpoint #$number skipped (node at #$best)"; continue; fi
    hash=$(rpc chain_getBlockHash "[$number]")
    [[ "$hash" == "$expected" ]] || fail "checkpoint #$number is $hash, release $RELEASE expects $expected"
    echo "checkpoint ok #$number"
  done
fi

echo "PREFLIGHT OK release $RELEASE"
