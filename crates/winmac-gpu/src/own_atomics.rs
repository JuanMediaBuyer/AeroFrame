//! mac: the GPU's own 64-bit image atomics instead of lock loops, for the programs Metal can run them in
//! (`WINMAC_ATOMIC_NATIVE`).
//!
//! In a file of its own on purpose: the text of `shader_cache.rs` and every source of `winmac-shader` are in the key of the
//! shader cache, so one line more in either has all 19,000 programs translated again. The rule only picks other
//! [`Options`] for the programs it is for, which have a key of their own already.
//!
//! One program of the title's with such atomics stays on the locks: `PS_Weather_Particle_Prepass` asks for the old value,
//! which Metal does not give for 64-bit texels. A lock keeps out other locks, not the GPU's own atomics: where rain or snow
//! and foliage are drawn over one pixel at the same moment, that program can write over a nearer key that came between its
//! reading and its writing. The harm is one wrong pixel for one frame; none of the sessions looked at made its pipeline.

use std::sync::OnceLock;
use winmac_shader::emit::Options;

/// The options for a program that takes the GPU's own atomics; `None`: this run's.
pub(crate) fn options(container: &[u8]) -> Option<Options> {
    if !native_atomics() || !own_atomics64(container) {
        return None;
    }
    let run = crate::shader_cache::runtime_options();
    run.atomic_locks.then(|| Options {
        atomic_locks: false,
        atomic_lock_rounds: false,
        atomic_umax: false,
        atomic_lock_helpers: false,
        atomic_lock_keys: false,
        ..run
    })
}

/// A container's translation as the game will ask for it: for the offline shader pass.
pub fn host_shader(container: &[u8]) -> (Result<winmac_shader::emit::HostShader, String>, bool) {
    match crate::solid::options(container, options(container)) {
        Some(options) => crate::shader_cache::host_shader_with(container, options),
        None => crate::shader_cache::host_shader(container),
    }
}

/// What the offline pass is good for: `key`, the run's settings, and this rule where it is on.
pub(crate) fn warmup_key(key: &'static [u8; 32]) -> &'static [u8; 32] {
    static OWN: OnceLock<[u8; 32]> = OnceLock::new();
    if !native_atomics() {
        return key;
    }
    OWN.get_or_init(|| *blake3::Hasher::new().update(key).update(b"own 64-bit atomics").finalize().as_bytes())
}

/// `WINMAC_ATOMIC_NATIVE=1` (0 unless set, the native Metal backend, Apple family 9 or newer): a program whose 64-bit image
/// atomics are all ones Metal has ([`own_atomics64`]) uses the GPU's, not locks. The locks are for D3DMetal, whose own
/// leave the texels untouched; Apple's converter makes them for a texture with atomic usage, which the title's
/// `R32G32_UINT` writable textures are made with (`crate::metal::texture`). Checked on an Apple family 10 (M5) with no Wine
/// (`tools/metal/atomics64`): every texel right in compute and pixel programs, 3 to 6 times quicker than the locks where
/// lanes meet on texels. Only these programs are translated again: 485 alpha prepasses and the hair's 2.
fn native_atomics() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::metal::on() && std::env::var("WINMAC_ATOMIC_NATIVE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("WINMAC_ATOMIC_NATIVE=1: 64-bit image minima and maxima are the GPU's own atomics, not locks");
        }
        on
    })
}

/// Whether a console container's 64-bit image atomics can all be the GPU's own on Metal: it has at least one, and each is
/// an unsigned minimum or maximum that asks for no old value, which is all Metal has for 64-bit texels. A 64-bit one names
/// two dwords of data (four for a compare-exchange).
fn own_atomics64(container: &[u8]) -> bool {
    use winmac_shader::gfx10::{Fields, decode};
    use winmac_shader::{Container, FourCC};
    let Ok(c) = Container::parse(container) else { return false };
    let Some(part) = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)) else { return false };
    let mut any = false;
    for p in winmac_shader::native_programs(part.data).unwrap_or_default() {
        // MIMG's six bits, before the whole decoding: few programs have an image atomic at all.
        let mut words = p.code.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        if !words.any(|w| w >> 26 == 0x3C && (0x0F..=0x1C).contains(&(w >> 18 & 0x7F))) {
            continue;
        }
        let Ok(all) = decode(&p.code) else { return false };
        for i in &all {
            let Some(name) = i.name().filter(|n| n.starts_with("image_atomic_")) else { continue };
            let Fields::Image { dmask, cache, .. } = i.fields(p.wave64) else { return false };
            if dmask != if name == "image_atomic_cmpswap" { 15 } else { 3 } {
                continue;
            }
            if cache.glc || !matches!(name, "image_atomic_umax" | "image_atomic_umin") {
                return false;
            }
            any = true;
        }
    }
    any
}

#[cfg(test)]
mod own_atomics_tests {
    /// By hand: `CAPTURE_SCAN_DIR=<a folder of containers> CAPTURE_SCAN_OUT=<file>` lists the programs that take the GPU's
    /// own 64-bit atomics. No game data here.
    #[test]
    #[ignore = "needs a folder of containers"]
    fn list_own_atomics64() {
        let (Ok(dir), Ok(out)) = (std::env::var("CAPTURE_SCAN_DIR"), std::env::var("CAPTURE_SCAN_OUT")) else { return };
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| super::own_atomics64(&std::fs::read(p).unwrap()))
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        std::fs::write(out, names.join("\n") + "\n").unwrap();
    }

    #[test]
    fn what_is_no_container_has_none() {
        assert!(!super::own_atomics64(&[]) && !super::own_atomics64(&[0; 64]));
    }
}
