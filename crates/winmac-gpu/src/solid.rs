//! mac: no discard of our own in a pixel program that never discards on the console (`WINMAC_SHADER_SOLID`).
//!
//! A lane that a loop's iteration limit stops leaves its program through a block of ours, and in a pixel program that block
//! discards. A discard anywhere in a program, run or not, takes its draws out of an Apple GPU's hidden-surface removal:
//! pixels that later draws cover are shaded all the same. With the switch such a lane writes zeros instead
//! (`winmac_shader::emit::clean::SOLID`), where `DB_SHADER_CONTROL.KILL_ENABLE` says the console lets the program discard
//! nothing. What every other lane writes is the same, bit for bit.
//!
//! In a file of its own for the reason `own_atomics.rs` gives: only the programs this is for get another key in the shader
//! cache, so only they are translated again.

use std::sync::OnceLock;
use winmac_shader::emit::Options;

/// `run`, or this run's settings, without our discard where `container` is a program this is for; else `run` as it is.
pub(crate) fn options(container: &[u8], run: Option<Options>) -> Option<Options> {
    if !on() || !has_only_our_discard(container) {
        return run;
    }
    let mut options = run.unwrap_or_else(crate::shader_cache::runtime_options);
    options.shader_clean |= winmac_shader::emit::clean::SOLID;
    Some(options)
}

/// What the offline pass is good for: `key`, the run's settings, and this rule where it is on.
pub(crate) fn warmup_key(key: &'static [u8; 32]) -> &'static [u8; 32] {
    static OWN: OnceLock<[u8; 32]> = OnceLock::new();
    if !on() {
        return key;
    }
    OWN.get_or_init(|| *blake3::Hasher::new().update(key).update(b"no discard of our own").finalize().as_bytes())
}

/// `WINMAC_SHADER_SOLID=1` (0 unless set), with the native Metal backend and the clean-up passes, whose mask carries it.
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::metal::on()
            && crate::mac_switches::shader_clean() != 0
            && std::env::var("WINMAC_SHADER_SOLID").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("WINMAC_SHADER_SOLID=1: pixel programs that never discard on the console have no discard of ours");
        }
        on
    })
}

/// Whether a container is a pixel program that the console lets discard nothing and that has a loop, so that its
/// translation has a loop limit to leave through. Every loop has a jump back; a jump through a register counts as one.
fn has_only_our_discard(container: &[u8]) -> bool {
    use winmac_shader::native::StageIo;
    use winmac_shader::{Container, FourCC, HwStage};
    const KILL_ENABLE: u32 = 1 << 6;
    let Ok(c) = Container::parse(container) else { return false };
    let Some(part) = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)) else { return false };
    winmac_shader::native_programs(part.data).unwrap_or_default().iter().any(|p| {
        matches!(p.stage, HwStage::Ps)
            && matches!(p.io, StageIo::Ps { db_shader_control, .. } if db_shader_control & KILL_ENABLE == 0)
            && winmac_shader::gfx10::decode(&p.code).is_ok_and(|all| jumps_back(all.iter().filter_map(|i| Some((i.name()?, i.words[0])))))
    })
}

/// Whether one of the instructions (name, first word) is a jump to itself or before.
fn jumps_back<'a>(mut code: impl Iterator<Item = (&'a str, u32)>) -> bool {
    code.any(|(name, word)| match name {
        "s_setpc_b64" => true,
        // In dwords from the next instruction.
        "s_branch" => (word as u16 as i16) < 0,
        _ => name.starts_with("s_cbranch_") && (word as u16 as i16) < 0,
    })
}

#[cfg(test)]
mod solid_tests {
    use super::*;

    #[test]
    fn a_loop_is_a_jump_back() {
        assert!(jumps_back([("s_mov_b32", 0xFFFF), ("s_branch", 0xBF82_FFFE)].into_iter()));
        assert!(jumps_back([("s_cbranch_scc1", 0xBF85_FFFF)].into_iter()));
        assert!(jumps_back([("s_setpc_b64", 0)].into_iter()));
        assert!(!jumps_back([("s_branch", 0xBF82_0002), ("s_cbranch_execz", 0xBF88_0010), ("v_mov_b32", 0xFFFF)].into_iter()));
    }

    #[test]
    fn what_is_no_container_keeps_its_options() {
        assert!(!has_only_our_discard(&[]) && !has_only_our_discard(&[0; 64]));
        assert!(options(&[0; 64], None).is_none());
    }

    /// By hand: `CAPTURE_SCAN_DIR=<a folder of containers> CAPTURE_SCAN_OUT=<file>` lists the programs this is for. No game
    /// data here.
    #[test]
    #[ignore = "needs a folder of containers"]
    fn list_programs_with_only_our_discard() {
        let (Ok(dir), Ok(out)) = (std::env::var("CAPTURE_SCAN_DIR"), std::env::var("CAPTURE_SCAN_OUT")) else { return };
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| has_only_our_discard(&std::fs::read(p).unwrap()))
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        std::fs::write(out, names.join("\n") + "\n").unwrap();
    }
}
