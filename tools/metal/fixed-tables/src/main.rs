//! The list `WINMAC_METAL_BARRIER_TABLES` names: the compute programs that take each table descriptor from a place their
//! metadata lists. A program that indexes a table by a value it computes lists the first of a range alone, and nothing at
//! run time says so: `metal/order.rs` takes a program that is not in the list to touch any memory.
//!
//!     cargo run --release --manifest-path tools/metal/fixed-tables/Cargo.toml -- <folder of shader containers> > list.txt
//!
//! One line a program, the first 16 hex digits of its container's name (its BLAKE3 hash). About 35 ms a program, on four
//! threads. What cannot be analysed is left out.
use std::sync::atomic::{AtomicUsize, Ordering};
use winmac_shader::native::{HwStage, RootType};
use winmac_shader::resource::Source;
use winmac_shader::{Container, FourCC};

/// `None`: no compute program, or one that cannot be analysed.
fn fixed_tables(container: &[u8]) -> Option<bool> {
    let c = Container::parse(container).ok()?;
    let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?;
    let native = winmac_shader::native::native_programs(part.data).ok()?.into_iter().find(|p| p.stage == HwStage::Cs)?;
    let (p, st) = winmac_shader::range::build(&native.patched_code(), native.wave64, native.vgprs).ok()?;
    let res = winmac_shader::resource::track(&p, &native.layout, native.stage, st.as_ref().ok()).ok()?;
    let at: std::collections::HashMap<_, _> = res.scalar.iter().copied().collect();
    Some(res.descriptors.iter().flat_map(|d| d.source.leaves()).all(|s| match s {
        Source::Loaded { load, .. } | Source::Fetched { load, .. } => at.get(load).is_some_and(|a| match native.layout.get(a.param).map(|p| (p.root, p.slot)) {
            Some((RootType::Table, slot)) => a.dynamic.is_none() && !res.waterfall.loads.contains(load) && native.used.iter().any(|u| u.root == RootType::Table && u.slot == slot && u.table_offset_dwords.wrapping_mul(4) == a.offset),
            Some(_) => true,
            None => false,
        }),
        _ => true,
    }))
}

fn main() {
    let folder = std::env::args().nth(1).expect("usage: fixed-tables <folder of shader containers>");
    let mut files: Vec<_> = std::fs::read_dir(folder).expect("the folder").map(|e| e.expect("an entry").path()).collect();
    files.sort();
    let (next, other) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let mut names: Vec<String> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut names = Vec::new();
                    while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let Ok(bytes) = std::fs::read(path) else { continue };
                        match fixed_tables(&bytes) {
                            Some(true) => names.push(path.file_stem().unwrap_or_default().to_string_lossy().chars().take(16).collect()),
                            Some(false) => _ = other.fetch_add(1, Ordering::Relaxed),
                            None => {}
                        }
                    }
                    names
                })
            })
            .collect();
        threads.into_iter().flat_map(|t| t.join().expect("a thread")).collect()
    });
    names.sort();
    names.iter().for_each(|n| println!("{n}"));
    eprintln!("{} compute programs with fixed tables, {} that index one", names.len(), other.load(Ordering::Relaxed));
}
