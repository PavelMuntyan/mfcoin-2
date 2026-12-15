//! ML-DSA-65 (fips204 0.5.1, the runtime's verifier) for the MFCoin wallet, roadmap stage 11.4.
//! No allocator, no bindings: JavaScript writes inputs into fixed buffers in linear memory, calls
//! an operation and reads the outputs.
//!
//! The key derivation of mfcoin-2 docs/PQC-KEYS-11.4.md runs inside the module:
//!   ξ_i = HKDF-SHA-256(IKM = E, salt = "mfcoin/pqc-keygen/v1", info = "ML-DSA-65" || u32_le(i), L = 32)
//!   (pk_i, sk_i) = ML-DSA-65.KeyGen_internal(ξ_i)
//! JavaScript passes the 32-byte BIP-39 entropy E and the index; ξ and the secret key never leave
//! the module.
//!
//! Buffers: `entropy` 32, `rnd` 32, `msg` 4096, `ctx` 255, `pk` 1952, `sig` 3309 bytes.
//! - `keygen(index)`                     E -> pk
//! - `sign(index, msg_len, ctx_len) -> i32` E, rnd, msg, ctx -> pk, sig; 1 ok / 0 error.
//!   Hedged signing: `rnd` must be fresh random bytes; an all-zero `rnd` is refused, and `rnd` is
//!   zeroed after every call.
//! - `verify(msg_len, ctx_len) -> i32`   pk, msg, ctx, sig -> 1 valid / 0 invalid
//! - `wipe()` zeroes entropy, rnd, msg and ξ. Every operation also wipes ξ before it returns.
//!   The secret key is never serialized: it stays in fips204's `PrivateKey`, which zeroizes on drop
//!   (audit 2026-12-15, PQC-11.2-M01).
//!
//! Stack copies made inside fips204, hkdf and sha2 are not reachable from here; the wallet uses a
//! fresh instance per operation and drops it afterwards.
//!
//! Build: `cargo build --release --locked --target wasm32-unknown-unknown` in the `rust:1.88.0-bookworm`
//! container (Linux x86_64). Two clean builds give the same file; the wallet pins its SHA-256, and
//! .github/workflows/pqc-wasm-wallet-repro.yml checks it. A macOS build of the same source differs,
//! because Cargo mixes the host triple into crate metadata.
#![no_std]

use fips204::{
    ml_dsa_65::{self, PublicKey, PK_LEN, SIG_LEN},
    traits::{KeyGen, SerDes, Signer, Verifier},
};
use hkdf::Hkdf;
use sha2::Sha256;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

const MSG_MAX: usize = 4096;
const CTX_MAX: usize = 255;
const SALT: &[u8] = b"mfcoin/pqc-keygen/v1";
const LABEL: &[u8] = b"ML-DSA-65";

static mut ENTROPY: [u8; 32] = [0; 32];
static mut XI: [u8; 32] = [0; 32];
static mut RND: [u8; 32] = [0; 32];
static mut MSG: [u8; MSG_MAX] = [0; MSG_MAX];
static mut CTX: [u8; CTX_MAX] = [0; CTX_MAX];
static mut PK: [u8; PK_LEN] = [0; PK_LEN];
static mut SIG: [u8; SIG_LEN] = [0; SIG_LEN];

macro_rules! ptr {
    ($name:ident, $buf:ident) => {
        #[no_mangle]
        pub extern "C" fn $name() -> *mut u8 {
            core::ptr::addr_of_mut!($buf) as *mut u8
        }
    };
}
ptr!(entropy_ptr, ENTROPY);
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

unsafe fn wipe_derived() {
    zero(core::ptr::addr_of_mut!(XI) as *mut u8, 32);
}

#[no_mangle]
pub unsafe extern "C" fn wipe() {
    zero(core::ptr::addr_of_mut!(ENTROPY) as *mut u8, 32);
    zero(core::ptr::addr_of_mut!(RND) as *mut u8, 32);
    zero(core::ptr::addr_of_mut!(MSG) as *mut u8, MSG_MAX);
    wipe_derived();
}

/// ξ_index from ENTROPY into XI. Returns false only if HKDF rejects the length (it cannot for 32).
unsafe fn derive(index: u32) -> bool {
    let mut info = [0u8; 13];
    info[..9].copy_from_slice(LABEL);
    info[9..].copy_from_slice(&index.to_le_bytes());
    let hk = Hkdf::<Sha256>::new(Some(SALT), &*core::ptr::addr_of!(ENTROPY));
    hk.expand(&info, &mut *core::ptr::addr_of_mut!(XI)).is_ok()
}

#[no_mangle]
pub unsafe extern "C" fn keygen(index: u32) -> i32 {
    if !derive(index) {
        return 0;
    }
    let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&*core::ptr::addr_of!(XI));
    PK = pk.into_bytes();
    drop(sk);
    wipe_derived();
    1
}

#[no_mangle]
pub unsafe extern "C" fn sign(index: u32, msg_len: usize, ctx_len: usize) -> i32 {
    // A fresh `rnd` is the caller's job; an all-zero buffer means it was never filled (PQC-11.2-L01).
    if msg_len > MSG_MAX || ctx_len > CTX_MAX || (*core::ptr::addr_of!(RND)).iter().all(|b| *b == 0) || !derive(index) {
        zero(core::ptr::addr_of_mut!(RND) as *mut u8, 32);
        wipe_derived();
        return 0;
    }
    let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(&*core::ptr::addr_of!(XI));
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
    drop(sk);
    zero(core::ptr::addr_of_mut!(RND) as *mut u8, 32);
    wipe_derived();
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
