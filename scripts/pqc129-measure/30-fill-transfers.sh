#!/usr/bin/env bash
# Block fill with hybrid transfer_keep_alive, every one to a new account; model limit 861 per block.
HERE=$(cd "$(dirname "$0")" && pwd)
# KIND, LIMIT and SECTION are read by lib/fill-run.sh.
# shellcheck disable=SC2034
KIND=transfer LIMIT=861 SECTION=fill-transfers
# shellcheck source=lib/fill-run.sh
source "$HERE/lib/fill-run.sh" "$@"
