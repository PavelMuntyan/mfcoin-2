#!/usr/bin/env bash
# Tests the stop logic of lib/common.sh with a harmless `sleep` instead of a node: a STOP file ends our own process and
# removes our own directory, and leaves a foreign process and a foreign directory alone.
set -euo pipefail
cd "$(dirname "$0")/.."
T=$(mktemp -d)
sleep 300 & FOREIGN=$!
trap 'kill "$FOREIGN" 2>/dev/null || true; rm -rf -- "$T"' EXIT
mkdir -p "$T/stubs" "$T/out/test" "$T/out/test/other.dir"
# taskset and ionice exist only on Linux: stand-ins that just run the command.
printf '#!/bin/sh\nshift 2\nexec "$@"\n' > "$T/stubs/taskset"
printf '#!/bin/sh\nshift 1\nexec "$@"\n' > "$T/stubs/ionice"
chmod +x "$T"/stubs/*
cat > "$T/case.sh" <<'C'
#!/usr/bin/env bash
HERE=$1
source "$HERE/lib/common.sh"
OUT=$2 SECTION=test
WORK=$(mktemp -d "$OUT/$SECTION/mfc-pqc129-work.XXXXXXXXXX"); echo "$$" > "$WORK/.created-by"
[[ $3 != foreign ]] || echo 1 > "$WORK/.created-by"
STOP=$OUT/$SECTION/STOP
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
case $3 in
  stop) (sleep 3; echo test > "$STOP") & guarded 60 "$OUT/log" measured 0 sleep 7171 ;;
  limit) guarded 2 "$OUT/log" measured 0 sleep 7171 ;;
  code) guarded 60 "$OUT/log" measured 0 false || die "code $?" ;;
  term) (sleep 3; kill -TERM $$) & guarded 60 "$OUT/log" measured 0 sleep 7171 ;;
  good | foreign) guarded 60 "$OUT/log" measured 0 true ;;
esac
C
export PATH="$T/stubs:$PATH"
fails=0
for c in stop:2 limit:2 code:2 term:130 good:0 foreign:0; do
  name=${c%:*}; want=${c#*:}; code=0
  rm -rf "$T/out/test/STOP"
  bash "$T/case.sh" "$PWD" "$T/out" "$name" > "$T/msg" 2>&1 || code=$?
  left=$(find "$T/out/test" -name 'mfc-pqc129-work.*' | wc -l | tr -d ' ')
  wantleft=0; [[ $name != foreign ]] || wantleft=1
  alive=$(ps -axo command | grep -c '^sleep 7171' || true)
  if [[ $code == "$want" && $left == "$wantleft" && $alive == 0 ]] && kill -0 "$FOREIGN" && [[ -d $T/out/test/other.dir ]]; then echo "ok   $name (exit $code)"
  else echo "FAIL $name: exit $code (want $want), work directories $left (want $wantleft), own processes left $alive: $(cat "$T/msg")"; fails=1; fi
  rm -rf "$T"/out/test/mfc-pqc129-work.*
done
((fails == 0)) && echo GUARD_OK || { echo GUARD_FAILED; exit 1; }
