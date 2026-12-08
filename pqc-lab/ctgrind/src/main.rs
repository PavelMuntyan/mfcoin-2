//! ctgrind / TIMECOP-style constant-time check of ML-DSA signing.
//!
//! Secret inputs are marked *undefined* for Valgrind memcheck. Memcheck then reports every
//! conditional branch and every memory address that depends on them, with a stack trace:
//! "Conditional jump or move depends on uninitialised value(s)" or "Use of uninitialised value".
//! Arithmetic on secrets is not reported, so a variable-time division (RUSTSEC-2025-0144) needs
//! the separate disassembly scan in the workflow.
//!
//! What is secret in the expanded signing key (FIPS 204, Algorithm 24 skEncode):
//!   rho (32) | K (32) | tr (64) | s1 | s2 | t0
//! rho and tr are public (rho is in the public key, tr = H(pk)), so only K, s1, s2 and t0 are
//! marked, together with the signing randomness `rnd`. Branches on public data, such as ExpandA
//! rejection sampling on rho, are therefore not reported.
//!
//! Each implementation runs in its own process (argument: rustcrypto | fips204 | libcrux) so
//! the reports can be attributed.
use pqc_lab::{Fips204, Impl, Libcrux, Param, RustCrypto};

extern "C" {
    fn ct_secret(p: *mut u8, n: usize);
    fn ct_public(p: *mut u8, n: usize);
}

fn main() {
    let which = std::env::args().nth(1).expect("rustcrypto | fips204 | libcrux");
    let imp: &dyn Impl = match which.as_str() {
        "rustcrypto" => &RustCrypto,
        "fips204" => &Fips204,
        "libcrux" => &Libcrux,
        other => panic!("unknown implementation {other}"),
    };
    let p = Param::P65;
    let ctx = b"mfcoin/tx/v1";
    let mut attempts_total = 0usize;
    for k in 0..4u8 {
        let (_, sk) = imp.keygen(p, &[k + 1; 32]).unwrap();
        for m in 0..4u8 {
            let mut sk = sk.clone();
            let mut rnd = [0x5a ^ m; 32];
            let msg = [m; 48];
            unsafe {
                ct_secret(sk.as_mut_ptr().add(32), 32); // K
                ct_secret(sk.as_mut_ptr().add(128), sk.len() - 128); // s1 | s2 | t0
                ct_secret(rnd.as_mut_ptr(), 32);
            }
            let mut sig = imp.sign(p, &sk, &msg, ctx, &rnd).expect("sign");
            // The finished signature is public.
            unsafe { ct_public(sig.as_mut_ptr(), sig.len()) };
            std::hint::black_box(&sig);
            attempts_total += 1;
        }
    }
    eprintln!("CTGRIND_DONE {} signatures with {}", attempts_total, imp.name());
}
