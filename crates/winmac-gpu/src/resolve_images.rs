//! mac (`WINMAC_METAL_RESOLVE_IMAGES=1`; off unless set): what the screen probes' temporal resolve
//! (`CS_ScreenProbes_TemporalResolve_ReflectiveCaustics`) leaves for other passes, where it is not dispatched
//! (`WINMAC_SKIP_PROBE_RESOLVE=1`).
//!
//! The resolve does not only write the light the estimate replaces. Two recordings of who reads what
//! (`WINMAC_METAL_LINEAGE`) and the programs' own code show it also
//!
//! - keeps how far every pixel is ([`PAST_DEPTH`]) and how rough ([`PAST_FLAGS`]) for the next frame. The reflections
//!   found on the screen (`CS_ResolveScreenSpace`) take the last frame's light only where that depth is within an
//!   eighth of what is there now, and the reflections' temporal filter and the contact shade (`CS_ScreenSpaceBentCones`)
//!   go on with their history by the same test. Never written, it is always wrong: no reflection of the screen is
//!   taken and nothing is averaged over time, which is noise in every pixel of metal.
//! - begins the reflections of every pixel ([`REFLECTIONS`]), which the reflections' own filter then finishes only
//!   where a ray was traced. The lighting reads the others as an older frame left them.
//! - writes two images nothing else writes (cloth, and a half-size one the lighting reads).
//!
//! In its place, in the same spot of the stream: the depth and the roughness by the same arithmetic, and the others
//! cleared, which is how each says "nothing here". What rough surfaces would reflect of the probes' light is not made:
//! with no probe light there is none, and the least a reflection holds stands in for it.

use crate::metal::format::{self, mtl};
use crate::metal::texture::{MetalTexture, kind, texture};
use crate::object::This;
use std::sync::{Arc, OnceLock};

/// Constants of the camera: a CBV at the start of table 1.
pub(crate) const CAMERA: (u8, u32) = (1, 0);
/// The depth buffer, as the resolve reads it.
pub(crate) const DEPTH: (u8, u32) = (0, 688);
/// The surfaces' flags, their roughness in bits 4 to 6.
pub(crate) const SURFACE: (u8, u32) = (1, 48);
pub(crate) const PAST_DEPTH: (u8, u32) = (1, 128);
pub(crate) const PAST_FLAGS: (u8, u32) = (1, 136);
/// Images that start empty: the reflections (under either of two descriptors), what the reflections' filter reads
/// beside them, the cloth's light and the half-size one.
pub(crate) const REFLECTIONS: (u8, u32) = (1, 152);
pub(crate) const EMPTY: [(u8, u32); 4] = [REFLECTIONS, (1, 192), (1, 160), (1, 208)];

/// `WINMAC_METAL_RESOLVE_IMAGES=1`. Read once.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("WINMAC_METAL_RESOLVE_IMAGES").is_ok_and(|v| v.trim() == "1"))
}

/// The three numbers of the camera's constants the resolve makes a distance with: `scale / (bias + 1 - depth)`, and what
/// it keeps for the sky (bytes 8, 12 and 56). None where they are no camera's: the depth stays unwritten then.
pub(crate) fn camera(constants: &[u8; 64]) -> Option<[f32; 3]> {
    let at = |i: usize| f32::from_le_bytes(constants[i..i + 4].try_into().expect("four bytes"));
    let (scale, bias, sky) = (at(8), at(12), at(56));
    let distance = |depth: f32| scale / (bias + 1.0 - depth);
    let (near, middle) = (distance(1.0), distance(0.5));
    let sound = near.is_finite() && near > 0.0 && near < 100.0 && middle.is_finite() && middle > near && sky.is_finite() && sky > near;
    sound.then_some([scale, bias, sky.min(65504.0)])
}

/// What `t` holds, whether or not it is kept in wider texels (`small_format`).
fn holds(t: &MetalTexture) -> u64 {
    t.small_format().unwrap_or(t.format)
}

/// The handle of a view of all of `t`; none for anything but one flat image.
fn flat(t: &MetalTexture) -> Option<u64> {
    if !matches!(t.kind, kind::TWO | kind::TWO_ARRAY) || t.mips != 1 {
        return None;
    }
    t.view((holds(t), kind::TWO, 0, 1, 0, 1, 0)).map(|v| v.handle)
}

/// Writes the last frame's depth and flags. `false` where an image is not what it was in the recordings.
pub(crate) fn keep_past(
    stream: &mut crate::metal::Stream,
    keep: &mut Vec<Arc<MetalTexture>>,
    [scale, bias, sky]: [f32; 3],
    depth: This,
    surface: Option<This>,
    past_depth: This,
    past_flags: Option<This>,
) -> bool {
    let (Some(d), Some(to)) = (texture(depth), texture(past_depth)) else { return false };
    let size = (to.width, to.height);
    if !format::has_depth(d.format) || (d.width, d.height) != size || to.format != mtl::R16_FLOAT {
        return false;
    }
    let (Some(from), Some(into)) = (flat(&d), flat(&to)) else { return false };
    let words = [size.0, size.1, scale.to_bits(), bias.to_bits(), sky.to_bits()];
    let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    let groups = [size.0.div_ceil(8), size.1.div_ceil(8), 1];
    crate::metal::texture::note_unordered(&to);
    stream.ambient(8, into, from, 0, groups, &bytes);
    keep.extend([d, to]);
    let (Some(s), Some(f)) = (surface.and_then(texture), past_flags.and_then(texture)) else { return true };
    let alike = |t: &MetalTexture| holds(t) == mtl::R8_UINT && (t.width, t.height) == size;
    if !alike(&s) || !alike(&f) {
        return true;
    }
    let (Some(from), Some(into)) = (flat(&s), flat(&f)) else { return true };
    crate::metal::texture::note_unordered(&f);
    stream.ambient(9, into, from, 0, groups, &bytes);
    keep.extend([s, f]);
    true
}

/// Clears `image`, a whole flat image of a kind shaders write. `false` for any other.
pub(crate) fn empty(stream: &mut crate::metal::Stream, keep: &mut Vec<Arc<MetalTexture>>, image: This) -> bool {
    let Some(t) = texture(image) else { return false };
    let mode = match holds(&t) {
        mtl::RG11B10_FLOAT => 1,
        mtl::R32_UINT | mtl::R16_UINT => 2,
        _ => return false,
    };
    if !format::shader_writable(t.format) {
        return false;
    }
    let Some(view) = flat(&t) else { return false };
    crate::metal::texture::note_unordered(&t);
    stream.clear_uav(mode, view, 0, u64::from(t.width) | (u64::from(t.height) << 32), 1, [0; 4]);
    keep.push(t);
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_cameras_constants_make_a_distance() {
        let held = |scale: f32, bias: f32, sky: f32| {
            let mut b = [0u8; 64];
            for (at, v) in [(8, scale), (12, bias), (56, sky)] {
                b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            super::camera(&b)
        };
        assert_eq!(held(-0.1, -1.0, 1.0e6), Some([-0.1, -1.0, 65504.0]));
        // A far end at 8 km.
        assert!(held(-0.100_001_25, -1.000_012_5, 8000.0).is_some());
        for (scale, bias, sky) in [(0.0, 0.0, 0.0), (f32::NAN, -1.0, 1.0), (0.1, -1.0, 100.0), (-0.1, -1.0, 0.0), (1.0, 1.0, f32::INFINITY)] {
            assert_eq!(held(scale, bias, sky), None, "{scale} {bias} {sky}");
        }
    }
}
