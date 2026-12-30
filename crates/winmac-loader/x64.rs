// Included by the build scripts of the crates that have x86-64 routines the title's code enters
// (`include!`: a crate of its own would be one more package in Cargo.lock).
//
// Such a routine is a text in `src/x64/<name>.s`, in Intel syntax with `{name}` where it names something of Rust's.
// For x86-64 it is `global_asm!(include_str!("x64/<name>.s"), name = sym name, ...)` and nothing is done here. For
// ARM64EC, whose own code is ARM64, the same text is assembled as x86-64 into the program: an ARM64EC image holds
// both, and the system's translator runs these routines as it runs the title. What the text names is then reached
// through a symbol of the same name with `winmac_x64_` before it:
//
//   call {f}, jmp {f}    through a pointer, `#[no_mangle] static winmac_x64_f: extern "C" fn(..) = f`
//   [rip + {data}]       the variable itself, `#[export_name = "winmac_x64_data"] static ...`
//
// and the address of each `.globl` routine is in the variable `<routine>_at`: the name of a routine means, in ARM64
// code, a way to call it.

/// Assembles `src/x64/<name>.s` for each name when the program is built for ARM64EC.
#[allow(dead_code)]
fn x64_routines(names: &[&str]) {
    use std::path::PathBuf;
    use std::process::Command;
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let manifest = env("CARGO_MANIFEST_DIR").expect("Cargo sets CARGO_MANIFEST_DIR");
    for name in names {
        println!("cargo:rerun-if-changed=src/x64/{name}.s");
    }
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("arm64ec") {
        return;
    }
    println!("cargo:rerun-if-env-changed=WINMAC_LLVM_MINGW");
    let tools = env("WINMAC_LLVM_MINGW").unwrap_or_else(|| manifest.join("../../target/llvm-mingw")).join("bin");
    let out = env("OUT_DIR").expect("Cargo sets OUT_DIR");
    let run = |tool: &str, args: &[&std::ffi::OsStr]| {
        let done = Command::new(tools.join(tool)).args(args).output().unwrap_or_else(|e| {
            panic!("{}: {e}: tools/macos/setup-arm64.sh installs it", tools.join(tool).display())
        });
        assert!(done.status.success(), "{tool}: {}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    };
    let library = format!("winmac_x64_{}", std::env::var("CARGO_PKG_NAME").expect("Cargo sets CARGO_PKG_NAME").replace('-', "_"));
    let archive = out.join(format!("{library}.lib"));
    let _ = std::fs::remove_file(&archive);
    let mut args: Vec<std::ffi::OsString> = vec!["rcs".into(), archive.clone().into()];
    for name in names {
        let text = std::fs::read_to_string(manifest.join(format!("src/x64/{name}.s"))).unwrap_or_else(|e| panic!("src/x64/{name}.s: {e}"));
        let (source, object) = (out.join(format!("{name}.s")), out.join(format!("{name}.o")));
        std::fs::write(&source, for_arm64ec(&text)).expect("write to OUT_DIR");
        run("clang", &["--target=x86_64-w64-mingw32".as_ref(), "-c".as_ref(), source.as_ref(), "-o".as_ref(), object.as_ref()]);
        args.push(object.into());
    }
    run("arm64ec-w64-mingw32-ar", &args.iter().map(|a| a.as_os_str()).collect::<Vec<_>>());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static={library}");
}

/// The text of `src/x64/<name>.s` as the ARM64EC program has it.
#[allow(dead_code)]
fn for_arm64ec(text: &str) -> String {
    let mut out = String::from("    .intel_syntax noprefix\n    .text\n");
    let mut routines = Vec::new();
    for line in text.lines() {
        // Comments of ours are lines of their own.
        let code = line.trim();
        if code.starts_with("//") {
            continue;
        }
        if let Some(name) = code.strip_prefix(".globl ") {
            routines.push(name.trim().to_owned());
        }
        let branch = ["call {", "jmp {"].iter().find(|b| code.starts_with(**b));
        let line = match branch {
            Some(branch) => {
                let name = code[branch.len()..].trim_end_matches('}');
                format!("    {} qword ptr [rip + winmac_x64_{name}]", &branch[..branch.len() - 2])
            }
            None => line.replace('{', "winmac_x64_").replace('}', ""),
        };
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("    .section .rdata,\"dr\"\n    .p2align 3\n");
    for name in routines {
        out.push_str(&format!("    .globl {name}_at\n{name}_at:\n    .quad {name}\n"));
    }
    out
}
