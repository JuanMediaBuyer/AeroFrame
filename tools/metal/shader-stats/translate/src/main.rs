//! Translates title programs as a session with `profiles/m5-air-16gb.txt` does, root signature and all, so that
//! `../convert` makes of each the library the title's own cache holds; or with one thing changed, for `trace-ab.py`.
//!
//!     cargo run --release --target-dir <outside the checkout> -- <folder> [name=value ...] <container.cdxil> ...
//!
//! Names: `clean` (31, or 95 as the profile has it), and 0 or 1 for the rest below. Of a program that the title
//! translates with settings of its own (`shader_cache.rs`, `host_shader_with`) this makes the plain one.

#[allow(dead_code)]
#[path = "../../../../../crates/winmac-gpu/src/pipeline/layout.rs"]
mod layout;

use winmac_shader::emit::root::{Visibility, with_root_signature};
use winmac_shader::emit::{Options, translate_with};

/// What the profile gives; the marks of written pages stay on, those of read ones too.
fn played() -> Options {
    Options {
        view_marks: false,
        atomic_locks: true,
        bias_as_gradients: true,
        host_wave32: true,
        narrow_waves: true,
        halves_local: true,
        halves_shared_lds: true,
        early_depth: true,
        atomic_lock_helpers: true,
        atomic_lock_keys: true,
        halves_exchange: true,
        halves_walk: true,
        wide_loads: true,
        native_f16_rne: true,
        native_f16: true,
        f16_lean: true,
        quad_swap: true,
        lds_rounds: true,
        descriptor_as_data: true,
        halves_whole_wave: true,
        shader_clean: 95,
        fast_math: true,
        halves_exec_ballot: true,
        fast_flush: true,
        short_minmax: true,
        ..Default::default()
    }
}

fn set(o: &mut Options, name: &str, value: u32) -> bool {
    let on = value != 0;
    match name {
        "clean" => o.shader_clean = value,
        "native_f16" => (o.native_f16, o.native_f16_rne) = (on, on),
        "f16_lean" => o.f16_lean = on,
        "fast_math" => o.fast_math = on,
        "fast_flush" => o.fast_flush = on,
        "short_minmax" => o.short_minmax = on,
        "fast_minmax" => o.fast_minmax = on,
        "fast_legacy_mul" => o.fast_legacy_mul = on,
        "dxil_fast_math" => o.dxil_fast_math = on,
        "wide_loads" => o.wide_loads = on,
        "quad_swap" => o.quad_swap = on,
        "halves_across" => o.halves_across = on,
        "halves_uniform_strict" => o.halves_uniform_strict = on,
        "typed_gap" => o.typed_gap = on,
        _ => return false,
    }
    true
}

fn main() {
    // SAFETY: before anything else runs. The translator asks for the backend once (`Mac::native_metal`).
    unsafe { std::env::set_var("WINMAC_GPU", "metal") };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (settings, files): (Vec<&String>, Vec<&String>) = args.iter().skip(1).partition(|a| a.contains('=') && !a.contains('/'));
    let Some(out) = args.first().filter(|_| !files.is_empty()) else {
        eprintln!("usage: translate <folder> [name=value ...] <container> ...");
        std::process::exit(2);
    };
    let mut options = played();
    for s in settings {
        let known = s.split_once('=').is_some_and(|(n, v)| v.parse().is_ok_and(|v| set(&mut options, n, v)));
        if !known {
            eprintln!("{s}: no such setting");
            std::process::exit(2);
        }
    }
    let mut refused = 0;
    for file in files {
        let name = std::path::Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let made = std::fs::read(file).map_err(|e| e.to_string()).and_then(|bytes| {
            let host = translate_with(&bytes, options).map_err(|e| format!("{e:?}"))?;
            let seen = match format!("{:?}", host.stage).as_str() {
                "Vs" => Visibility::Vertex,
                "Ms" => Visibility::Mesh,
                "Ps" => Visibility::Pixel,
                _ => Visibility::All,
            };
            let l = layout::layout(&[(&host, seen)], seen == Visibility::All, true);
            let whole = with_root_signature(&host.dxil, &l.root.for_stage(seen).serialize()).map_err(|e| e.to_string())?;
            std::fs::write(format!("{out}/{name}.dxil"), whole).map_err(|e| e.to_string())
        });
        if let Err(why) = made {
            eprintln!("{name}: {why}");
            refused += 1;
        }
    }
    std::process::exit(i32::from(refused != 0));
}
