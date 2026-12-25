//! Compiles `src/older.c` for a Linux program on glibc, and nothing else.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=src/older.c");
    let target = |name| env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "linux" || target("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }
    cc::Build::new()
        .file("src/older.c")
        // The compiler would see `hypot` in its own body as a call it knows.
        .flag("-fno-builtin")
        .cargo_metadata(false)
        .compile("older_glibc");
    println!("cargo:rustc-link-search=native={}", target("OUT_DIR"));
    // Whole: the calls to these functions come from libraries that the linker
    // reads later, and until then nothing would seem to need them.
    println!("cargo:rustc-link-lib=static:+whole-archive=older_glibc");
    println!("cargo:rustc-link-lib=m");
}
