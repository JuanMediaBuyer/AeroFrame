//! Assembles the x86-64 routines of this crate for an ARM64EC program (`x64.rs`).

include!("x64.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=x64.rs");
    x64_routines(&["after", "replay", "replay_test"]);
}
