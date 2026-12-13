//! Development helper for the stage 11.3 prototype: derive an ML-DSA-65 key from a 32-byte seed
//! and sign a message with a context. Not a wallet; the seed is passed on the command line.
//!
//!   mldsa_sign SEED_HEX CONTEXT MSG_HEX   ->  prints "PUBLIC_HEX SIGNATURE_HEX"
use fips204::{
	ml_dsa_65,
	traits::{KeyGen, SerDes, Signer},
};

fn hex(s: &str) -> Vec<u8> {
	let s = s.trim_start_matches("0x");
	(0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn to_hex(b: &[u8]) -> String {
	b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
	let a: Vec<String> = std::env::args().collect();
	let seed: [u8; 32] = hex(&a[1]).try_into().expect("32-byte seed");
	let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&seed);
	let sig = sk.try_sign_with_seed(&[0; 32], &hex(&a[3]), a[2].as_bytes()).expect("sign");
	println!("{} {}", to_hex(&pk.into_bytes()), to_hex(&sig));
}
