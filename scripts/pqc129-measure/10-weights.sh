#!/usr/bin/env bash
# Part 1: the ten weight rows of pallet_pqc_keys. Same mode as the runs of 2026-12-15 that set the weights: 50 steps,
# 20 repeats, compiled Wasm, 4096 heap pages, one core, nice 19, idle I/O class. Runs follow each other, never overlap.
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=lib/common.sh
source "$HERE/lib/common.sh"
SECTION=weights
parse_args "$@"
check_binary bench "$BENCH" "$BENCH_SHA"
enter_scope
check_commit bench "$BENCH"
start_section
echo "bench_sha256=$BENCH_SHA" >> "$OUT/$SECTION/meta.txt"
for i in $(seq 1 "$RUNS"); do
  t=$SECONDS
  echo "run_${i}_started=$(date -u +%Y-%m-%dT%H:%M:%SZ) load $(cut -d' ' -f1-3 /proc/loadavg)" >> "$OUT/$SECTION/meta.txt"
  guarded 900 "$OUT/$SECTION/run-$i.txt" measured "$CPU" "$BENCH" benchmark pallet --chain dev --base-path "$WORK/base-$i" \
    --pallet pallet_pqc_keys --extrinsic '*' --steps 50 --repeat 20 --wasm-execution compiled --heap-pages 4096 \
    || die "run $i failed, see $OUT/$SECTION/run-$i.txt"
  echo "run_${i}_seconds=$((SECONDS - t))" >> "$OUT/$SECTION/meta.txt"
  log "run $i of $RUNS done in $((SECONDS - t)) s"
done
# For comparison only: the native Sr25519 check on the same core.
guarded 300 "$OUT/$SECTION/sr25519.txt" measured "$CPU" "$BENCH" benchmark pallet --chain dev --base-path "$WORK/base-sr" \
  --pallet frame_benchmarking --extrinsic sr25519_verification --steps 2 --repeat 20 --wasm-execution compiled \
  || die "the Sr25519 baseline failed"
echo "complete=1" >> "$OUT/$SECTION/meta.txt"
log "WEIGHTS_MEASURED $OUT/$SECTION"
