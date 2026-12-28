#!/usr/bin/env bash
# Read-only look at the machine before the measurement. Starts nothing, writes nothing.
#   ./00-preflight.sh http://127.0.0.1:9980
set -Eeuo pipefail
[[ $(uname -s) == Linux ]] || { echo "Linux only" >&2; exit 2; }
rpc=${1:?live validator RPC, for example http://127.0.0.1:9980}
bad=0
check() { if eval "$2"; then echo "ok   $1"; else echo "BAD  $1"; bad=1; fi; }
cpu=$(awk -F': ' '/^model name/ {print $2; exit}' /proc/cpuinfo)
free_mb=$(awk '/^MemAvailable/ {print int($2 / 1024)}' /proc/meminfo)
load=$(cut -d' ' -f1 /proc/loadavg)
disk_mb=$(df -Pm /root | awk 'NR == 2 {print $4}')
check "CPU $cpu" '[[ $cpu == *"E3-1240 v3"* ]]'
check "memory available $free_mb MB (4096 needed)" '((free_mb >= 4096))'
check "disk free $disk_mb MB (5120 needed)" '((disk_mb >= 5120))'
check "load $load (2 at most)" 'awk -v l="$load" "BEGIN {exit !(l <= 2)}"'
for t in systemd-run flock ss taskset ionice nice curl node awk; do check "tool $t" 'command -v "$t" >/dev/null'; done
check "Node.js $(node --version 2>/dev/null) (18 needed)" '[[ $(node -p "Number(process.versions.node.split(\".\")[0]) >= 18") == true ]]'
check "cgroup v2" '[[ $(stat -fc %T /sys/fs/cgroup) == cgroup2fs ]]'
for p in 39944 39333; do check "port $p free" '[[ -z $(ss -Hltn "sport = :$p") ]]'; done
echo "governor $(cat /sys/devices/system/cpu/cpu7/cpufreq/scaling_governor 2>/dev/null || echo unknown), hyper-thread pair of cpu 7: $(cat /sys/devices/system/cpu/cpu7/topology/thread_siblings_list)"
ask() { curl -sf -m 5 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[$2]}" "$rpc"; }
num() { node -p 'Number(JSON.parse(process.argv[1]).result.number)' "$1"; }
best=$(num "$(ask chain_getHeader '')")
final=$(num "$(ask chain_getHeader "\"$(node -p 'JSON.parse(process.argv[1]).result' "$(ask chain_getFinalizedHead '')")\"")")
check "live validator best $best, finalized $final (at most 5 behind)" '((best - final <= 5))'
((bad == 0)) && echo PREFLIGHT_OK || { echo PREFLIGHT_BAD; exit 1; }
