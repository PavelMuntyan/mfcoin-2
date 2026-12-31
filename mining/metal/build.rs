//! Generates the Metal kernel: substitutes SHA-256 rounds 8..63, unrolled on scalar variables,
//! into `src/sha256.metal.in`. With a `W[16]` array and loops the Metal compiler keeps the
//! message schedule in thread memory and the GPU runs about 4x slower.

include!("src/sha256_k.rs");

const TEMPLATE: &str = "src/sha256.metal.in";
const MARKER: &str = "@ROUNDS@";

fn main() {
    println!("cargo:rerun-if-changed={TEMPLATE}");
    println!("cargo:rerun-if-changed=src/sha256_k.rs");

    let mut rounds = Vec::new();
    for (r, k) in K.iter().enumerate().skip(8) {
        // Instead of rotating a..h every round, rotate the variable names
        let names: Vec<String> = (0..8).map(|i| ((b'a' + ((i + 8 - r % 8) % 8) as u8) as char).to_string()).collect();
        if r >= 16 {
            rounds.push(format!(
                "        w{} += s0(w{}) + w{} + s1(w{});",
                r & 15,
                (r - 15) & 15,
                (r - 7) & 15,
                (r - 2) & 15
            ));
        }
        rounds.push(format!("        R({}, 0x{:08x}u, w{});", names.join(", "), k, r & 15));
    }

    let template = std::fs::read_to_string(TEMPLATE).expect("read kernel template");
    assert_eq!(template.matches(MARKER).count(), 1, "the template must contain exactly one {MARKER}");
    let kernel = template.replace(MARKER, &rounds.join("\n"));
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("sha256.metal");
    std::fs::write(out, kernel).expect("write generated kernel");
}
