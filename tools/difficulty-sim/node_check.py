#!/usr/bin/env python3
"""Follows a running ASERT test node and checks the difficulty of every new best block.

    node_check.py RPC_URL ACTIVATION UNTIL_HEIGHT LOG

For each new best block B the node's `mfc_powWork` difficulty (the work required of B's child) is
compared with the reference `asert_target` computed from the anchor (block ACTIVATION - 1, whose
target is the genesis target of the test chain) and B's timestamp. Writes one line per block to LOG
and exits 0 at UNTIL_HEIGHT, 1 on the first mismatch. A best block replaced before it is sampled is
simply not checked; the summary reports how many were.
"""
import json
import os
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from asert_ref import asert_target, U256_MAX  # noqa: E402

NOW_KEY = "0xf0c365c3cf59d671eb72da0e7a4113c49f1f0515f462cdcf84e0f1d6045dfcbb"  # Timestamp::Now
GENESIS_DIFFICULTY = 25_000


def rpc(url, method, params=None):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or []}).encode()
    request = urllib.request.Request(url, body, {"content-type": "application/json"})
    with urllib.request.urlopen(request, timeout=5) as response:
        return json.load(response).get("result")


def timestamp(url, block_hash):
    raw = rpc(url, "state_getStorage", [NOW_KEY, block_hash])
    return int.from_bytes(bytes.fromhex(raw[2:]), "little")


def main():
    url, activation, until, log_path = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    # The anchor's stored target: the genesis difficulty converted to a target and back, as the node does.
    anchor_target = U256_MAX // (U256_MAX // (U256_MAX // GENESIS_DIFFICULTY))
    anchor = None
    checked = 0
    highest = 0
    seen = set()
    with open(log_path, "a", buffering=1) as log:
        while True:
            try:
                work = rpc(url, "mfc_powWork")
            except Exception as error:  # node restarting
                log.write(f"{time.time():.0f} rpc-error {error}\n")
                time.sleep(1)
                continue
            if not work:
                time.sleep(0.1)
                continue
            best = work["bestHash"]
            if best in seen:
                time.sleep(0.2)
                continue
            seen.add(best)
            number = int(rpc(url, "chain_getHeader", [best])["number"], 16)
            if number + 1 < activation:
                continue
            if anchor is None:
                anchor_hash = rpc(url, "chain_getBlockHash", [activation - 1])
                anchor = (timestamp(url, anchor_hash), activation - 1)
            expected = U256_MAX // asert_target(anchor_target, anchor[0], anchor[1], timestamp(url, best), number)
            node = int(work["difficulty"])
            ok = node == expected
            checked += 1
            highest = max(highest, node)
            log.write(f"{number} node {node} ref {expected} {'MATCH' if ok else 'MISMATCH'}\n")
            if not ok:
                print(f"MISMATCH at parent {number}: node {node}, reference {expected}")
                sys.exit(1)
            if number >= until:
                print(f"checked {checked} blocks up to #{number}, all match; highest difficulty {highest}")
                return


if __name__ == "__main__":
    main()
