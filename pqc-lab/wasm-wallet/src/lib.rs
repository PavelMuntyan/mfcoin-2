//! ML-DSA-65 (fips204 0.5.0, the runtime's verifier) for the MFCoin wallet, roadmap stage 11.4.
//! No allocator, no bindings: JavaScript writes inputs into fixed buffers in linear memory, calls
//! an operation and reads the outputs.
//!
//! Buffers: `seed` 32, `rnd` 32, `msg` 4096, `ctx` 255, `pk` 1952, `sig` 3309 bytes.
//! - `keygen()`                   seed -> pk                     (ML-DSA.KeyGen_internal(ξ = seed))
//! - `sign(msg_len, ctx_len) -> i32` seed, rnd, msg, ctx -> pk, sig; 1 ok / 0 error
//!   The secret key is rebuilt from the seed on every call and never leaves the module.
//!   Hedged signing: `rnd` must be fresh random bytes.
//! - `verify(msg_len, ctx_len) -> i32` pk, msg, ctx, sig -> 1 valid / 0 invalid
//! - `wipe()` zeroes seed, rnd, msg and the module's secret-key buffer.
//!
//! The wallet calls `wipe()` after every operation. Stack copies made inside fips204 are not
//! reachable from here; the module is instantiated per operation and dropped afterwards.
//!
//! Build: `cargo build --release --target wasm32-unknown-unknown` (rustc 1.88.0, macOS arm64) gives
//! 170,659 bytes, SHA-256 70a7129f695e162de7a26fb996bc29501c105e3669506d6ebadd6103de5a7818.
//! The wallet (mfcoin-wallet, branch pqc-wallet) pins that hash and refuses any other file.
#![no_std]

use fips204::{
    ml_dsa_65::{self, PublicKey, PK_LEN, SIG_LEN, SK_LEN},
    traits::{KeyGen, SerDes, Signer, Verifier},
};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

const MSG_MAX: usize = 4096;
const CTX_MAX: usize = 255;

static mut SEED: [u8; 32] = [0; 32];
static mut RND: [u8; 32] = [0; 32];
static mut MSG: [u8; MSG_MAX] = [0; MSG_MAX];
static mut CTX: [u8; CTX_MAX] = [0; CTX_MAX];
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
ptr!(ctx_ptr, CTX);
ptr!(pk_ptr, PK);
ptr!(sig_ptr, SIG);

unsafe fn zero(buf: *mut u8, len: usize) {
    for i in 0..len {
        core::ptr::write_volatile(buf.add(i), 0);
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

#[no_mangle]
pub unsafe extern "C" fn wipe() {
    zero(core::ptr::addr_of_mut!(SEED) as *mut u8, 32);
    zero(core::ptr::addr_of_mut!(RND) as *mut u8, 32);
    zero(core::ptr::addr_of_mut!(MSG) as *mut u8, MSG_MAX);
    zero(core::ptr::addr_of_mut!(SK) as *mut u8, SK_LEN);
}

#[no_mangle]
pub unsafe extern "C" fn keygen() {
    let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&*core::ptr::addr_of!(SEED));
    PK = pk.into_bytes();
    SK = sk.into_bytes();
    zero(core::ptr::addr_of_mut!(SK) as *mut u8, SK_LEN);
}

#[no_mangle]
pub unsafe extern "C" fn sign(msg_len: usize, ctx_len: usize) -> i32 {
    if msg_len > MSG_MAX || ctx_len > CTX_MAX {
        return 0;
    }
    let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&*core::ptr::addr_of!(SEED));
    PK = pk.into_bytes();
    let msg = &(&*core::ptr::addr_of!(MSG))[..msg_len];
    let ctx = &(&*core::ptr::addr_of!(CTX))[..ctx_len];
    let result = match sk.try_sign_with_seed(&*core::ptr::addr_of!(RND), msg, ctx) {
        Ok(sig) => {
            SIG = sig;
            1
        },
        Err(_) => 0,
    };
    // Copy the key out once more so the buffer, not only the stack value, is overwritten.
    SK = sk.into_bytes();
    zero(core::ptr::addr_of_mut!(SK) as *mut u8, SK_LEN);
    result
}

#[no_mangle]
pub unsafe extern "C" fn verify(msg_len: usize, ctx_len: usize) -> i32 {
    if msg_len > MSG_MAX || ctx_len > CTX_MAX {
        return 0;
    }
    let msg = &(&*core::ptr::addr_of!(MSG))[..msg_len];
    let ctx = &(&*core::ptr::addr_of!(CTX))[..ctx_len];
    let Ok(pk) = PublicKey::try_from_bytes(*core::ptr::addr_of!(PK)) else { return 0 };
    pk.verify(msg, &*core::ptr::addr_of!(SIG), ctx) as i32
}
