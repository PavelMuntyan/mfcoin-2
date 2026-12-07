#!/usr/bin/env bash
# Self-test for node-preflight.sh: a matching build passes, every mismatch is refused.
set -euo pipefail
cd "$(dirname "$0")/.."
WORK=$(mktemp -d); trap 'rm -rf "$WORK"' EXIT
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

printf 'node binary' > "$WORK/node"; printf '{"id":"spec"}' > "$WORK/spec.json"
printf 'void build' > "$WORK/void"; printf 'other' > "$WORK/other"
python3 - "$WORK" "$(sha "$WORK/node")" "$(sha "$WORK/spec.json")" "$(sha "$WORK/void")" <<'PY'
import json, sys
work, binary, spec, void = sys.argv[1:]
manifest = json.load(open('releases/mainnet.json'))
manifest['binary']['sha256'] = binary
manifest['chainSpec']['sha256'] = spec
manifest['rejectedBinaries'] = [{'sha256': void, 'reason': 'test'}]
json.dump(manifest, open(f'{work}/manifest.json', 'w'))
PY

run() { bash scripts/node-preflight.sh --manifest "$WORK/manifest.json" "$@" >/dev/null 2>&1; }
pass() { run "$@" || { echo "expected pass: $*" >&2; exit 1; }; }
refuse() { if run "$@"; then echo "expected refusal: $*" >&2; exit 1; fi; }

pass --binary "$WORK/node" --chain-spec "$WORK/spec.json"
refuse --binary "$WORK/other" --chain-spec "$WORK/spec.json"
refuse --binary "$WORK/void" --chain-spec "$WORK/spec.json"
refuse --binary "$WORK/node" --chain-spec "$WORK/other"
refuse --binary "$WORK/missing" --chain-spec "$WORK/spec.json"
refuse
MFCOIN_GRANDPA_JUSTIFICATION_PERIOD=1 pass --binary "$WORK/node" --check-env
MFCOIN_GRANDPA_JUSTIFICATION_PERIOD=512 refuse --binary "$WORK/node" --check-env
env -u MFCOIN_GRANDPA_JUSTIFICATION_PERIOD bash scripts/node-preflight.sh --manifest "$WORK/manifest.json" --binary "$WORK/node" --check-env >/dev/null 2>&1 && { echo "expected refusal without env" >&2; exit 1; }
echo "node-preflight self-test ok"
