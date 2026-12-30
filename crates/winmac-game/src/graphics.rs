//! Opt-in graphics tuning for 16 GB Macs, ported from the WinMac-16GB fork
//! (github.com/Dhwaj1108/WinMac-16GB, commit 3e379f9): what the switches
//! write and compute; `apps/winmac/src/hooks.rs` places the hooks. Unset,
//! nothing changes.
//!
//! - `WINMAC_GRAPHICS_PRESET=inspect|cap|shadows|low|ultralow` (`lowest` is
//!   `ultralow`): fields of the title's `0x6F8`-byte settings block written
//!   each time `frame_settings_mgr_apply` commits it ([`apply_preset_to_block`]).
//!   `inspect` writes nothing and logs the block's first values; `cap` holds
//!   the title's frame rate at 30 and turns motion blur off; `shadows` adds
//!   the shadow reductions; `low` adds global illumination, reflections,
//!   volumetrics, water, trees, particles and detail distances; `ultralow`
//!   shortens grass and detail distances further.
//! - `WINMAC_OUTPUT_SIZE=<w>x<h>`: the UI memory pool sized for that output
//!   ([`ui_pool_bytes_for`]; 72 MiB at 1280x720 against the Series S's 82)
//!   and, with a preset, the output fields of the settings block. Only where
//!   `WINMAC_OUTPUT` made the title's output that very size: a pool sized
//!   for 720p under a 1080p output would be too small for its UI targets.
//! - `WINMAC_RENDER_SCALE=<0.25..1.0>`: the internal render size as a part
//!   of the output, through the render-size detour `WINMAC_UPSCALER_MODE`
//!   uses (one detour, the scale winning over the mode). Never larger than the
//!   title's own render size (its targets are made for that), and never under
//!   [`RENDER_PERCENT_LEAST`]: MetalFX temporal upscales by 3 at most.
//!
//! - `WINMAC_MOTION_BLUR=0` (or `off`, `false`, `no`): the title's motion blur
//!   setting alone turned off in the settings block, with no preset and no
//!   other field touched ([`apply_motion_blur_off`]; the `cap` preset's field).
//!
//! The offsets are those of the supported build, as the fork read them; the
//! hooks check that build's hash before anything is written.

/// Size of the title's settings block that `frame_settings_mgr_apply` commits.
pub const SETTINGS_BLOCK_LEN: usize = 0x6F8;

/// Offsets of `video.resolutionFullscreen` and of the legacy 4K UI layout in the settings block.
pub const OUTPUT_WIDTH_OFFSET: usize = 0x654;
pub const OUTPUT_HEIGHT_OFFSET: usize = 0x658;
pub const LEGACY_UI_FLAG_OFFSET: usize = 0x638;
pub const LEGACY_UI_WIDTH_OFFSET: usize = 0x63C;
pub const LEGACY_UI_HEIGHT_OFFSET: usize = 0x640;

/// The UI memory pool's size, a `mov` immediate in the title's code, and the stock bytes there.
pub const UI_POOL_SERIES_S_RVA: u32 = 0x0247_AD45;
pub const UI_POOL_SERIES_S_STOCK: [u8; 5] = [0xB8, 0x00, 0x00, 0x20, 0x05];
pub const UI_POOL_SERIES_X_RVA: u32 = 0x0247_AD4A;
pub const UI_POOL_SERIES_X_STOCK: [u8; 5] = [0xB9, 0x00, 0x00, 0x00, 0x04];

/// The least render scale applied, in percent of the output: MetalFX temporal
/// upscales by 3 at most (`tools/macos/metal-bridge.sh`, `mfx_descriptor`).
pub const RENDER_PERCENT_LEAST: i32 = 34;

/// A named preset of `WINMAC_GRAPHICS_PRESET`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsPreset {
    Inspect,
    Cap,
    Shadows,
    Low,
    UltraLow,
}

impl GraphicsPreset {
    /// `inspect`, `cap`, `shadows`, `low`, `ultralow` or `lowest`, any case; `None` for anything else.
    pub fn parse(raw: Option<&str>) -> Option<Self> {
        let value = raw?.trim().to_ascii_lowercase();
        match value.as_str() {
            "inspect" => Some(Self::Inspect),
            "cap" => Some(Self::Cap),
            "shadows" => Some(Self::Shadows),
            "low" => Some(Self::Low),
            "ultralow" | "lowest" => Some(Self::UltraLow),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::Cap => "cap",
            Self::Shadows => "shadows",
            Self::Low => "low",
            Self::UltraLow => "ultralow",
        }
    }
}

/// A field's value in the settings block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PresetValue {
    I32(i32),
    U32(u32),
    F32(f32),
    Bool(bool),
}

impl PresetValue {
    const fn width(self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::I32(_) | Self::U32(_) | Self::F32(_) => 4,
        }
    }
}

/// One field a preset writes.
#[derive(Debug, Clone, Copy)]
pub struct SettingOverride {
    pub name: &'static str,
    pub offset: usize,
    pub value: PresetValue,
}

const fn field(name: &'static str, offset: usize, value: PresetValue) -> SettingOverride {
    SettingOverride { name, offset, value }
}

use PresetValue::{Bool, F32, I32, U32};

/// `cap`: the title's frame rate held at 30, motion blur off.
pub const CAP_PRESET_OVERRIDES: &[SettingOverride] = &[field("frame_rate", 0x660, U32(30)), field("motion_blur", 0x56C, Bool(false))];

/// `shadows`: shadow maps, ray-traced and screen-space shadows off or lowest.
pub const SHADOW_PRESET_OVERRIDES: &[SettingOverride] = &[
    field("dir_shadows", 0x4a0, I32(0)),
    field("local_shadows", 0x4b8, I32(0)),
    field("dir_ss_shadows", 0x50c, F32(0.0)),
    field("rt_directional_shadows", 0x588, I32(0)),
    field("rt_local_shadows", 0x58c, I32(0)),
    field("rt_lod_light_shadows", 0x590, Bool(false)),
    field("rt_dynamic_shadows", 0x591, Bool(false)),
    field("shadow_alpha", 0x59c, I32(0)),
    field("shadow_soft_shadows", 0x5ac, I32(0)),
    field("shadow_grass_shadows", 0x5a4, I32(0)),
    field("shadow_long_shadows", 0x5a8, Bool(false)),
    field("shadow_particle_shadows", 0x5a9, Bool(false)),
    field("height_shadows", 0x614, F32(0.0)),
];

/// `low`: global illumination, reflections, volumetrics, water, screen-space occlusion and geometry lowest.
/// As in the fork, fields it found boot-sensitive (structure builder quality, variable rate shading,
/// desired_fps, map_msaa, transfer queues) and skin and people textures keep the Series S's values.
pub const LIGHTING_LOW_OVERRIDES: &[SettingOverride] = &[
    field("gi", 0x4a8, I32(0)),
    field("lighting_quality", 0x4b4, I32(0)),
    field("mirror_quality", 0x4bc, I32(0)),
    field("reflections", 0x4c4, I32(0)),
    field("volumetrics", 0x4d8, I32(0)),
    field("water_quality", 0x4dc, I32(0)),
    field("alpha_transmission", 0x4f4, I32(0)),
    field("decal_quality", 0x500, I32(0)),
    field("deepsurface_quality", 0x508, I32(0)),
    field("hair_gpu_memory_budget", 0x51c, I32(0)),
    field("hair_simulation_quality", 0x520, I32(0)),
    field("texture_distance_all", 0x528, F32(1.0)),
    field("texture_streaming_quality", 0x564, I32(0)),
    field("vol_lighting", 0x5e0, I32(0)),
    field("vol_unclamped", 0x5e8, Bool(false)),
    field("sharpen", 0x5b4, F32(0.75)),
    field("ssro_samples", 0x5b8, I32(1)),
    field("tree_quality", 0x5c8, I32(0)),
    field("tree_tessellation_enabled", 0x5cc, Bool(false)),
    field("imposter_quality", 0x5d0, I32(0)),
    field("vehicle_hd_count", 0x5dc, I32(0)),
    field("water_reflection_res_x", 0x5f0, I32(256)),
    field("water_reflection_res_y", 0x5f4, I32(128)),
    field("water_ssr", 0x5f8, Bool(false)),
    field("water_lighting", 0x5ec, I32(0)),
    field("water_sim", 0x604, I32(0)),
    field("water_wave_sim", 0x608, I32(0)),
    field("water_tess", 0x60c, I32(0)),
    field("timecycle_quality", 0x61c, I32(0)),
    field("tessellation", 0x4d0, I32(0)),
    field("pom", 0x584, I32(0)),
    field("particles", 0x4c0, I32(0)),
    field("grass_lod", 0x518, F32(0.5)),
    field("detail_dist", 0x524, F32(0.75)),
];

/// `ultralow`: shorter grass and detail distances, small objects culled sooner.
pub const ULTRALOW_EXTRA_OVERRIDES: &[SettingOverride] =
    &[field("grass_lod", 0x518, F32(0.25)), field("detail_dist", 0x524, F32(0.5)), field("small_cull", 0x55c, F32(2.0))];

fn lists_for(preset: GraphicsPreset) -> &'static [&'static [SettingOverride]] {
    match preset {
        GraphicsPreset::Inspect => &[],
        GraphicsPreset::Cap => &[CAP_PRESET_OVERRIDES],
        GraphicsPreset::Shadows => &[CAP_PRESET_OVERRIDES, SHADOW_PRESET_OVERRIDES],
        GraphicsPreset::Low => &[CAP_PRESET_OVERRIDES, SHADOW_PRESET_OVERRIDES, LIGHTING_LOW_OVERRIDES],
        GraphicsPreset::UltraLow => {
            &[CAP_PRESET_OVERRIDES, SHADOW_PRESET_OVERRIDES, LIGHTING_LOW_OVERRIDES, ULTRALOW_EXTRA_OVERRIDES]
        }
    }
}

/// The values `block` holds now for every field a preset can write, for the log.
pub fn describe_block_fields(block: &[u8]) -> String {
    let word = |at: usize| block.get(at..at + 4).map(|b| <[u8; 4]>::try_from(b).unwrap());
    let mut parts = Vec::new();
    for list in [CAP_PRESET_OVERRIDES, SHADOW_PRESET_OVERRIDES, LIGHTING_LOW_OVERRIDES, ULTRALOW_EXTRA_OVERRIDES] {
        for f in list {
            let text = match f.value {
                Bool(_) => block.get(f.offset).map(|b| b.to_string()),
                I32(_) => word(f.offset).map(|w| i32::from_le_bytes(w).to_string()),
                U32(_) => word(f.offset).map(|w| u32::from_le_bytes(w).to_string()),
                F32(_) => word(f.offset).map(|w| format!("{:.2}", f32::from_le_bytes(w))),
            };
            parts.push(format!("{}={}", f.name, text.unwrap_or_else(|| "oob".to_owned())));
        }
    }
    parts.join(" ")
}

/// Writes `preset`'s fields into the settings block; the count written.
pub fn apply_preset_to_block(block: &mut [u8], preset: GraphicsPreset) -> usize {
    let mut count = 0;
    for list in lists_for(preset) {
        for f in *list {
            let Some(at) = block.get_mut(f.offset..f.offset + f.value.width()) else { continue };
            match f.value {
                Bool(v) => at[0] = u8::from(v),
                I32(v) => at.copy_from_slice(&v.to_le_bytes()),
                U32(v) => at.copy_from_slice(&v.to_le_bytes()),
                F32(v) => at.copy_from_slice(&v.to_le_bytes()),
            }
            count += 1;
        }
    }
    count
}

/// Whether `WINMAC_MOTION_BLUR`'s value turns motion blur off: `0`, `off`,
/// `false` or `no` (any case); unset or anything else keeps it.
pub fn motion_blur_off(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// The settings block's motion blur field: the `cap` preset's.
fn motion_blur_field() -> &'static SettingOverride {
    CAP_PRESET_OVERRIDES.iter().find(|f| f.name == "motion_blur").expect("the cap preset has motion_blur")
}

/// Turns the title's motion blur setting off in the settings block, and no
/// other field; whether it was on before.
pub fn apply_motion_blur_off(block: &mut [u8]) -> bool {
    let f = motion_blur_field();
    match block.get_mut(f.offset) {
        Some(b) => std::mem::replace(b, 0) != 0,
        None => false,
    }
}

/// `<w>x<h>` with `w >= 640` and `h >= 360`.
pub fn parse_output_size(raw: Option<&str>) -> Option<(u32, u32)> {
    let (w, h) = raw?.trim().split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    (w >= 640 && h >= 360).then_some((w, h))
}

/// The UI memory pool for an output of `width` by `height`: two 4K legacy UI surfaces and two UI targets
/// of the output's size, in 64 KiB tiles of 128x128 pixels, rounded up to 2 MiB.
pub fn ui_pool_bytes_for(width: u32, height: u32) -> u32 {
    let tiles = |w: u32, h: u32| u64::from(w.div_ceil(128)) * u64::from(h.div_ceil(128)) * 65_536;
    let total = tiles(3840, 2160) * 2 + tiles(width, height) * 2;
    total.next_multiple_of(2 << 20) as u32
}

/// Writes the output size, and the legacy 4K UI layout beside any other size, into the settings block.
pub fn apply_output_size_to_block(block: &mut [u8], width: u32, height: u32) -> bool {
    if OUTPUT_HEIGHT_OFFSET + 4 > block.len() || LEGACY_UI_HEIGHT_OFFSET + 4 > block.len() {
        return false;
    }
    block[OUTPUT_WIDTH_OFFSET..OUTPUT_WIDTH_OFFSET + 4].copy_from_slice(&width.to_le_bytes());
    block[OUTPUT_HEIGHT_OFFSET..OUTPUT_HEIGHT_OFFSET + 4].copy_from_slice(&height.to_le_bytes());
    if (width, height) != (3840, 2160) {
        block[LEGACY_UI_FLAG_OFFSET] = 1;
        block[LEGACY_UI_WIDTH_OFFSET..LEGACY_UI_WIDTH_OFFSET + 4].copy_from_slice(&3840u32.to_le_bytes());
        block[LEGACY_UI_HEIGHT_OFFSET..LEGACY_UI_HEIGHT_OFFSET + 4].copy_from_slice(&2160u32.to_le_bytes());
    }
    true
}

/// `WINMAC_RENDER_SCALE`: a positive finite number, clamped to `0.25..=1.0`.
pub fn parse_render_scale(raw: Option<&str>) -> Option<f64> {
    let v = raw?.trim().parse::<f64>().ok()?;
    (v.is_finite() && v > 0.0).then(|| v.clamp(0.25, 1.0))
}

/// The render scale as the whole percent the render-size detour takes, at least [`RENDER_PERCENT_LEAST`].
pub fn render_percent_for_scale(scale: f64) -> i32 {
    ((scale * 100.0).round() as i32).clamp(RENDER_PERCENT_LEAST, 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_write_in_bounds_and_build_on_each_other() {
        let mut block = [0u8; SETTINGS_BLOCK_LEN];
        let low = CAP_PRESET_OVERRIDES.len() + SHADOW_PRESET_OVERRIDES.len() + LIGHTING_LOW_OVERRIDES.len();
        assert_eq!(apply_preset_to_block(&mut block, GraphicsPreset::Inspect), 0);
        assert_eq!(apply_preset_to_block(&mut block, GraphicsPreset::Cap), CAP_PRESET_OVERRIDES.len());
        assert_eq!(apply_preset_to_block(&mut block, GraphicsPreset::Low), low);
        assert_eq!(u32::from_le_bytes(block[0x660..0x664].try_into().unwrap()), 30);
        assert_eq!(block[0x56C], 0);
        assert_eq!(i32::from_le_bytes(block[0x5b8..0x5bc].try_into().unwrap()), 1);
        let summary = describe_block_fields(&block);
        assert!(summary.contains("frame_rate=30") && summary.contains("ssro_samples=1"), "{summary}");
        assert_eq!(apply_preset_to_block(&mut block, GraphicsPreset::UltraLow), low + ULTRALOW_EXTRA_OVERRIDES.len());
        assert_eq!(f32::from_le_bytes(block[0x518..0x51c].try_into().unwrap()), 0.25);
        // Every field lies inside the block, so none is ever skipped on the real one.
        for list in [CAP_PRESET_OVERRIDES, SHADOW_PRESET_OVERRIDES, LIGHTING_LOW_OVERRIDES, ULTRALOW_EXTRA_OVERRIDES] {
            assert!(list.iter().all(|f| f.offset + f.value.width() <= SETTINGS_BLOCK_LEN));
        }
        // A short block is written where it can be, never past its end.
        let mut short = [0u8; 0x500];
        assert!(apply_preset_to_block(&mut short, GraphicsPreset::Low) < low);
    }

    #[test]
    fn the_preset_names() {
        assert_eq!(GraphicsPreset::parse(Some(" LOW ")), Some(GraphicsPreset::Low));
        assert_eq!(GraphicsPreset::parse(Some("lowest")), Some(GraphicsPreset::UltraLow));
        assert_eq!(GraphicsPreset::parse(Some("medium")), None);
        assert_eq!(GraphicsPreset::parse(None), None);
    }

    #[test]
    fn output_size_and_ui_pool() {
        let mut block = [0u8; SETTINGS_BLOCK_LEN];
        assert!(apply_output_size_to_block(&mut block, 1280, 720));
        assert_eq!(u32::from_le_bytes(block[OUTPUT_WIDTH_OFFSET..OUTPUT_WIDTH_OFFSET + 4].try_into().unwrap()), 1280);
        assert_eq!(u32::from_le_bytes(block[OUTPUT_HEIGHT_OFFSET..OUTPUT_HEIGHT_OFFSET + 4].try_into().unwrap()), 720);
        assert_eq!(block[LEGACY_UI_FLAG_OFFSET], 1);
        assert_eq!(ui_pool_bytes_for(1280, 720), 0x0480_0000);
        // The stock Series S pool is the 1080p size.
        assert_eq!(ui_pool_bytes_for(1920, 1080).to_le_bytes(), UI_POOL_SERIES_S_STOCK[1..]);
        assert_eq!(parse_output_size(Some("1280x720")), Some((1280, 720)));
        assert_eq!(parse_output_size(Some("320x180")), None);
        assert_eq!(parse_output_size(Some("wide")), None);
    }

    #[test]
    fn render_scale_parses_and_clamps() {
        assert_eq!(parse_render_scale(Some("0.5")), Some(0.5));
        assert_eq!(parse_render_scale(Some("0.1")), Some(0.25));
        assert_eq!(parse_render_scale(Some("2")), Some(1.0));
        for none in [None, Some("bad"), Some("0"), Some("-1"), Some("NaN")] {
            assert_eq!(parse_render_scale(none), None, "{none:?}");
        }
        assert_eq!(render_percent_for_scale(0.7), 70);
        assert_eq!(render_percent_for_scale(0.58), 58);
        assert_eq!(render_percent_for_scale(0.25), RENDER_PERCENT_LEAST);
        assert_eq!(render_percent_for_scale(1.0), 100);
    }

    #[test]
    fn the_motion_blur_switch() {
        for off in ["0", "off", " OFF ", "false", "No"] {
            assert!(motion_blur_off(Some(off)), "{off}");
        }
        for kept in [None, Some(""), Some("1"), Some("on"), Some("yes"), Some("low")] {
            assert!(!motion_blur_off(kept), "{kept:?}");
        }
    }

    /// Only the motion blur byte changes, whatever the rest of the block holds.
    #[test]
    fn motion_blur_off_writes_one_byte() {
        let mut block = [0xA5u8; SETTINGS_BLOCK_LEN];
        let before = block;
        assert!(apply_motion_blur_off(&mut block));
        assert_eq!(block[0x56C], 0);
        let changed: Vec<usize> = (0..SETTINGS_BLOCK_LEN).filter(|&i| block[i] != before[i]).collect();
        assert_eq!(changed, [0x56C]);
        // Already off: nothing changes and it says so.
        assert!(!apply_motion_blur_off(&mut block));
        // A short block is left alone.
        assert!(!apply_motion_blur_off(&mut [1u8; 16]));
    }

}
