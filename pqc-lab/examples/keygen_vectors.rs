//! Cross-implementation check of the 11.4 key-derivation test vectors (docs/PQC-KEYS-11.4.md).
//!
//!   cargo run --release --example keygen_vectors -- XI_HEX [XI_HEX ...]
//!
//! For each 32-byte seed xi prints the ML-DSA-65 public key from every implementation and fails
//! if any two implementations disagree. The derivation xi = HKDF(...) itself is checked by
//! scripts/pqc-keys-vectors.mjs; this example only covers the FIPS 204 KeyGen step.
use pqc_lab::{implementations, Param};

fn main() {
    let mut failed = false;
    for arg in std::env::args().skip(1) {
        let bytes = hex::decode(arg.trim_start_matches("0x")).expect("hex");
        let xi: [u8; 32] = bytes.try_into().expect("32-byte seed");
        let mut first: Option<Vec<u8>> = None;
        for imp in implementations() {
            let Some((pk, _)) = imp.keygen(Param::P65, &xi) else {
                continue;
            };
            match &first {
                None => {
                    println!("xi {} pk {}", hex::encode(xi), hex::encode(&pk));
                    first = Some(pk);
                }
                Some(expected) if *expected != pk => {
                    eprintln!("MISMATCH {} for xi {}", imp.name(), hex::encode(xi));
                    failed = true;
                }
                Some(_) => eprintln!("  agrees: {}", imp.name()),
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
