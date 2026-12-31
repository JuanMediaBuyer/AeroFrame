//! mac (`WINMAC_DISTANT_SUN=1`; Metal only; off unless set): the sun's shadows past the title's shadow maps.
//!
//! The title has four shadow maps around the camera (`CS_ShadowRenderTiledCascades*`). Where the third ends it fades their
//! shadow to full sun and multiplies by an image of half the picture's size: `CS_RTDistantShadowTrace32_Tiled`, which
//! traces a ray to the sun for every pixel out there. Nothing builds the structures those rays run against here, so
//! every one of them misses and everything past the maps stands in full sun. A road under trees is lit until the camera
//! comes near enough for the maps to reach it; then it turns dark, and the dark goes along with the camera (recorded in
//! play on 31 December 2026).
//!
//! In that program's place, its image written the same way (the square root of how much sun gets there in the low byte, a
//! frame count above it, 0 for the sky): fourteen steps from the surface towards the sun through the depth buffer
//! (`distant_sun` in `tools/metal/bridge/ambient-source.h`), for the pixels the title would trace and no others. It finds what
//! is on the screen and stands between; what is not on the screen shades nothing, as before.

use crate::camera::{self, Camera};
use crate::metal::format::{self, mtl};
use crate::metal::texture::{MetalTexture, kind, texture};
use crate::object::This;
use std::sync::{Arc, OnceLock};

/// `CS_RTDistantShadowTrace32_Tiled`.
pub(crate) const PROGRAM: &str = "a1b20bc47e3c9597";
/// Where the program finds its camera, the light's space (the shadow maps' constants) and the frame's (the last of these at
/// byte [`TURN`]): table and dword.
pub(crate) const CAMERA: (u8, u32) = (1, 32);
pub(crate) const LIGHT: (u8, u32) = (1, 96);
pub(crate) const FRAME: (u8, u32) = (0, 80);
pub(crate) const TURN: u64 = 0x5f0;
/// The depth it reads, and the image it writes.
pub(crate) const DEPTH: (u8, u32) = (1, 56);
pub(crate) const SHADE: (u8, u32) = (1, 80);
pub(crate) const LIGHT_BYTES: usize = 0x100;

/// How far a shadow is looked for, in metres: a tree's with the sun ten degrees up.
const REACH: f32 = 70.0;

/// `WINMAC_DISTANT_SUN=1`. Read once.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("WINMAC_DISTANT_SUN").is_ok_and(|v| v.trim() == "1"))
}

/// The light's space from the shadow maps' constants: its two axes across (as three pairs), where each of the three nearer
/// maps lies in it, and the way to the sun. None where they are no such constants.
type Light = ([[f32; 2]; 3], [[f32; 4]; 3], [f32; 3]);
pub(crate) fn light(constants: &[u8; LIGHT_BYTES]) -> Option<Light> {
    let at = |i: usize| f32::from_le_bytes(constants[i..i + 4].try_into().expect("four bytes"));
    let axes = [0usize, 0x10, 0x20].map(|row| [at(row), at(row + 4)]);
    let maps = [0usize, 0x10, 0x20].map(|i| [at(0x90 + i), at(0x94 + i), at(0xd0 + i), at(0xd4 + i)]);
    // The third axis is the way the light goes.
    let (along, long) = camera::unit([at(0x08), at(0x18), at(0x28)])?;
    let sound = (long - 1.0).abs() < 0.01 && maps.iter().all(|m| m.iter().all(|v| v.is_finite()) && m[0] != 0.0 && m[1] != 0.0);
    sound.then_some((axes, maps, along.map(|v| -v)))
}

/// What a frame's shade is made from.
pub(crate) struct Given {
    pub(crate) camera: Camera,
    pub(crate) light: Light,
    /// The frame's bit that says which of four pixels stands for them.
    pub(crate) turn: u32,
    pub(crate) tick: u32,
}

/// The handle of a view of all of `t`; none for anything but one flat image.
fn flat(t: &MetalTexture) -> Option<u64> {
    if !matches!(t.kind, kind::TWO | kind::TWO_ARRAY) || t.mips != 1 {
        return None;
    }
    t.view((t.small_format().unwrap_or(t.format), kind::TWO, 0, 1, 0, 1, 0)).map(|v| v.handle)
}

/// Writes `shade`. `false`, and nothing recorded, where an image is not what it was in the recordings.
pub(crate) fn shade(stream: &mut crate::metal::Stream, keep: &mut Vec<Arc<MetalTexture>>, given: &Given, depth: This, shade: This) -> bool {
    let (Some(d), Some(to)) = (texture(depth), texture(shade)) else { return false };
    if !matches!(d.format, mtl::R32_FLOAT) && !format::has_depth(d.format)
        || to.small_format().unwrap_or(to.format) != mtl::R16_UINT
        || !format::shader_writable(to.format)
        || (to.width, to.height) != (d.width.div_ceil(2), d.height.div_ceil(2)) && (to.width, to.height) != (d.width / 2, d.height / 2)
    {
        return false;
    }
    let Some(back) = camera::inverse(given.camera.rows) else { return false };
    let (Some(from), Some(into)) = (flat(&d), flat(&to)) else { return false };
    let mut words = vec![d.width, d.height, to.width, to.height, given.turn & 1, given.tick];
    let mut floats = |all: &[f32]| words.extend(all.iter().map(|f| f.to_bits()));
    floats(&[given.camera.scale, given.camera.bias, REACH]);
    floats(given.camera.rows.as_flattened());
    floats(back.as_flattened());
    let (axes, maps, sun) = &given.light;
    floats(axes.as_flattened());
    floats(maps.as_flattened());
    floats(sun);
    let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    crate::metal::texture::note_unordered(&to);
    stream.ambient(11, into, from, 0, [to.width.div_ceil(8), to.height.div_ceil(8), 1], &bytes);
    keep.extend([d, to]);
    true
}

/// The shadow maps' constants for a light that goes along `along`, with maps `sides` metres across, for the tests.
#[cfg(test)]
pub(crate) fn test_constants(along: [f32; 3], sides: [f32; 3]) -> [u8; LIGHT_BYTES] {
    let along = camera::unit(along).expect("a direction").0;
    let x = camera::unit(camera::cross(along, [0.0, 0.0, 1.0])).expect("not straight down").0;
    let y = camera::cross(x, along);
    let mut b = [0u8; LIGHT_BYTES];
    let mut put = |at: usize, v: f32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    for axis in 0..3 {
        put(axis * 16, x[axis]);
        put(axis * 16 + 4, y[axis]);
        put(axis * 16 + 8, along[axis]);
        put(0x90 + axis * 16, 1.0 / sides[axis]);
        put(0x94 + axis * 16, 1.0 / sides[axis]);
    }
    b
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_way_to_the_sun_is_against_the_light() {
        let (axes, maps, sun) = super::light(&super::test_constants([0.0, 0.8, -0.6], [20.0, 60.0, 200.0])).expect("a light");
        assert!((sun[1] + 0.8).abs() < 1e-6 && (sun[2] - 0.6).abs() < 1e-6, "{sun:?}");
        assert!((maps[2][0] - 0.005).abs() < 1e-9 && axes[0][0].abs() > 0.99);
        // One as the title has it in play, fifteen degrees over the horizon.
        let mut b = [0u8; super::LIGHT_BYTES];
        let (along, x) = ([0.8744f32, 0.4119, -0.2565], [0.4262f32, -0.9046, 0.0]);
        for axis in 0..3 {
            b[axis * 16..][..4].copy_from_slice(&x[axis].to_le_bytes());
            b[axis * 16 + 8..][..4].copy_from_slice(&along[axis].to_le_bytes());
            for (at, v) in [(0x90, [0.08171f32, 0.04524, 0.009351][axis]), (0xd0, [0.5705, 0.4301, 0.335][axis])] {
                b[at + axis * 16..][..4].copy_from_slice(&v.to_le_bytes());
                b[at + 4 + axis * 16..][..4].copy_from_slice(&v.to_le_bytes());
            }
        }
        let (_, maps, sun) = super::light(&b).expect("the title's light");
        assert!((sun[2] - 0.2565).abs() < 1e-3 && maps[2] == [0.009351, 0.009351, 0.335, 0.335], "{sun:?} {maps:?}");
        assert!(super::light(&[0; super::LIGHT_BYTES]).is_none());
        assert!(super::light(&[0xff; super::LIGHT_BYTES]).is_none());
    }
}
