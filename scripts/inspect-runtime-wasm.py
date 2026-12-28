#!/usr/bin/env python3
"""Size, hashes, runtime version and host imports of a compact.compressed runtime Wasm, read from the file itself.

  inspect-runtime-wasm.py FILE OUTDIR SPEC TX

Fails if spec_version / transaction_version differ from SPEC / TX, or if the release delay of a runtime upgrade
(2 days = 28,800 blocks) is not in the code. Needs `zstd`.
"""
import hashlib
import os
import subprocess
import sys

path, out, want_spec, want_tx = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
data = open(path, "rb").read()
# Substrate prefixes zstd-compressed code with an 8-byte magic.
assert data[:8] == bytes([82, 188, 83, 118, 70, 219, 142, 5]), "not a compressed runtime"
wasm = subprocess.run(["zstd", "-d", "-c"], input=data[8:], capture_output=True, check=True).stdout


def leb(b, i):
    r = s = 0
    while True:
        x = b[i]
        i += 1
        r |= (x & 0x7F) << s
        s += 7
        if x < 0x80:
            return r, i


def compact(b, i):
    m = b[i] & 3
    if m == 0:
        return b[i] >> 2, i + 1
    if m == 1:
        return int.from_bytes(b[i:i + 2], "little") >> 2, i + 2
    return int.from_bytes(b[i:i + 4], "little") >> 2, i + 4


i, version, apis, imports, code = 8, None, 0, [], b""
while i < len(wasm):
    sid = wasm[i]
    size, i = leb(wasm, i + 1)
    end = i + size
    if sid == 0:
        n, j = leb(wasm, i)
        if wasm[j:j + n] == b"runtime_version":
            version = wasm[j + n:end]
        elif wasm[j:j + n] == b"runtime_apis":
            apis = (end - j - n) // 12  # [u8; 8] id and u32 version
    elif sid == 2:
        count, j = leb(wasm, i)
        for _ in range(count):
            n, j = leb(wasm, j)
            module = wasm[j:j + n].decode()
            n, j = leb(wasm, j + n)
            name = wasm[j:j + n].decode()
            j += n
            kind = wasm[j]
            j += 1
            if kind == 0:
                _, j = leb(wasm, j)
            elif kind in (1, 2):
                j += kind == 1
                flags, j = leb(wasm, j)
                _, j = leb(wasm, j)
                if flags & 1:
                    _, j = leb(wasm, j)
            else:
                j += 2
            imports.append(f"{module}.{name}")
    elif sid == 10:
        code = wasm[i:end]
    i = end

assert version, "no runtime_version section"
n, j = compact(version, 0)
spec_name = version[j:j + n].decode()
n, j = compact(version, j + n)
j += n + 4  # impl_name, authoring_version
spec = int.from_bytes(version[j:j + 4], "little")
n, j = compact(version, j + 8)  # spec_version, impl_version; then the list of APIs (empty here: they have their own section)
tx = int.from_bytes(version[j + 12 * n:j + 12 * n + 4], "little")


def signed_leb(v):
    r = b""
    while True:
        x = v & 0x7F
        v >>= 7
        if v == 0 and not x & 0x40:
            return r + bytes([x])
        r += bytes([x | 0x80])


constants = {blocks: code.count(b"\x41" + signed_leb(blocks)) for blocks in (28_800, 100_800, 432_000)}
blake2 = "0x" + hashlib.blake2b(data, digest_size=32).hexdigest()
lines = [
    f"size: {len(data)} bytes ({len(wasm)} uncompressed)",
    f"blake2-256: {blake2}",
    f"sha256: {hashlib.sha256(data).hexdigest()}",
    f"runtime: {spec_name} spec {spec} tx {tx}, {apis} runtime APIs",
    f"host imports: {len(imports)}",
    "i32 constants in the code: " + ", ".join(f"{k} x{v}" for k, v in constants.items()),
]
os.makedirs(out, exist_ok=True)
for name, text in {"blake2": blake2, "host-imports.txt": "\n".join(sorted(imports)), "summary.txt": "\n".join(lines)}.items():
    with open(f"{out}/{name}", "w") as f:
        f.write(text + "\n")
print("\n".join(lines))
if (spec, tx) != (want_spec, want_tx):
    sys.exit(f"spec/tx {spec}/{tx}, expected {want_spec}/{want_tx}")
if not constants[28_800]:
    sys.exit("the 2-day upgrade delay is not in the code: is this a devnet build?")
print("WASM_OK")
