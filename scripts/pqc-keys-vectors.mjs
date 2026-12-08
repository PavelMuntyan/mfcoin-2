// Checks the HKDF step of the 11.4 key-derivation test vectors (docs/PQC-KEYS-11.4.md, section 8).
// Dependency-free: node scripts/pqc-keys-vectors.mjs   ->  prints PQC_KEYS_VECTORS_OK or exits 1.
// The KeyGen step (xi -> public key) is checked across implementations by
// `cargo run --release --example keygen_vectors` in pqc-lab/.
import { hkdfSync } from 'node:crypto';

const SALT = Buffer.from('mfcoin/pqc-keygen/v1');
const LABEL = Buffer.from('ML-DSA-65');

export function deriveXi(entropy, index) {
  if (entropy.length !== 32) throw new Error('entropy must be 32 bytes');
  if (!Number.isInteger(index) || index < 0 || index > 0xffffffff) throw new Error('index must be u32');
  const le = Buffer.alloc(4);
  le.writeUInt32LE(index);
  return Buffer.from(hkdfSync('sha256', entropy, SALT, Buffer.concat([LABEL, le]), 32));
}

const VECTORS = [
  ['00'.repeat(32), 0, 'f71de9b2c9dfe8c829ba8ef57e7b79870d63cb0bb7d70bee3f094d87ce092985'],
  ['00'.repeat(32), 1, '39d8a5223d37e4b4e72331cb7b04b3a514b770b4e0b7156471801af04dcd0dcb'],
  ['000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f', 0, '94d84824d02d6bd11be6ea5d87e8955f791df260cce028312b7746130d9fefc1'],
  ['000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f', 1, 'd9a399b41b937b661b4d8d6193e903d87aa67ef5936e63d684ad38d5f908516d'],
  ['ff'.repeat(32), 0, '282314aa0389510dadbc5e63d55135398cf005e588aa72643b23934a11d34f40'],
  ['ff'.repeat(32), 1, 'c5dcb36769b0c4ce2a53ee2f236b23f398fd1891807bc11f32f0615a1f29c0c1'],
];

let failed = 0;
for (const [entropy, index, expected] of VECTORS) {
  const got = deriveXi(Buffer.from(entropy, 'hex'), index).toString('hex');
  if (got !== expected) { failed++; console.error(`MISMATCH entropy=${entropy} index=${index} got=${got}`); }
}
if (failed) process.exit(1);
console.log(`PQC_KEYS_VECTORS_OK ${VECTORS.length}`);
