#!/usr/bin/env python3
"""Run an external miner against a small stand-in for the node's mining RPC and check its seals.

1. The first job cannot be solved. One mfc_powWork call then fails with HTTP 500, and from there on the
   same parent has an easy target: a miner that recovers sends a seal without waiting for a new block.
2. The parent changes: the miner has to send a valid seal for the new one.
Every seal is checked with hashlib. Exit 1 if a seal is wrong or the second step fails.
"""
import hashlib, json, subprocess, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HARD, EASY = "0x" + "00" * 32, "0x000000ff" + "ff" * 28
lock = threading.Lock()
state = {"parent": 1, "target": HARD, "calls": 0, "failed_at": None, "seals": []}


def job(parent):
    return "0x" + f"{parent:064x}", "0x" + hashlib.sha256(b"job %d" % parent).hexdigest()


def answer(method, params):
    best, pre = job(state["parent"])
    if method == "system_health":
        return {"peers": 3, "isSyncing": False, "shouldHavePeers": True}
    if method == "chain_getFinalizedHead":
        return "0x" + "11" * 32
    if method == "chain_getHeader":
        return {"number": "0x1", "digest": {"logs": []}}
    if method == "mfc_powWork":
        return {"bestHash": best, "preHash": pre, "target": state["target"], "difficulty": "1000000", "notBefore": int(time.time() * 1000)}
    if method == "mfc_submitPowSeal":
        parent = int(params[0], 16)
        digest = hashlib.sha256(bytes.fromhex(job(parent)[1][2:]) + bytes.fromhex(params[1][2:])).digest()
        state["seals"].append((parent, digest <= bytes.fromhex(EASY[2:]), time.time()))
        return parent == state["parent"]
    raise KeyError(method)


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        call = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        with lock:
            fail = False
            if call["method"] == "mfc_powWork" and state["failed_at"] is None:
                state["calls"] += 1
                fail = state["calls"] == 20
            if fail:
                state.update(failed_at=time.time(), target=EASY)
            else:
                result = answer(call["method"], call["params"])
        body = b"" if fail else json.dumps({"jsonrpc": "2.0", "id": call["id"], "result": result}).encode()
        self.send_response(500 if fail else 200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def wait_seal(parent, seconds):
    end = time.time() + seconds
    while time.time() < end:
        with lock:
            hit = next((s for s in state["seals"] if s[0] == parent), None)
        if hit:
            return hit
        time.sleep(0.1)
    return None


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
threading.Thread(target=server.serve_forever, daemon=True).start()
miner = subprocess.Popen(sys.argv[1:] + ["--rpc", f"http://127.0.0.1:{server.server_port}"])
try:
    end = time.time() + 30
    while state["failed_at"] is None and time.time() < end:
        time.sleep(0.1)
    if state["failed_at"] is None:
        sys.exit("FAIL: the miner did not poll the node while hashing")
    first = wait_seal(1, 20)
    print("RECOVERY:", f"seal {first[2] - state['failed_at']:.1f} s after the failed call" if first else
          "no seal within 20 s after one failed call: the miner waits for a new block", flush=True)
    with lock:
        state["parent"] = 2
    second = wait_seal(2, 20)
    print("NEW BLOCK:", "seal sent" if second else "no seal within 20 s", flush=True)
    bad = [s for s in state["seals"] if not s[1]]
    print(f"SEALS: {len(state['seals'])} sent, {len(bad)} do not meet the target")
    sys.exit(0 if second and not bad else 1)
finally:
    miner.terminate()
    miner.wait()
