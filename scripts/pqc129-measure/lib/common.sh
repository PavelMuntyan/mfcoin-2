# shellcheck shell=bash
# shellcheck disable=SC2034
# Shared part of the measurement scripts for runtime candidate 129 (commit b8988a6). Sourced, never run directly.
# Fail closed: any unknown state ends the script. Only processes started here are ever signalled, by PID.
set -Eeuo pipefail

COMMIT=b8988a62dc3
REFERENCE_CPU='E3-1240 v3'
ME=$(basename "$0")

die() { echo "$ME: REFUSED or STOPPED: $*" >&2; exit 2; }
log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $*"; }
sha256_of() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

CONFIRMED=0 SMOKE=0 BENCH='' BENCH_SHA='' NODE='' NODE_SHA='' PRODUCER='' PRODUCER_SHA='' SIGNER='' SIGNER_SHA=''
CODE_HASH='' OUT='' V1_RPC='' RUNS=5 CPU=7 NODE_CPUS=6,7 HELPER_CPU=5 MAX_LOAD=2 RPC_PORT=39944 P2P_PORT=39333
WORK='' SECTION='' STOP='' CHILD='' WATCHER=''

parse_args() {
  ORIGINAL_ARGS=("$@")
  while (($#)); do
    case "$1" in
      --yes-measure-on-reference-machine) CONFIRMED=1; shift; continue ;;
      --smoke) SMOKE=1; shift; continue ;;
    esac
    (($# >= 2)) || die "option $1 needs a value"
    case "$1" in
      --bench) BENCH=$2 ;;       --bench-sha256) BENCH_SHA=$2 ;;
      --node) NODE=$2 ;;         --node-sha256) NODE_SHA=$2 ;;
      --producer) PRODUCER=$2 ;; --producer-sha256) PRODUCER_SHA=$2 ;;
      --signer) SIGNER=$2 ;;     --signer-sha256) SIGNER_SHA=$2 ;;
      --code-hash) CODE_HASH=$2 ;;
      --out) OUT=$2 ;;           --v1-rpc) V1_RPC=$2 ;;
      --runs) RUNS=$2 ;;         --cpu) CPU=$2 ;;
      --node-cpus) NODE_CPUS=$2 ;; --helper-cpu) HELPER_CPU=$2 ;;
      --max-load) MAX_LOAD=$2 ;; --rpc-port) RPC_PORT=$2 ;; --p2p-port) P2P_PORT=$2 ;;
      *) die "unknown option $1" ;;
    esac
    shift 2
  done
  ((CONFIRMED)) || die "nothing was started. Add --yes-measure-on-reference-machine only after the owner approved the run"
  [[ $RUNS =~ ^[1-9][0-9]?$ ]] || die "--runs must be 1 to 99"
  [[ $CPU =~ ^[0-9]+$ && $HELPER_CPU =~ ^[0-9]+$ && $NODE_CPUS =~ ^[0-9,]+$ ]] || die "bad CPU number"
  [[ $RPC_PORT =~ ^[0-9]+$ && $P2P_PORT =~ ^[0-9]+$ ]] || die "bad port"
  [[ $OUT == /* ]] || die "--out must be an absolute path"
}

# check_binary NAME PATH SHA256: the file must be exactly the one whose hash the operator typed.
check_binary() {
  [[ -n $2 && -n $3 ]] || die "--$1 and --$1-sha256 are both required"
  [[ -f $2 ]] || die "$1: no file $2"
  [[ $3 =~ ^[0-9a-f]{64}$ ]] || die "--$1-sha256 must be 64 lower-case hex digits"
  local got; got=$(sha256_of "$2")
  [[ $got == "$3" ]] || die "$1 has SHA-256 $got, expected $3"
  [[ -x $2 ]] || die "$1 is not executable"
}

# The node prints the commit it was built from.
check_commit() {
  local v; v=$("$2" --version) || die "$1 does not start on this machine"
  [[ $v == *"-$COMMIT"* ]] || die "$1 was built from another commit: $v"
}

# Run the whole script again in its own systemd scope: limits for memory and priority against the live node, and one
# unit name that stops everything started here and nothing else.
enter_scope() {
  [[ -n $SECTION ]] || die "the script set no section name"
  [[ $(uname -s) == Linux ]] || die "Linux x86-64 only"
  [[ $(id -u) == 0 ]] || die "root is needed for systemd-run"
  for t in systemd-run flock ss taskset ionice nice curl node awk; do command -v "$t" >/dev/null || die "missing tool: $t"; done
  [[ $(node -p 'Number(process.versions.node.split(".")[0]) >= 18') == true ]] || die "Node.js 18 or newer is needed"
  if [[ -z ${MFC_MEASURE_UNIT:-} ]]; then
    export MFC_MEASURE_UNIT="mfc-pqc129-$SECTION-$$"
    exec systemd-run --scope --quiet --collect --unit="$MFC_MEASURE_UNIT" \
      -p MemoryMax=3G -p MemorySwapMax=0 -p CPUWeight=1 -p IOWeight=1 "$0" "${ORIGINAL_ARGS[@]}"
  fi
  grep -q "$MFC_MEASURE_UNIT.scope" /proc/self/cgroup || die "not inside the scope $MFC_MEASURE_UNIT"
}

cleanup() {
  local code=$?
  trap - EXIT
  stop_child
  if [[ -n $WATCHER ]] && kill -0 "$WATCHER" 2>/dev/null; then kill "$WATCHER" 2>/dev/null || true; fi
  # Only the directory this process created, recognised by its own marker.
  if [[ -n $WORK && $WORK == */mfc-pqc129-work.?????????? && -f $WORK/.created-by && $(cat "$WORK/.created-by") == "$$" ]]; then
    rm -rf -- "$WORK"
  fi
  if [[ -n $SECTION && -d $OUT/$SECTION ]]; then
    echo "exit=$code" >> "$OUT/$SECTION/meta.txt"
    echo "finished=$(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$OUT/$SECTION/meta.txt"
  fi
  exit "$code"
}

stop_child() {
  [[ -n $CHILD ]] || return 0
  if kill -0 "$CHILD" 2>/dev/null; then
    kill -TERM "$CHILD" 2>/dev/null || true
    for _ in $(seq 1 60); do kill -0 "$CHILD" 2>/dev/null || break; sleep 1; done
    kill -0 "$CHILD" 2>/dev/null && kill -KILL "$CHILD" 2>/dev/null
  fi
  wait "$CHILD" 2>/dev/null || true
  CHILD=''
}

start_section() {
  # One measurement at a time on this machine: a second script refuses instead of waiting.
  exec 9>/run/lock/mfc-pqc129-measure.lock
  flock -n 9 || die "another measurement is running"
  [[ ! -e $OUT/$SECTION ]] || die "$OUT/$SECTION already exists; results are never overwritten, use a new --out"
  taskset -pc "$HELPER_CPU" $$ >/dev/null
  local cpu load free_mb disk_mb
  cpu=$(awk -F': ' '/^model name/ {print $2; exit}' /proc/cpuinfo)
  load=$(cut -d' ' -f1 /proc/loadavg)
  free_mb=$(awk '/^MemAvailable/ {print int($2 / 1024)}' /proc/meminfo)
  mkdir -p "$OUT/$SECTION"
  trap cleanup EXIT
  trap 'exit 130' INT TERM HUP
  disk_mb=$(df -Pm "$OUT" | awk 'NR == 2 {print $4}')
  {
    echo "section=$SECTION"; echo "smoke=$SMOKE"; echo "commit=$COMMIT"; echo "unit=$MFC_MEASURE_UNIT.scope"
    echo "started=$(date -u +%Y-%m-%dT%H:%M:%SZ)"; echo "cpu_model=$cpu"; echo "kernel=$(uname -r)"
    echo "load_before=$load"; echo "mem_available_mb=$free_mb"; echo "disk_free_mb=$disk_mb"; echo "runs=$RUNS"
    echo "mode=nice 19, ionice idle, cpu $CPU, compiled Wasm, MemoryMax 3G, CPUWeight 1"
  } > "$OUT/$SECTION/meta.txt"
  if ((!SMOKE)); then
    [[ $cpu == *"$REFERENCE_CPU"* ]] || die "this is not the reference machine: $cpu"
    awk -v l="$load" -v m="$MAX_LOAD" 'BEGIN {exit !(l <= m)}' || die "load average $load is above $MAX_LOAD"
    ((free_mb >= 4096)) || die "only $free_mb MB of memory available, 4096 needed"
    [[ -n $V1_RPC ]] || die "--v1-rpc is required, so the live validator is watched"
  fi
  ((disk_mb >= 5120)) || die "only $disk_mb MB of disk free, 5120 needed"
  STOP=$OUT/$SECTION/STOP
  WORK=$(mktemp -d "$OUT/$SECTION/mfc-pqc129-work.XXXXXXXXXX")
  echo "$$" > "$WORK/.created-by"
  if [[ -n $V1_RPC ]]; then
    node "$HERE/lib/watch-v1.mjs" "$V1_RPC" "$OUT/$SECTION/v1-watch.jsonl" "$STOP" 9>&- &
    WATCHER=$!
    # The first good reading must come before any load.
    for _ in $(seq 1 30); do [[ -s $OUT/$SECTION/v1-watch.jsonl ]] && break; [[ -e $STOP ]] && break; sleep 1; done
    check_guard
    [[ -s $OUT/$SECTION/v1-watch.jsonl ]] || die "no reading from the live validator"
  fi
  log "started; stop with:  touch $STOP   or   systemctl stop $MFC_MEASURE_UNIT.scope"
}

check_guard() {
  [[ ! -e $STOP ]] || { stop_child; die "STOP: $(cat "$STOP")"; }
  if [[ -n $WATCHER ]] && ! kill -0 "$WATCHER" 2>/dev/null; then stop_child; die "the watch on the live validator ended"; fi
}

# guarded SECONDS LOG CMD...: run in the background, look at the guard every 2 s, return the exit code.
guarded() {
  local limit=$1 logfile=$2 begin code=0; shift 2
  begin=$SECONDS
  "$@" > "$logfile" 2>&1 9>&- &
  CHILD=$!
  while kill -0 "$CHILD" 2>/dev/null; do
    check_guard
    ((SECONDS - begin <= limit)) || { stop_child; die "time limit of $limit s: $*"; }
    sleep 2
  done
  wait "$CHILD" || code=$?
  CHILD=''
  return "$code"
}

# The measured process: chosen cores, lowest priority, no environment of the live services. Call it only in the
# background: `exec` replaces the subshell, so that $! is the process itself and stopping it leaves nothing behind.
measured() { local cpus=$1; shift; exec env -i PATH="$PATH" HOME="$WORK" LANG=C.UTF-8 nice -n 19 ionice -c3 taskset -c "$cpus" "$@"; }
