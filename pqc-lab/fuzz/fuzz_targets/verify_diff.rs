//! Arbitrary public key, signature, message and context: every implementation must give the same
//! verdict and none may panic. Layout: [param, ctx_len, pk(fixed), sig(fixed), ctx, msg...];
//! short inputs are zero-padded so the fixed-size decoders are always reached.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pqc_lab::{implementations, Param};

fuzz_target!(|data: &[u8]| {
    if data.len() < 2 {
        return;
    }
    let p = [Param::P44, Param::P65, Param::P87][data[0] as usize % 3];
    let (pk_len, sig_len) = match p {
        Param::P44 => (1312, 2420),
        Param::P65 => (1952, 3309),
        Param::P87 => (2592, 4627),
    };
    let ctx_len = data[1] as usize;
    let mut rest = data[2..].to_vec();
    if rest.len() < pk_len + sig_len + ctx_len {
        rest.resize(pk_len + sig_len + ctx_len, 0);
    }
    let (pk, rest) = rest.split_at(pk_len);
    let (sig, rest) = rest.split_at(sig_len);
    let (ctx, msg) = rest.split_at(ctx_len);
    let verdicts: Vec<_> = implementations().iter().map(|i| (i.name(), i.verify(p, pk, msg, ctx, sig))).collect();
    let first = verdicts[0].1;
    assert!(verdicts.iter().all(|(_, v)| *v == first), "divergence {:?}", verdicts);
});
