//! mac: where the title's camera looks, from the constants its screen passes make a place in the world with
//! (`WINMAC_AMBIENT_WORLD`, `WINMAC_DISTANT_SUN`, `WINMAC_METAL_RESOLVE_IMAGES`).
//!
//! Every such pass reads the same 0x120 bytes. With `X`, `Y` the place on the screen from -1 to 1, right and up, and `d`
//! what the depth buffer holds, a pixel is at `scale / (bias + 1 - d) * M * (X, Y, 1)` from the camera, along the world's
//! axes. `M`'s three rows start at byte 16; its columns are the camera's right and up, as long as the tangents of half its
//! fields of view, and where it looks.

/// How many of the constants' bytes this reads.
pub(crate) const BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Camera {
    pub(crate) scale: f32,
    pub(crate) bias: f32,
    /// How far the sky is, as the title keeps it.
    pub(crate) sky: f32,
    /// `M`'s rows.
    pub(crate) rows: [[f32; 3]; 3],
    /// Tangents of half the field of view, across and up.
    pub(crate) tan: [f32; 2],
    pub(crate) right: [f32; 3],
    pub(crate) up: [f32; 3],
    pub(crate) fore: [f32; 3],
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `v` at length 1, and how long it was.
pub(crate) fn unit(v: [f32; 3]) -> Option<([f32; 3], f32)> {
    let long = dot(v, v).sqrt();
    (long.is_finite() && long > 1e-6).then(|| (v.map(|x| x / long), long))
}

/// The camera in the title's constants; none where they are no camera's.
pub(crate) fn camera(constants: &[u8; BYTES]) -> Option<Camera> {
    let at = |i: usize| f32::from_le_bytes(constants[i..i + 4].try_into().expect("four bytes"));
    let (scale, bias, sky) = (at(8), at(12), at(56));
    let rows = [16usize, 28, 40].map(|row| [at(row), at(row + 4), at(row + 8)]);
    let column = |i: usize| [rows[0][i], rows[1][i], rows[2][i]];
    let ((right, across), (up, high), (fore, long)) = (unit(column(0))?, unit(column(1))?, unit(column(2))?);
    let sound = (-10.0..0.0).contains(&scale)
        && (bias + 1.0).abs() < 0.01
        && (0.02..8.0).contains(&across)
        && (0.02..8.0).contains(&high)
        // The jitter of the upscaler's frames is in the third column.
        && (long - 1.0).abs() < 0.05
        && dot(right, up).abs() < 0.01
        && dot(right, fore).abs() < 0.05
        && dot(up, fore).abs() < 0.05;
    sound.then_some(Camera { scale, bias, sky, rows, tan: [across, high], right, up, fore })
}

/// The inverse of three rows; none where they are flat.
pub(crate) fn inverse(m: [[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let c = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    let size = dot(m[0], c[0]);
    (size.is_finite() && size.abs() > 1e-9).then(|| [0, 1, 2].map(|row: usize| [0, 1, 2].map(|column: usize| c[column][row] / size)))
}

/// Constants of a camera at the world's origin that looks along `fore`, for the tests.
#[cfg(test)]
pub(crate) fn test_constants(fore: [f32; 3], tan: [f32; 2], near: f32) -> [u8; BYTES] {
    let fore = unit(fore).expect("a direction").0;
    let right = unit(cross(fore, [0.0, 0.0, 1.0])).expect("not straight up").0;
    let up = cross(right, fore);
    let mut b = [0u8; BYTES];
    let mut put = |at: usize, v: f32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(8, -near);
    put(12, -1.0);
    put(56, 10_000.0);
    for axis in 0..3 {
        let row = [right[axis] * tan[0], up[axis] * tan[1], fore[axis]];
        (0..3).for_each(|i| put(16 + axis * 12 + i * 4, row[i]));
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_read_back_and_nothing_else_is_one() {
        let c = camera(&test_constants([0.6, 0.7, -0.4], [1.02, 0.57], 0.1)).expect("a camera");
        assert!((c.scale + 0.1).abs() < 1e-6 && (c.tan[0] - 1.02).abs() < 1e-5 && (c.tan[1] - 0.57).abs() < 1e-5, "{c:?}");
        assert!(dot(c.up, [0.0, 0.0, 1.0]) > 0.0 && dot(c.fore, unit([0.6, 0.7, -0.4]).unwrap().0) > 0.9999);
        // A place, there and back.
        let back = inverse(c.rows).expect("an inverse");
        let place = c.rows.map(|r| dot(r, [0.3, -0.2, 1.0]) * 7.0);
        let seen = back.map(|r| dot(r, place));
        assert!((seen[2] - 7.0).abs() < 1e-3 && (seen[0] / seen[2] - 0.3).abs() < 1e-4 && (seen[1] / seen[2] + 0.2).abs() < 1e-4, "{seen:?}");
        assert_eq!(camera(&[0; BYTES]), None);
        // One as the title has it in play.
        let played = [0.78784525, 0.44316295, -0.05000025, -1.000005, 0.78327954, 0.0024748161, 0.107835, -0.084695727, 0.022887489, 0.99278861, -7.9464196e-10, 0.44256458, -0.052370794, 0.05, 10000.0, -2.9957085f32];
        let bytes: Vec<u8> = played.iter().flat_map(|v| v.to_le_bytes()).collect();
        let c = camera(bytes.as_slice().try_into().expect("64 bytes")).expect("the title's camera");
        assert!((c.tan[0] / c.tan[1] - 16.0 / 9.0).abs() < 0.01 && c.up[2] > 0.99 && c.fore[1] > 0.99, "{c:?}");
        assert_eq!(camera(&[0xff; BYTES]), None);
        let mut skewed = test_constants([1.0, 0.0, 0.0], [1.0, 0.5], 0.1);
        skewed[20..24].copy_from_slice(&3.0f32.to_le_bytes());
        assert_eq!(camera(&skewed), None);
    }
}
