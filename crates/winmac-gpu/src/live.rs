//! mac: what the settings menu (`winmac_hle::settings`) changes on the
//! native Metal backend while the title runs: who makes the pictures between,
//! the present filter and the frame-rate counter, each read once from the
//! environment by the bridge until now. Asked for from any thread; the
//! presenting thread gives what is asked to the bridge ahead of its next
//! present (tools/macos/metal-bridge.sh, entry 18, op 2), so the bridge
//! changes them between two presents and on the thread that presents.


use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// One of the bridge's options, by its number there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    /// Frame generation: 0 off, 1 MetalFX, 3 AMD Redstone (2 is the environment's). The answer is who does it: 4 is nobody,
    /// because Redstone was asked for and cannot run here.
    FrameGeneration = 0,
    /// The frame-rate counter: 0 off, 1 on.
    FrameCounter = 1,
    /// The present filter: 0 nearest, 1 linear, 2 MetalFX spatial, 4 cubic (3 is the environment's).
    PresentFilter = 2,
    /// Frame interpolation's mended motion vectors and real camera: 0 off, 1 on.
    FrameGenerationClean = 3,
    /// Anti-lag ([`crate::anti_lag`]): 0 off, 1 on.
    AntiLag = 4,
    /// Sharpness after the upscale, per cent (255 is the environment's).
    Sharpness = 5,
    /// What is dark lifted at the window: 0 off, 1 low, 2 medium, 3 high (255 is the environment's).
    ShadowDetail = 6,
    /// Faint colours made fuller at the window: 0 off, 1 low, 2 medium (255 is the environment's).
    Vibrance = 7,
    /// What lies between two of the window's 8-bit codes spread, not rounded: 0 off, 1 on (255 is the environment's).
    SmoothGradients = 8,
    /// AMD Redstone's two networks on the Neural Engine: 0 off, 1 on (255 is the environment's); answers 3 where it is not set up.
    RedstoneNeural = 9,
    /// The most pictures the screen gets for one of the title's with AMD Redstone, 2 to 4 (255 is the environment's).
    RedstonePictures = 10,
}

const OPTIONS: usize = 11;
/// Nothing asked, or nothing answered yet.
const NONE: u32 = u32::MAX;

/// What is asked and not yet given to the bridge.
static ASKED: [AtomicU32; OPTIONS] = [const { AtomicU32::new(NONE) }; OPTIONS];
/// The one thing a present reads while nothing is asked.
static PENDING: AtomicBool = AtomicBool::new(false);
/// What the bridge last answered: the value in the low byte, and 0x100
/// when this Mac has the option.
static ANSWERED: [AtomicU32; OPTIONS] = [const { AtomicU32::new(NONE) }; OPTIONS];

impl Live {
    /// The value that means "as the environment says" to the bridge.
    const fn environment(self) -> u32 {
        match self {
            Live::FrameGeneration | Live::FrameCounter | Live::FrameGenerationClean | Live::AntiLag => 2,
            Live::PresentFilter => 3,
            Live::Sharpness | Live::ShadowDetail | Live::Vibrance | Live::SmoothGradients | Live::RedstoneNeural | Live::RedstonePictures => {
                255
            }
        }
    }
}

/// Asks for `option` to be `value` from the next present on; `None`: as
/// the option's environment variable says (the launcher's choice).
pub fn ask(option: Live, value: Option<u32>) {
    ASKED[option as usize].store(value.unwrap_or(option.environment()), Ordering::Release);
    PENDING.store(true, Ordering::Release);
}

/// What the bridge last said `option` is, and whether this Mac has it;
/// `None` before the first present after something was asked of it.
pub fn state(option: Live) -> Option<(u32, bool)> {
    match ANSWERED[option as usize].load(Ordering::Acquire) {
        NONE => None,
        v => Some((v & 0xFF, v & 0x100 != 0)),
    }
}

/// The title's frame reset begins (no caller at present: a hook of the title's frame reset would call it): the
/// render targets it gives up from here on may be released once nothing
/// uses them (`WINMAC_METAL_TARGET_EVICT`, `crate::metal::texture`).
pub fn frame_reset_begins() {
    #[cfg(windows)]
    crate::metal::texture::frame_reset_begins();
}

/// Asked by the settings menu before a change that makes the title reset
/// its frame (a row marked "now, resets", the upscaler's mode): `Some` with
/// a line for the panel when the change is refused, the device having too
/// little memory left for the title's old and new render targets together
/// (`WINMAC_METAL_GOVERNOR=1`, `crate::metal::governor`). `None`: go on.
pub fn reset_refused() -> Option<String> {
    #[cfg(windows)]
    return crate::metal::governor::reset_refusal();
    #[cfg(not(windows))]
    None
}

/// Whether anything asked waits for the bridge.
pub(crate) fn pending() -> bool {
    PENDING.load(Ordering::Acquire)
}

/// What waits for the bridge: each option's number and the value asked.
pub(crate) fn take() -> Vec<(u64, u64)> {
    PENDING.store(false, Ordering::Release);
    (0..OPTIONS)
        .filter_map(|i| match ASKED[i].swap(NONE, Ordering::AcqRel) {
            NONE => None,
            v => Some((i as u64, u64::from(v))),
        })
        .collect()
}

/// The bridge's answer for option `slot`.
pub(crate) fn answered(slot: u64, value: u64, ok: bool) {
    if let Some(a) = ANSWERED.get(slot as usize) {
        a.store((value as u32 & 0xFF) | if ok { 0x100 } else { 0 }, Ordering::Release);
    }
    if slot == Live::AntiLag as u64 && ok {
        crate::anti_lag::turned(value != 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_taken_once_and_default_is_the_environments_value() {
        // One test owns the statics.
        assert!(!pending());
        ask(Live::FrameGeneration, Some(1));
        ask(Live::PresentFilter, None);
        ask(Live::FrameGeneration, Some(0));
        assert!(pending());
        assert_eq!(take(), vec![(0, 0), (2, 3)]);
        assert!(!pending());
        assert!(take().is_empty());
        assert_eq!(state(Live::FrameGeneration), None);
        answered(0, 1, true);
        answered(2, 1, false);
        answered(OPTIONS as u64, 1, true);
        assert_eq!(state(Live::FrameGeneration), Some((1, true)));
        assert_eq!(state(Live::PresentFilter), Some((1, false)));
        assert_eq!(state(Live::FrameCounter), None);
    }
}
