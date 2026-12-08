//! Writes valid verify_diff inputs (one per parameter set and context length) so the fuzzer starts
//! from signatures that pass and mutates from there. Run: cargo run --bin seed_corpus DIR
use pqc_lab::{Impl, Param, RustCrypto};
fn main() {
    let dir = std::env::args().nth(1).expect("corpus dir");
    std::fs::create_dir_all(&dir).unwrap();
    for (pi, p) in [Param::P44, Param::P65, Param::P87].into_iter().enumerate() {
        for (k, ctx_len) in [0usize, 1, 6, 255].into_iter().enumerate() {
            let (pk, sk) = RustCrypto.keygen(p, &[k as u8 + 1; 32]).unwrap();
            let ctx = vec![0x6du8; ctx_len];
            let msg: Vec<u8> = (0..(k * 50)).map(|i| i as u8).collect();
            let sig = RustCrypto.sign(p, &sk, &msg, &ctx, &[k as u8; 32]).unwrap();
            let mut input = vec![pi as u8, ctx_len as u8];
            input.extend(&pk);
            input.extend(&sig);
            input.extend(&ctx);
            input.extend(&msg);
            std::fs::write(format!("{dir}/valid-{}-{ctx_len}", p.name()), input).unwrap();
        }
    }
}
