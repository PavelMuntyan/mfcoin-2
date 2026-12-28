#!/usr/bin/env bash
# Turn a clean checkout of runtime 128 into the source of one of the two fallbacks for runtime 129.
#
#   scripts/r129-fallback-tree.sh rollback|emergency TREE
#
# rollback:  runtime 128 code as spec 130, transaction version 3, with the migration that releases PQC deposits
#            and clears PqcKeys (pallet index 14). It is the reviewed rollback of the 127 line, the runtime part
#            of 1b77ab8..f5c9f0c (branch pqc-rehearsal-rollback-127), applied to 128. The only adaptation is
#            the old version number in the context: 127 -> 128.
# emergency: runtime 128 code with one change, spec_version 128 -> 129, because Substrate selects a
#            codeSubstitutes entry by spec_version.
# TREE needs the commits 1b77ab8 and f5c9f0c in its object store. Nothing is committed.
set -euo pipefail

BASE_128=8a1e1d2
ROLLBACK_127_FROM=1b77ab8
ROLLBACK_127_TO=f5c9f0cd734bb8327dfb81ad9ccf9c9ac4ae52a7
kind=$1
cd "$2"

fail() { echo "$*" >&2; exit 1; }
[ "$(git rev-parse HEAD)" = "$(git rev-parse "$BASE_128^{commit}")" ] || fail "the tree is not runtime 128 ($BASE_128)"
[ -z "$(git status --porcelain)" ] || fail "the tree is not clean"
version() { sed -nE "s/^[[:space:]]$1: ([0-9]+),\$/\1/p" runtime/src/lib.rs; }
[ "$(version spec_version)/$(version transaction_version)" = 128/1 ] || fail "unexpected runtime version"

case "$kind" in
  rollback)
    git diff "$ROLLBACK_127_FROM" "$ROLLBACK_127_TO" -- runtime \
      | sed -E 's/^-([[:space:]])spec_version: 127,$/-\1spec_version: 128,/' | git apply --index
    [ "$(git diff --cached --name-only | tr '\n' ' ')" = "runtime/src/configs/mod.rs runtime/src/lib.rs runtime/src/pqc_cleanup.rs " ] || fail "unexpected source change"
    cmp <(git show "$ROLLBACK_127_TO:runtime/src/pqc_cleanup.rs") runtime/src/pqc_cleanup.rs
    want=130/3 ;;
  emergency)
    sed -E 's/^([[:space:]])spec_version: 128,$/\1spec_version: 129,/' runtime/src/lib.rs > runtime/src/lib.rs.new
    cat runtime/src/lib.rs.new > runtime/src/lib.rs
    rm runtime/src/lib.rs.new
    git add runtime/src/lib.rs
    [ "$(git diff --cached --numstat)" = "$(printf '1\t1\truntime/src/lib.rs')" ] || fail "unexpected source change"
    want=129/1 ;;
  *) fail "unknown fallback: $kind" ;;
esac
[ "$(version spec_version)/$(version transaction_version)" = "$want" ] || fail "unexpected version after the change"
echo "$kind: $(git rev-parse HEAD) + staged diff, spec/tx $want, tree $(git write-tree)"
