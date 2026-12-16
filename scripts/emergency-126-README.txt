Testnet 2 emergency runtime "125 as 126" (PQC v12 §4.3, mfcoin-2 pqc-on-125-v12 docs/PQC-V12-FIPS204.md).
Staged 2026-12-16; NOT in use. Only for a halt of Testnet 2 after runtime 126.
runtime-125-as-126.compact.compressed.wasm: 3be879c with spec_version 126 only; CI run 49765763428;
  blake2 0x02c3fbb27357732f65f57efbbb5313713c1c325e0d7e605d0037ecf6c4595634
  sha256 6f42c4b6623006f2cde786591c41064ac9d4422e2e5c5f6c325c2a16879d418a
  reproduced outside GitHub by the second reviewer.
make-substitute-spec.py KEY: KEY = highest best block over ALL Testnet 2 nodes at the halt (NOT + 1:
  blocks from KEY + 1 run the substitute). Corrected 2026-12-16; the first staged copy said + 1.
