//! The title's own render settings, by name: `WINMAC_TITLE_SET` and `WINMAC_TITLE_DUMP`.
//!
//! The title keeps its video and advanced graphics settings in one 0x6F8-byte block (the one the frame-rate
//! limit and motion blur are written into, [`super::settings`]). `WINMAC_TITLE_SET=name=value,name=value`
//! writes the named fields at every apply; `WINMAC_TITLE_DUMP=1` logs what the block holds for every field of
//! [`FIELDS`] at the first apply, before anything is written (which is how to see what a console profile
//! chose). Field offsets as found by earlier GPL-3.0-or-later projects (see NOTICE); beyond the frame-rate
//! limit and motion blur none has been checked in play here, so a field is written only where the block
//! holds a value of its kind already, and nothing is set by default. Some fields the title reads only when
//! the world is made again.
//!
//! `WINMAC_TITLE_TRIAL=<seconds a turn>,<start>` measures what each of them costs within one session: from `start`
//! seconds after the first apply on, one part of `WINMAC_TITLE_SET` at a time (`a=1+b=2` is one part) is written for the
//! two middle turns of four, and what the block held before is put back for the others. `tools/macos/title-trial.py`
//! reads the turns against the frame lines of the log. Off unless set; for measuring only.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::settings::options::Own;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A quality level or a count: a small whole number, 4 bytes.
    I32,
    /// A whole number, 4 bytes.
    U32,
    /// A scale or a bias, 4 bytes.
    F32,
    /// One byte, 0 or 1.
    Bool,
}

/// Name, offset in the settings block, kind.
const FIELDS: &[(&str, usize, Kind)] = &[
    ("desired_fps", 0x49c, Kind::U32),
    ("directional_shadow_quality", 0x4a0, Kind::I32),
    ("global_illumination_quality", 0x4a8, Kind::I32),
    ("graphics_quality_preset", 0x4ac, Kind::F32),
    ("lighting_quality", 0x4b4, Kind::I32),
    ("local_shadow_quality", 0x4b8, Kind::I32),
    ("mirror_quality", 0x4bc, Kind::I32),
    ("particle_quality", 0x4c0, Kind::I32),
    ("reflection_quality", 0x4c4, Kind::I32),
    ("subsurface_scatter_quality", 0x4c8, Kind::I32),
    ("tessellation", 0x4d0, Kind::I32),
    ("texture_quality", 0x4d4, Kind::I32),
    ("volumetrics_quality", 0x4d8, Kind::I32),
    ("water_quality", 0x4dc, Kind::I32),
    ("async_compute_enabled", 0x4f0, Kind::Bool),
    ("alpha_transmission", 0x4f4, Kind::I32),
    ("bvh_quality", 0x4f8, Kind::I32),
    ("damage_models_enabled", 0x4fc, Kind::Bool),
    ("decal_quality", 0x500, Kind::I32),
    ("decoration_resolution_shift", 0x504, Kind::I32),
    ("deepsurface_quality", 0x508, Kind::I32),
    ("directional_screen_space_shadow_quality", 0x50c, Kind::F32),
    ("fur_display_quality", 0x514, Kind::I32),
    ("grass_lod", 0x518, Kind::F32),
    ("hair_gpu_memory_budget", 0x51c, Kind::I32),
    ("hair_simulation_quality", 0x520, Kind::I32),
    ("lod_scale", 0x524, Kind::F32),
    ("tex_lod_scale_global", 0x528, Kind::F32),
    ("tex_lod_scale_mat_high", 0x52c, Kind::F32),
    ("tex_lod_scale_mat_med", 0x530, Kind::F32),
    ("tex_lod_scale_mat_low", 0x534, Kind::F32),
    ("tex_lod_scale_buildings", 0x538, Kind::F32),
    ("tex_lod_scale_objects", 0x53c, Kind::F32),
    ("tex_lod_scale_hd", 0x540, Kind::F32),
    ("tex_lod_scale_orphan_hd", 0x544, Kind::F32),
    ("tex_lod_scale_lod", 0x548, Kind::F32),
    ("tex_lod_scale_slod1", 0x54c, Kind::F32),
    ("tex_lod_scale_slod2", 0x550, Kind::F32),
    ("tex_lod_scale_slod3", 0x554, Kind::F32),
    ("tex_lod_scale_slod4", 0x558, Kind::F32),
    ("small_cull_threshold", 0x55c, Kind::F32),
    ("max_tex_upgrades_per_frame", 0x560, Kind::I32),
    ("texture_streaming_quality", 0x564, Kind::I32),
    ("lens_flares_screen_res_div_exponent", 0x568, Kind::I32),
    ("ped_max_texture_quality", 0x57c, Kind::I32),
    ("ped_prop_max_texture_quality", 0x580, Kind::I32),
    ("pom_quality", 0x584, Kind::I32),
    ("rt_directional_shadows", 0x588, Kind::I32),
    ("rt_local_shadows", 0x58c, Kind::I32),
    ("rt_lod_light_shadows", 0x590, Kind::Bool),
    ("rt_dynamic_shadows", 0x591, Kind::Bool),
    ("shadow_alpha_shadow_quality", 0x59c, Kind::I32),
    ("shadow_alpha_tinted_shadows", 0x5a0, Kind::Bool),
    ("shadow_grass_shadows", 0x5a4, Kind::I32),
    ("shadow_long_shadows", 0x5a8, Kind::Bool),
    ("shadow_particle_shadows", 0x5a9, Kind::Bool),
    ("shadow_soft_shadows", 0x5ac, Kind::I32),
    ("sharpen_intensity", 0x5b4, Kind::F32),
    ("ssro_sample_count", 0x5b8, Kind::I32),
    ("transfer_queues_enabled", 0x5c4, Kind::Bool),
    ("tree_quality", 0x5c8, Kind::I32),
    ("tree_tessellation_enabled", 0x5cc, Kind::Bool),
    ("imposter_quality", 0x5d0, Kind::I32),
    ("vehicle_lod_bias", 0x5d4, Kind::F32),
    ("vehicle_max_texture_quality", 0x5d8, Kind::I32),
    ("vehicle_hd_count", 0x5dc, Kind::I32),
    ("volumetrics_lighting_quality", 0x5e0, Kind::I32),
    ("volumetrics_raymarch_resolution_unclamped", 0x5e8, Kind::Bool),
    ("water_lighting_quality", 0x5ec, Kind::I32),
    ("water_reflection_res_x", 0x5f0, Kind::I32),
    ("water_reflection_res_y", 0x5f4, Kind::I32),
    ("water_reflection_ssr", 0x5f8, Kind::Bool),
    ("water_simulation_quality", 0x604, Kind::I32),
    ("water_surface_wave_sim_quality", 0x608, Kind::I32),
    ("water_tessellation_quality", 0x60c, Kind::I32),
    ("weapon_max_texture_quality", 0x610, Kind::I32),
    ("world_height_shadow_quality", 0x614, Kind::F32),
    ("map_msaa", 0x618, Kind::Bool),
    ("vrs_enabled", 0x619, Kind::Bool),
    ("timecycle_quality", 0x61c, Kind::I32),
    ("manual_mip_bias", 0x620, Kind::F32),
];

/// Not a field of the block: how far the world's detail is drawn, as a part of the title's own
/// ([`crate::population`]), named here so that a profile can hold it and a trial can weigh it.
const DRAW_SCALE: (&str, usize, Kind) = ("draw_scale", usize::MAX, Kind::F32);

/// The block's size: a field must lie inside it.
const BLOCK: usize = 0x6F8;

/// One field asked for: its name, offset, kind, the value's bytes (little endian; one for a bool) and which part of
/// `WINMAC_TITLE_SET` it stands in.
type Asked = (&'static str, usize, Kind, [u8; 4], usize);

/// `WINMAC_TITLE_SET`'s fields.
fn asked() -> &'static [Asked] {
    static ASKED: OnceLock<Vec<Asked>> = OnceLock::new();
    ASKED.get_or_init(|| parse(std::env::var("WINMAC_TITLE_SET").ok().as_deref().unwrap_or("")))
}

fn parse(text: &str) -> Vec<Asked> {
    let mut out = Vec::new();
    let parts = text.split(',').map(str::trim).filter(|p| !p.is_empty()).enumerate();
    for (nth, part) in parts.flat_map(|(nth, p)| p.split('+').map(move |f| (nth, f.trim()))) {
        let Some((name, value)) = part.split_once('=') else {
            tracing::warn!(part, "WINMAC_TITLE_SET: not name=value, ignored");
            continue;
        };
        let (name, value) = (name.trim(), value.trim());
        let Some(&(key, at, kind)) = FIELDS.iter().chain([&DRAW_SCALE]).find(|f| f.0 == name) else {
            tracing::warn!(name, "WINMAC_TITLE_SET: no such field, ignored");
            continue;
        };
        let bytes = match kind {
            Kind::I32 => value.parse::<i32>().ok().filter(|v| (0..=65536).contains(v)).map(i32::to_le_bytes),
            Kind::U32 => value.parse::<u32>().ok().filter(|v| *v <= 65536).map(u32::to_le_bytes),
            Kind::F32 => value.parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= 1024.0).map(f32::to_le_bytes),
            Kind::Bool => match value {
                "0" | "off" | "false" => Some([0; 4]),
                "1" | "on" | "true" => Some([1, 0, 0, 0]),
                _ => None,
            },
        };
        match bytes {
            Some(b) => out.push((key, at, kind, b, nth)),
            None => tracing::warn!(name, value, "WINMAC_TITLE_SET: not a value of this field's kind, ignored"),
        }
    }
    out
}

/// What each group of the settings menu gives back: the title's own values on this console, as its settings block holds
/// them before a graphics preset writes there (the log's line "graphics settings before the preset").
fn own_values(group: Own) -> &'static str {
    match group {
        Own::Water => {
            "water_quality=4,water_reflection_res_x=512,water_reflection_res_y=256,water_reflection_ssr=1,water_lighting_quality=2,\
             water_simulation_quality=1,water_surface_wave_sim_quality=1,mirror_quality=2"
        }
        Own::Shadows => "shadow_soft_shadows=2,shadow_particle_shadows=1",
        Own::Materials => "decal_quality=2,deepsurface_quality=2,alpha_transmission=2,pom_quality=1",
        Own::Light => "lighting_quality=1",
        Own::Fog => "volumetrics_quality=4,particle_quality=1",
        Own::Grass => "grass_lod=0.8",
    }
}

const OWN: [Own; 6] = [Own::Water, Own::Shadows, Own::Materials, Own::Light, Own::Fog, Own::Grass];
/// The menu's word on each group: 0 none (the launcher's), 1 off, 2 on.
static OWN_ASKED: [AtomicU8; OWN.len()] = [const { AtomicU8::new(0) }; OWN.len()];
/// Those words as they were when the title first applied its settings: some of these sizes are made once, so a change
/// counts from the next start on.
static OWN_NOW: OnceLock<[u8; OWN.len()]> = OnceLock::new();

/// The settings menu's choice for `group`; `None`: the launcher's.
pub(crate) fn ask_own(group: Own, on: Option<bool>) {
    OWN_ASKED[group as usize].store(on.map_or(0, |on| 1 + u8::from(on)), Ordering::Relaxed);
}

/// Whether `WINMAC_TITLE_SET` has all of `group` at the title's own values.
pub(crate) fn own_by_launcher(group: Own) -> bool {
    holds(asked(), group)
}

fn holds(set: &[Asked], group: Own) -> bool {
    parse(own_values(group)).iter().all(|own| set.iter().any(|a| a.0 == own.0 && a.3 == own.3))
}

/// Whether this run has `group` at the title's own values; `None` until the title applied its settings.
pub(crate) fn own_in_use(group: Own) -> Option<bool> {
    Some(match OWN_NOW.get()?[group as usize] {
        0 => own_by_launcher(group),
        word => word == 2,
    })
}

/// `set` as the menu's words change it: a group that is on adds its values, one that is off takes its fields out.
fn with_menu(set: &[Asked], words: [u8; OWN.len()]) -> Vec<Asked> {
    let mut out = set.to_vec();
    for group in OWN.into_iter().filter(|g| words[*g as usize] != 0) {
        let own = parse(own_values(group));
        out.retain(|a| !own.iter().any(|o| o.0 == a.0));
        if words[group as usize] == 2 {
            out.extend(own);
        }
    }
    out
}

/// What is written in a run without a trial.
fn asked_with_menu() -> &'static [Asked] {
    static ALL: OnceLock<Vec<Asked>> = OnceLock::new();
    ALL.get_or_init(|| {
        let words = *OWN_NOW.get_or_init(|| std::array::from_fn(|i| OWN_ASKED[i].load(Ordering::Relaxed)));
        for group in OWN.into_iter().filter(|g| words[*g as usize] != 0) {
            tracing::info!(?group, on = words[group as usize] == 2, "the title's own settings, by the settings menu");
        }
        with_menu(asked(), words)
    })
}

/// `WINMAC_TITLE_TRIAL`: turns of so many seconds from so many seconds on, over `parts` parts.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trial {
    turn: f64,
    start: f64,
    parts: usize,
}

impl Trial {
    fn parse(text: &str, parts: usize) -> Option<Self> {
        let (turn, start) = text.split_once(',')?;
        let (turn, start) = (turn.trim().parse::<f64>().ok()?, start.trim().parse::<f64>().ok()?);
        // The log's frame line comes every five seconds: a shorter turn holds none of its own.
        ((12.0..=600.0).contains(&turn) && (0.0..=86_400.0).contains(&start) && parts > 0).then_some(Self { turn, start, parts })
    }

    /// The turn `at` so many seconds: its number, whose it is, and whether that part is written in it (A B B A).
    fn at(&self, at: f64) -> Option<(u64, usize, bool)> {
        let turn = (at >= self.start).then(|| ((at - self.start) / self.turn) as u64)?;
        Some((turn, (turn / 4) as usize % self.parts, matches!(turn % 4, 1 | 2)))
    }
}

/// The trial, and its clock's start: the first apply.
fn trial() -> Option<(Trial, Instant)> {
    static TRIAL: OnceLock<Option<(Trial, Instant)>> = OnceLock::new();
    *TRIAL.get_or_init(|| {
        let text = std::env::var("WINMAC_TITLE_TRIAL").ok().filter(|v| !v.trim().is_empty() && v.trim() != "0")?;
        let t = Trial::parse(&text, asked().iter().map(|a| a.4 + 1).max().unwrap_or(0));
        if t.is_none() {
            tracing::warn!("WINMAC_TITLE_TRIAL={text}: <seconds a turn, 12 or more>,<start>, with WINMAC_TITLE_SET; no trial");
        }
        Some((t?, Instant::now()))
    })
}

/// The turn the block was last written for, one up; 0 before the first.
static WRITTEN: AtomicU64 = AtomicU64::new(0);

/// Whether a turn of the trial has begun that the block was not written for. Asked by the title's thread every frame.
pub(crate) fn turn_due() -> bool {
    trial().is_some_and(|(t, began)| {
        t.at(began.elapsed().as_secs_f64()).is_some_and(|(turn, ..)| WRITTEN.load(Ordering::Relaxed) != turn + 1)
    })
}

/// What the block holds at `at` as `kind`, as text; `None` where it is no value of that kind (another layout).
///
/// # Safety
/// `settings` points to the title's settings block of [`BLOCK`] bytes.
unsafe fn held(settings: *const u8, at: usize, kind: Kind) -> Option<String> {
    if at + 4 > BLOCK {
        return None;
    }
    // SAFETY: inside the caller's block.
    let raw = unsafe { settings.add(at).cast::<[u8; 4]>().read_unaligned() };
    match kind {
        Kind::I32 => Some(i32::from_le_bytes(raw)).filter(|v| (0..=65536).contains(v)).map(|v| v.to_string()),
        Kind::U32 => Some(u32::from_le_bytes(raw)).filter(|v| *v <= 65536).map(|v| v.to_string()),
        Kind::F32 => Some(f32::from_le_bytes(raw))
            .filter(|v| v.is_finite() && v.abs() <= 1024.0 && (*v == 0.0 || v.abs() >= 1.0e-4))
            .map(|v| v.to_string()),
        Kind::Bool => (raw[0] <= 1).then(|| raw[0].to_string()),
    }
}

/// Logs the block's fields once (`WINMAC_TITLE_DUMP=1`), then writes `WINMAC_TITLE_SET`'s.
///
/// # Safety
/// `settings` points to the title's writable settings block of [`BLOCK`] bytes, on the applying thread.
pub(crate) unsafe fn applying(settings: *mut u8) {
    static DUMP: std::sync::Once = std::sync::Once::new();
    DUMP.call_once(|| {
        if std::env::var("WINMAC_TITLE_DUMP").is_ok_and(|v| v.trim() == "1") {
            for &(name, at, kind) in FIELDS {
                // SAFETY: the caller's block.
                let value = unsafe { held(settings, at, kind) };
                tracing::info!(name, value = value.as_deref().unwrap_or("not a value of its kind"), "title setting");
            }
        }
    });
    // In a trial: the part written now, if any; the others get back what they held.
    let now = trial().map(|(t, began)| t.at(began.elapsed().as_secs_f64()));
    if let Some(Some((turn, part, on))) = now
        && WRITTEN.swap(turn + 1, Ordering::Relaxed) != turn + 1
    {
        let names: Vec<_> = asked().iter().filter(|a| a.4 == part).map(|a| a.0).collect();
        tracing::info!("title trial: turn {turn} part {part} side {} ({})", if on { 'B' } else { 'A' }, names.join("+"));
    }
    // SAFETY: the caller's block.
    unsafe {
        match now {
            // A trial weighs the parts of WINMAC_TITLE_SET alone.
            Some(n) => write_asked(settings, asked(), Some(n.and_then(|(_, part, on)| on.then_some(part)))),
            None => write_asked(settings, asked_with_menu(), None),
        }
    };
}

/// Writes `asked` into the block: all of it, or in a trial (`only`) one part or none, the rest as the block had it first.
///
/// # Safety
/// As [`applying`].
unsafe fn write_asked(settings: *mut u8, asked: &[Asked], only: Option<Option<usize>>) {
    /// What the block held at an offset before the first write there.
    static FIRST: Mutex<Vec<(usize, [u8; 4])>> = Mutex::new(Vec::new());
    for &(name, at, kind, bytes, part) in asked {
        if at == DRAW_SCALE.1 {
            use crate::population::{DrawFrom, ask_draw_scale};
            let scale = f32::from_le_bytes(bytes);
            match only {
                None => ask_draw_scale(DrawFrom::TitleSet, Some(scale)),
                Some(on) => ask_draw_scale(DrawFrom::Trial, (on == Some(part)).then_some(scale)),
            }
            continue;
        }
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { held(settings, at, kind) }) else {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(name, "WINMAC_TITLE_SET: the settings block holds no value of this field's kind there; left alone"));
            continue;
        };
        let n = if kind == Kind::Bool { 1 } else { 4 };
        let bytes = match only {
            None => bytes,
            Some(on) => {
                let mut first = FIRST.lock().unwrap_or_else(|e| e.into_inner());
                let own = first.iter().find(|f| f.0 == at).map(|f| f.1).unwrap_or_else(|| {
                    // SAFETY: inside the block (`held`).
                    let own = unsafe { settings.add(at).cast::<[u8; 4]>().read_unaligned() };
                    first.push((at, own));
                    own
                });
                if on == Some(part) { bytes } else { own }
            }
        };
        // SAFETY: `at + n` is inside the block (`held` checked `at + 4`).
        let same = unsafe { std::slice::from_raw_parts(settings.add(at), n) } == &bytes[..n];
        if !same {
            // SAFETY: as above.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), settings.add(at), n) };
            if only.is_none() {
                tracing::info!(name, was, "WINMAC_TITLE_SET: written into the title's settings");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menus_groups_are_the_titles_own_values() {
        for (i, group) in OWN.into_iter().enumerate() {
            assert_eq!(group as usize, i);
            // Every name is a field and every value one of its kind: none is dropped.
            assert_eq!(parse(own_values(group)).len(), own_values(group).split(',').count(), "{group:?}");
        }
        let set = parse("ssro_sample_count=2,shadow_soft_shadows=2+shadow_particle_shadows=1,grass_lod=0.6");
        assert!(holds(&set, Own::Shadows) && !holds(&set, Own::Grass) && !holds(&set, Own::Water));
        assert_eq!(with_menu(&set, [0; OWN.len()]), set);
        // Shadows off, grass on: the first are gone, the second has the title's value, once; the rest stays.
        let mut words = [0; OWN.len()];
        (words[Own::Shadows as usize], words[Own::Grass as usize]) = (1, 2);
        let now = with_menu(&set, words);
        assert_eq!(now.iter().map(|a| a.0).collect::<Vec<_>>(), ["ssro_sample_count", "grass_lod"]);
        assert_eq!(f32::from_le_bytes(now[1].3), 0.8);
    }

    #[test]
    fn the_balanced_profile_and_the_menu_agree() {
        let line = |profile: &'static str| profile.lines().find_map(|l| l.strip_prefix("WINMAC_TITLE_SET=")).unwrap();
        let balanced = parse(line(include_str!("../../../tools/macos/profiles/balanced-1080p.txt")));
        let on = [Own::Shadows, Own::Materials, Own::Light];
        for group in OWN {
            // A group is whole or not there, so that the menu's "default (on)" or "(off)" is what is written.
            assert_eq!(holds(&balanced, group), on.contains(&group), "{group:?}");
            let own = parse(own_values(group));
            assert!(on.contains(&group) || !balanced.iter().any(|a| own.iter().any(|o| o.0 == a.0)), "{group:?}");
            // The menu's word wins over the profile, and touches no other group.
            for (word, wanted) in [(1, false), (2, true)] {
                let mut words = [0; OWN.len()];
                words[group as usize] = word;
                let now = with_menu(&balanced, words);
                for other in OWN {
                    let expected = if other == group { wanted } else { on.contains(&other) };
                    assert_eq!(holds(&now, other), expected, "{group:?} {word} {other:?}");
                }
            }
        }
        let fidelity = parse(line(include_str!("../../../tools/macos/profiles/fidelity-1080p.txt")));
        assert!(OWN.into_iter().all(|g| holds(&fidelity, g)));
    }

    #[test]
    fn a_preset_lowers_what_the_groups_give_back() {
        use winmac_game::graphics::{GraphicsPreset, apply_preset_to_block};
        let mut block = vec![0u8; BLOCK];
        for group in OWN {
            // SAFETY: a block of the full size, its own.
            unsafe { write_asked(block.as_mut_ptr(), &parse(own_values(group)), None) };
        }
        let own = block.clone();
        apply_preset_to_block(&mut block, GraphicsPreset::Low);
        for group in OWN {
            for (name, at, ..) in parse(own_values(group)) {
                assert_ne!(block[at..at + 4], own[at..at + 4], "{name}: the preset leaves it alone");
            }
        }
    }

    #[test]
    fn fields_lie_in_the_block_and_have_one_name_each() {
        let mut names = std::collections::HashSet::new();
        for &(name, at, kind) in FIELDS {
            assert!(at + if kind == Kind::Bool { 1 } else { 4 } <= BLOCK, "{name}");
            assert!(names.insert(name), "{name} twice");
        }
    }

    #[test]
    fn a_setting_is_parsed_by_its_fields_kind() {
        let got = parse("rt_directional_shadows=1, lod_scale=0.75,vrs_enabled=on,nothing=3,lod_scale=x,grass_lod");
        let names: Vec<_> = got.iter().map(|g| g.0).collect();
        assert_eq!(names, ["rt_directional_shadows", "lod_scale", "vrs_enabled"]);
        assert_eq!(got[0].3, 1i32.to_le_bytes());
        assert_eq!(got[1].3, 0.75f32.to_le_bytes());
        assert_eq!(got[2].3, [1, 0, 0, 0]);
        let parts: Vec<_> = parse("water_quality=4+water_reflection_ssr=1,,pom_quality=1").iter().map(|g| (g.0, g.4)).collect();
        assert_eq!(parts, [("water_quality", 0), ("water_reflection_ssr", 0), ("pom_quality", 1)]);
        assert_eq!(parse("draw_scale=1").iter().map(|g| (g.0, g.1, g.3)).collect::<Vec<_>>(), [("draw_scale", usize::MAX, 1f32.to_le_bytes())]);
    }

    #[test]
    fn a_trial_takes_its_parts_in_turns_of_a_b_b_a() {
        for bad in ["", "5,0", "20", "20,x", "0,0", "nan,0", "20,-1"] {
            assert_eq!(Trial::parse(bad, 2), None, "{bad}");
        }
        assert_eq!(Trial::parse("20,300", 0), None);
        let t = Trial::parse("20,300", 2).unwrap();
        assert_eq!(t.at(299.9), None);
        let got: Vec<_> = (0..12).map(|n| t.at(301.0 + 20.0 * f64::from(n)).unwrap()).collect();
        assert_eq!(got.iter().map(|g| g.1).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(got.iter().map(|g| if g.2 { 'B' } else { 'A' }).collect::<String>(), "ABBAABBAABBA");
    }

    /// Each part's turn writes that part alone; the others hold what the title (or a preset) had put there.
    #[test]
    fn a_trials_turn_writes_one_part_and_puts_the_others_back() {
        let mut block = vec![0u8; BLOCK];
        block[0x584] = 3;
        let asked = parse("pom_quality=1,volumetrics_raymarch_resolution_unclamped=1+decal_quality=2");
        let mut held_after = |only| {
            // SAFETY: a block of the size.
            unsafe { write_asked(block.as_mut_ptr(), &asked, only) };
            (block[0x584], block[0x5e8], block[0x500])
        };
        assert_eq!(held_after(Some(None)), (3, 0, 0));
        assert_eq!(held_after(Some(Some(0))), (1, 0, 0));
        assert_eq!(held_after(Some(Some(1))), (3, 1, 2));
        assert_eq!(held_after(Some(None)), (3, 0, 0));
        assert_eq!(held_after(None), (1, 1, 2));
    }

    #[test]
    fn a_field_is_written_only_over_a_value_of_its_kind() {
        let mut block = vec![0u8; BLOCK];
        block[0x524..0x528].copy_from_slice(&1.0f32.to_le_bytes());
        // SAFETY: a block of the size.
        unsafe {
            assert_eq!(held(block.as_ptr(), 0x524, Kind::F32).as_deref(), Some("1"));
            block[0x524..0x528].copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
            assert_eq!(held(block.as_ptr(), 0x524, Kind::F32), None);
            block[0x619] = 7;
            assert_eq!(held(block.as_ptr(), 0x619, Kind::Bool), None);
        }
    }
}
