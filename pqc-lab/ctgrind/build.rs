fn main() {
    // Needs valgrind's headers (`apt install valgrind`); the client requests are no-ops when the
    // program runs outside valgrind.
    cc::Build::new().file("src/shim.c").compile("ctshim");
    println!("cargo:rerun-if-changed=src/shim.c");
}
