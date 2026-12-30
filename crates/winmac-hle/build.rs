//! Assembles the x86-64 routines of this crate for an ARM64EC program (`crates/winmac-loader/x64.rs`).

include!("../winmac-loader/x64.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../winmac-loader/x64.rs");
    x64_routines(&["sleep", "waits"]);
}
