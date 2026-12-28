#!/usr/bin/env bash
# Block fill with hybrid remarks of 32 bytes; model limit 949 per block.
HERE=$(cd "$(dirname "$0")" && pwd)
# KIND, LIMIT and SECTION are read by lib/fill-run.sh.
# shellcheck disable=SC2034
KIND=remark LIMIT=949 SECTION=fill-remarks
# shellcheck source=lib/fill-run.sh
source "$HERE/lib/fill-run.sh" "$@"
