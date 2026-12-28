#!/usr/bin/env bash
# Self-test without any node: syntax, refusals, and the collector on SYNTHETIC data. Measures nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
T=$(mktemp -d); trap 'rm -rf -- "$T"' EXIT
fails=0
expect() { if [[ $2 == "$3" ]]; then echo "ok   $1"; else echo "FAIL $1: got '$2', want '$3'"; fails=1; fi; }
for f in ./*.sh lib/*.sh selftest/*.sh; do bash -n "$f"; done; echo "ok   bash -n"
for f in ./*.mjs lib/*.mjs selftest/*.mjs; do node --check "$f"; done; echo "ok   node --check"

# Refusals. No binary is ever started: the first check that fails ends the script.
printf '#!/bin/sh\ntouch "%s/STARTED"\n' "$T" > "$T/bin"; chmod +x "$T/bin"
sum=$( (sha256sum "$T/bin" 2>/dev/null || shasum -a 256 "$T/bin") | cut -d' ' -f1)
zero=$(printf '0%.0s' $(seq 64))
refuse() { local name=$1 text=$2 msg code=0; shift 2; msg=$("$@" 2>&1) || code=$?; expect "$name: exit code" "$code" 2; expect "$name: reason" "$([[ $msg == *"$text"* ]] && echo yes || echo "$msg")" yes; }
for s in 10-weights.sh 20-fill-remarks.sh 30-fill-transfers.sh; do
  refuse "$s without the confirmation" "nothing was started" "./$s" --out "$T/o"
done
refuse "wrong hash" "expected $zero" ./10-weights.sh --yes-measure-on-reference-machine --out "$T/o" --bench "$T/bin" --bench-sha256 "$zero"
refuse "no hash" "both required" ./10-weights.sh --yes-measure-on-reference-machine --out "$T/o" --bench "$T/bin"
refuse "relative --out" "absolute" ./10-weights.sh --yes-measure-on-reference-machine --out o --bench "$T/bin" --bench-sha256 "$sum"
refuse "unknown option" "unknown option" ./10-weights.sh --yes --out "$T/o"
expect "no binary was started" "$([[ -e $T/STARTED ]] && echo started || echo no)" no

# Collector.
collect() { node selftest/synthetic.mjs "$1" "$T/$1" && { node 90-collect.mjs "$T/$1" --label 'SYNTHETIC DATA: made up for the self-test, not a measurement' > "$T/$1.txt" 2>&1 && echo 0 || echo $?; }; }
verdict() { node -p 'JSON.parse(require("fs").readFileSync(process.argv[1])).verdict' "$T/$1/results.json"; }
while read -r name code want; do
  expect "collector $name: exit code" "$(collect "$name")" "$code"
  expect "collector $name: verdict" "$(verdict "$name")" "$want"
done <<'L'
good 0 PASS
low-weight 1 FAIL
low-storage 1 FAIL
over-weight-block 1 FAIL
missing-row 2 INCOMPLETE
missing-run 2 INCOMPLETE
interrupted 2 INCOMPLETE
no-transfers 2 INCOMPLETE
wrong-count 2 INCOMPLETE
not-finalized 2 INCOMPLETE
smoke 2 NOT THE REFERENCE MACHINE
L
if [[ ${1:-} == --write-sample ]]; then cp "$T/good/results.md" selftest/SAMPLE-SYNTHETIC-pass.md; cp "$T/low-weight/results.md" selftest/SAMPLE-SYNTHETIC-fail.md; cp "$T/good/results.json" selftest/SAMPLE-SYNTHETIC-pass.json; fi
((fails == 0)) && echo SELFTEST_OK || { echo SELFTEST_FAILED; exit 1; }
