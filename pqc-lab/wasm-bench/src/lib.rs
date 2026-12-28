//! ML-DSA-65 (fips204 0.5.2, the runtime's verifier) for the browser benchmark page in mf-life
//! `developers/pqc-bench/`. No allocator, no bindings: JavaScript writes inputs into fixed buffers
//! in linear memory, calls an operation and reads the outputs.
//!
//! Buffers: `seed` 32, `rnd` 32, `msg` 64, `pk` 1952, `sk` 4032, `sig` 3309 bytes.
//! - `keygen()`        seed -> pk, sk                (ML-DSA.KeyGen_internal)
//! - `sign(len) -> i32` sk, rnd, msg[..len] -> sig  (external ML-DSA.Sign, hedged when rnd is random)
//! - `verify(len) -> i32` pk, msg[..len], sig -> 1 valid / 0 invalid
//! The context is fixed to `mfcoin/tx/v1`, the hybrid transaction context.
//! Benchmark only: secrets stay in linear memory and are not wiped. Not a wallet.
//!
//! Build: `cargo +1.88.0 build --release --locked --target wasm32-unknown-unknown` (macOS arm64) gives 190,552 bytes,
//! SHA-256 7a304ef3d17e70269e6eaf97011bf7d21c49a5671da9c449dcb8a69b0e25ec47. The page still ships the 0.5.0 build 3bd89d65….
#![no_std]

use fips204::{
    ml_dsa_65::{self, PrivateKey, PublicKey, PK_LEN, SIG_LEN, SK_LEN},
    traits::{KeyGen, SerDes, Signer, Verifier},
};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

const CTX: &[u8] = b"mfcoin/tx/v1";

static mut SEED: [u8; 32] = [0; 32];
static mut RND: [u8; 32] = [0; 32];
static mut MSG: [u8; 64] = [0; 64];
static mut PK: [u8; PK_LEN] = [0; PK_LEN];
static mut SK: [u8; SK_LEN] = [0; SK_LEN];
static mut SIG: [u8; SIG_LEN] = [0; SIG_LEN];

macro_rules! ptr {
    ($name:ident, $buf:ident) => {
        #[no_mangle]
        pub extern "C" fn $name() -> *mut u8 {
            core::ptr::addr_of_mut!($buf) as *mut u8
        }
    };
}
ptr!(seed_ptr, SEED);
ptr!(rnd_ptr, RND);
ptr!(msg_ptr, MSG);
ptr!(pk_ptr, PK);
ptr!(sk_ptr, SK);
ptr!(sig_ptr, SIG);

#[no_mangle]
pub unsafe extern "C" fn keygen() {
    let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&*core::ptr::addr_of!(SEED));
    PK = pk.into_bytes();
    SK = sk.into_bytes();
}

#[no_mangle]
pub unsafe extern "C" fn sign(len: usize) -> i32 {
    let msg = &(&*core::ptr::addr_of!(MSG))[..len.min(64)];
    let Ok(sk) = PrivateKey::try_from_bytes(*core::ptr::addr_of!(SK)) else { return 0 };
    match sk.try_sign_with_seed(&*core::ptr::addr_of!(RND), msg, CTX) {
        Ok(sig) => {
            SIG = sig;
            1
        },
        Err(_) => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn verify(len: usize) -> i32 {
    let msg = &(&*core::ptr::addr_of!(MSG))[..len.min(64)];
    let Ok(pk) = PublicKey::try_from_bytes(*core::ptr::addr_of!(PK)) else { return 0 };
    pk.verify(msg, &*core::ptr::addr_of!(SIG), CTX) as i32
}
