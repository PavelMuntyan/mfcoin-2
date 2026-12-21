import json, sys, struct
src, dst, alice, bob = sys.argv[1:5]
s = json.load(open(src))
s.update(id="grot-local", name="GRANDPA rotation local test", chainType="Local", protocolId="grotlocal", bootNodes=[])
top = s["genesis"]["raw"]["top"]
G = "0x5f9cc45b7a00c5899361e1c6099678dc"
def auth(pk): return bytes.fromhex(pk[2:]) + struct.pack("<Q", 1)
assert G + "5e0621c4869aa60c02be9adcc98a0d1d" in top
# Grandpa::Authorities = [Alice]
top[G + "5e0621c4869aa60c02be9adcc98a0d1d"] = "0x" + (b"\x04" + auth(alice)).hex()
# Grandpa::PendingChange = { scheduled_at: 5, delay: 5, next_authorities: [Bob], forced: None }
top[G + "2ff65991b1c915dd6cc8d4825eacfcb4"] = "0x" + (struct.pack("<II", 5, 5) + b"\x04" + auth(bob) + b"\x00").hex()
top["0x" + b"mfc-grandpa-rotation-test".hex()] = "0x01"
json.dump(s, open(dst, "w"))
