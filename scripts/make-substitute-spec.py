#!/usr/bin/env python3
"""Write the Testnet 2 chain spec with the emergency codeSubstitutes entry (PQC v12 §4.3).

  python3 make-substitute-spec.py KEY [CHAIN_SPEC]

KEY = the HIGHEST best block over all Testnet 2 nodes at the halt (blocks from KEY + 1 run the substitute:
the substitute is chosen for a block when its parent's number is >= KEY).
Refuses to run if the emergency runtime file is not the published one. Writes <spec>.substitute-KEY.json next to
the spec and prints its SHA-256. Using it needs the node preflight manifest updated (new spec hash), and the
substitute then stays in the published Testnet 2 spec for good. After the restart, reconnect or restart every
signing client and drop cached 126 metadata (explorer indexer and API, faucet, relayer, wallets).
"""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
WASM = os.path.join(HERE, "runtime-125-as-126.compact.compressed.wasm")
SHA256 = "6f42c4b6623006f2cde786591c41064ac9d4422e2e5c5f6c325c2a16879d418a"
BLAKE2 = "0x02c3fbb27357732f65f57efbbb5313713c1c325e0d7e605d0037ecf6c4595634"
SPEC_ID = "mfcoin2-testnet-2"

if len(sys.argv) not in (2, 3) or not sys.argv[1].isdigit():
    sys.exit(__doc__)
key = int(sys.argv[1])
if key < 1:
    sys.exit("KEY must be >= 1: a substitute from genesis would replace every block (typo guard)")
spec_path = sys.argv[2] if len(sys.argv) == 3 else "/opt/mfcoin-testnet2/chain-spec-raw.json"
code = open(WASM, "rb").read()
if hashlib.sha256(code).hexdigest() != SHA256 or "0x" + hashlib.blake2b(code, digest_size=32).hexdigest() != BLAKE2:
    sys.exit("emergency runtime does not match the published hash")
spec = json.load(open(spec_path))
if spec.get("id") != SPEC_ID:
    sys.exit(f"not the Testnet 2 spec: id {spec.get('id')}")
if spec.get("codeSubstitutes"):
    sys.exit(f"spec already has codeSubstitutes: {list(spec['codeSubstitutes'])}")
spec["codeSubstitutes"] = {str(key): "0x" + code.hex()}
out = f"{os.path.splitext(spec_path)[0]}.substitute-{key}.json"
with open(out, "w") as f:
    json.dump(spec, f)
print(f"{out}\nkey #{key}, spec id {spec.get('id')}, sha256 {hashlib.sha256(open(out, 'rb').read()).hexdigest()}")
