#!/usr/bin/env bash
# Download the NIST ACVP ML-DSA vectors pinned to ACVP-Server commit c719d09 and check them.
#   ./fetch-vectors.sh [DIR]   (default: ./vectors)
set -euo pipefail
DIR=${1:-vectors}
COMMIT=c719d09ba78c58c8a2083f0967c23fafb2e088bc
mkdir -p "$DIR"
while read -r sum name; do
  curl -fsSL -o "$DIR/$name.json" "https://raw.githubusercontent.com/usnistgov/ACVP-Server/$COMMIT/gen-val/json-files/ML-DSA-$name-FIPS204/internalProjection.json"
  echo "$sum  $DIR/$name.json" | shasum -a 256 -c -
done <<'SUMS'
d4f2771fcb883f8cb77503b6e10416b0e2d4f7c20f5cd4998fa387a3b8ac9c8c keyGen
ba88872cab864233a00a440bd8702fc6592ab28c46f556d608c82e36a6b0d3b6 sigGen
4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a sigVer
SUMS
