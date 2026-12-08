"""Summarise valgrind --xml output: unique secret-dependent sites per implementation.

Each error is classified by the innermost frame that belongs to the implementation's crate, and
by the error kind (UninitCondition = branch, UninitValue = address or syscall argument)."""
import sys, xml.etree.ElementTree as ET
from collections import OrderedDict

CRATES = {"rustcrypto": ("ml_dsa::", "module_lattice::"), "fips204": ("fips204::",), "libcrux": ("libcrux_ml_dsa::", "libcrux_"), "libcrux-portable": ("libcrux_ml_dsa::", "libcrux_")}

def main(which, path):
    root = ET.parse(path).getroot()
    sites = OrderedDict()
    for err in root.findall("error"):
        kind = err.findtext("kind")
        frames = err.find("stack").findall("frame")
        names = [(f.findtext("fn") or "?", f.findtext("file"), f.findtext("line")) for f in frames]
        own = next((n for n in names if n[0].startswith(CRATES[which])), names[0])
        key = (kind, own[0])
        loc = f"{own[1]}:{own[2]}" if own[1] else ""
        count = int(err.findtext("count") or 1) if err.find("count") is not None else 1
        sites.setdefault(key, [0, loc, [n[0] for n in names[:6]]])
        sites[key][0] += 1
    print(f"## {which}: {len(sites)} unique secret-dependent sites")
    for (kind, fn), (n, loc, stack) in sites.items():
        print(f"- {kind:16} {fn}  {loc}")
        print(f"    stack: {' <- '.join(stack)}")

main(sys.argv[1], sys.argv[2])
