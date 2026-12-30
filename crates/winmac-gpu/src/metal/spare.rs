//! mac: sampled textures the title is done with, kept for the next one of the same description
//! (`WINMAC_METAL_SPARE_TEXTURES`; off).
//!
//! While a city streams in, a frame makes 50 textures and 40 views and lets go of as many. A call to the driver that takes
//! 1 us in a loop takes 45 to 55 us there (46 minutes on a 16 GB M5 Air: its code and data have left the caches by the
//! next call, and every core is busy), so that is 4 ms of thread time a frame, and over 1 ms more to release them. A
//! texture used again comes with its views and asks the driver nothing.
//!
//! **When one may be used again** is when it could have been released: `super::memory::reap` puts it here in place of the
//! release, after its frames, its pins and the GPU's work, so its life as the old texture is no shorter. Metal itself gives
//! the memory of a texture released to the next one made in the heap, so what one finds in a texture never written is no
//! different either: every upload writes all it should show (`MetalTexture::refresh`).
//!
//! Only plain sampled textures of the texture heaps: no target, nothing a shader writes, nothing in the alias pool.
//! What is kept is bounded by count and bytes ([`Room`]), and by much less while the device's memory is past the
//! governor's target.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use super::bridge::TextureArgs;
use super::texture::ViewKey;
use super::{Handle, Object};

pub(crate) static SPARES: super::letgo::Sided = super::letgo::Sided::new("WINMAC_METAL_SPARE_TEXTURES", "spare", "");

/// `MTLTextureUsageShaderRead` and `MTLTextureUsagePixelFormatView`.
const SAMPLED: u64 = 1 | 0x10;

/// All a texture is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    kind: u64,
    format: u64,
    size: [u32; 3],
    levels: u32,
    usage: u64,
}

impl Key {
    /// The key of a texture made of `a`; none for one that is not kept.
    pub(crate) fn of(a: &TextureArgs) -> Option<Key> {
        let small = |n: u64| u32::try_from(n).ok();
        (a.samples <= 1 && a.storage == 2 && a.depth <= 1 && a.usage & 1 != 0 && a.usage & !SAMPLED == 0).then_some(())?;
        Some(Key { kind: a.kind, format: a.format, size: [small(a.width)?, small(a.height)?, small(a.layers)?], levels: small(a.levels)?, usage: a.usage })
    }
}

pub(crate) struct Spare {
    pub(crate) key: Key,
    pub(crate) made: Object,
    pub(crate) views: crate::quick_hash::QuickMap<ViewKey, Object>,
    pub(crate) bytes: u64,
}

impl Spare {
    /// Its Metal objects, the views before the texture.
    pub(crate) fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        self.views.values().map(|v| v.handle).chain([self.made.handle]).filter(|&h| h != 0)
    }
}

/// What may be kept.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    pub(crate) count: usize,
    pub(crate) bytes: u64,
}

/// Some 80 frames of the heaviest streaming seen.
pub(crate) const ROOM: Room = Room { count: 4096, bytes: 32 << 20 };
/// Past the governor's target.
pub(crate) const TIGHT: Room = Room { count: 1024, bytes: 8 << 20 };

/// Kept ones by key, the oldest to go first.
struct Pool {
    by: Option<HashMap<Key, VecDeque<(u64, Spare)>>>,
    /// In the order they came, with some that were taken since.
    order: VecDeque<(u64, Key)>,
    next: u64,
    count: usize,
    bytes: u64,
}

impl Pool {
    const fn new() -> Self {
        Self { by: None, order: VecDeque::new(), next: 0, count: 0, bytes: 0 }
    }

    /// The one that came last: its memory is likeliest at hand.
    fn take(&mut self, key: &Key) -> Option<Spare> {
        let of = self.by.as_mut()?.get_mut(key)?;
        let (_, spare) = of.pop_back()?;
        if of.is_empty() {
            self.by.as_mut()?.remove(key);
        }
        self.count -= 1;
        self.bytes -= spare.bytes;
        Some(spare)
    }

    fn put(&mut self, spare: Spare) {
        let n = self.next;
        self.next += 1;
        self.count += 1;
        self.bytes += spare.bytes;
        self.order.push_back((n, spare.key));
        self.by.get_or_insert_with(HashMap::new).entry(spare.key).or_default().push_back((n, spare));
        if self.order.len() > 2 * self.count + 64 {
            let by = self.by.as_ref();
            self.order.retain(|(n, key)| by.and_then(|b| b.get(key)).is_some_and(|of| of.binary_search_by_key(n, |(n, _)| *n).is_ok()));
        }
    }

    /// The oldest, while there are more than `room` says; at most `most` of them.
    fn trim(&mut self, room: Room, most: usize) -> Vec<Spare> {
        let mut out = Vec::new();
        while (self.count > room.count || self.bytes > room.bytes) && out.len() < most {
            let Some((n, key)) = self.order.pop_front() else { break };
            let Some(of) = self.by.as_mut().and_then(|b| b.get_mut(&key)) else { continue };
            if of.front().is_none_or(|(first, _)| *first != n) {
                continue;
            }
            let Some((_, spare)) = of.pop_front() else { continue };
            if of.is_empty()
                && let Some(by) = self.by.as_mut()
            {
                by.remove(&key);
            }
            self.count -= 1;
            self.bytes -= spare.bytes;
            out.push(spare);
        }
        out
    }
}

static POOL: Mutex<Pool> = Mutex::new(Pool::new());
/// Taken by a test that sets [`SPARES`] for itself.
#[cfg(test)]
pub(crate) static TURN: Mutex<()> = Mutex::new(());
/// Textures asked for and found since the last line; put here; let go of the room.
static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn pool() -> std::sync::MutexGuard<'static, Pool> {
    POOL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One made of `a` before, with its views.
pub(crate) fn take(a: &TextureArgs) -> Option<Spare> {
    if !SPARES.on() {
        return None;
    }
    let key = Key::of(a)?;
    COUNTS[0].fetch_add(1, Relaxed);
    let spare = pool().take(&key)?;
    COUNTS[1].fetch_add(1, Relaxed);
    Some(spare)
}

/// Those nothing uses any more.
pub(crate) fn put(spares: Vec<Spare>) {
    COUNTS[2].fetch_add(spares.len() as u64, Relaxed);
    let mut pool = pool();
    for spare in spares {
        pool.put(spare);
    }
}

/// Once a present: what is over the room there is now, for the caller to release; all of it bit by bit with the switch off.
pub(crate) fn over(on: bool, tight: bool) -> Vec<Spare> {
    let room = match (on, tight) {
        (false, _) => Room { count: 0, bytes: 0 },
        (true, true) => TIGHT,
        (true, false) => ROOM,
    };
    let out = pool().trim(room, 64);
    COUNTS[3].fetch_add(out.len() as u64, Relaxed);
    out
}

/// For the statistics (`WINMAC_METAL_STATS`), over `frames` frames; none with nothing to say.
pub(crate) fn line(frames: f64) -> Option<String> {
    let [asked, found, put, gone] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed) as f64 / frames.max(1.0));
    let (count, bytes) = {
        let pool = pool();
        (pool.count, pool.bytes)
    };
    (asked + put + gone > 0.0 || count != 0).then(|| {
        format!(
            "metal spare textures, a frame: {asked:.1} asked for, {found:.1} found, {put:.1} put by, {gone:.1} let go; {count} kept, {:.1} MiB",
            bytes as f64 / f64::from(1 << 20)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(width: u64) -> TextureArgs {
        TextureArgs { kind: 2, format: 152, width, height: 64, depth: 1, layers: 1, levels: 3, samples: 1, usage: SAMPLED, storage: 2, ..Default::default() }
    }

    fn spare(width: u64, handle: u64) -> Spare {
        let view = |i| ((152, 2, 0, i, 0, 1, 0), Object { handle: handle * 10 + u64::from(i), resource_id: 1 });
        Spare { key: Key::of(&args(width)).unwrap(), made: Object { handle, resource_id: handle }, views: (1..3).map(view).collect(), bytes: width * 100 }
    }

    #[test]
    fn only_plain_sampled_textures_are_kept() {
        assert!(Key::of(&args(64)).is_some());
        for a in [
            TextureArgs { usage: 1 | 2, ..args(64) },
            TextureArgs { usage: 1 | 4, ..args(64) },
            TextureArgs { usage: 0x10, ..args(64) },
            TextureArgs { samples: 4, ..args(64) },
            TextureArgs { storage: 0, ..args(64) },
            TextureArgs { depth: 8, ..args(64) },
        ] {
            assert_eq!(Key::of(&a), None, "{a:?}");
        }
    }

    /// Each thing a texture is made from tells two apart.
    #[test]
    fn a_key_has_all_a_texture_is_made_from() {
        let key = Key::of(&args(64));
        for a in [
            TextureArgs { kind: 3, ..args(64) },
            TextureArgs { format: 153, ..args(64) },
            TextureArgs { width: 65, ..args(64) },
            TextureArgs { height: 65, ..args(64) },
            TextureArgs { layers: 2, ..args(64) },
            TextureArgs { levels: 2, ..args(64) },
            TextureArgs { usage: 1, ..args(64) },
        ] {
            assert!(Key::of(&a).is_some() && Key::of(&a) != key, "{a:?}");
        }
    }

    /// Against a list that is gone through from end to end: the same one found each time, the oldest let go first, no
    /// object lost or handed out twice, and the sums true.
    #[test]
    fn it_finds_what_a_plain_list_finds() {
        let (mut pool, mut plain) = (Pool::new(), Vec::<(u64, u64)>::new());
        let (mut seed, mut handle) = (7u64, 0u64);
        for step in 0..60_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let width = 1 + (seed >> 40) % 23;
            match (seed >> 33) % 16 {
                0..8 => {
                    handle += 1;
                    pool.put(spare(width, handle));
                    plain.push((width, handle));
                }
                8..15 => {
                    let found = plain.iter().rposition(|&(w, _)| w == width).map(|at| plain.remove(at).1);
                    assert_eq!(pool.take(&Key::of(&args(width)).unwrap()).map(|s| s.made.handle), found, "step {step}");
                }
                _ => {
                    let room = Room { count: ((seed >> 50) % 300) as usize, bytes: (seed >> 45) % 200_000 };
                    let gone: Vec<u64> = pool.trim(room, 40).iter().map(|s| s.made.handle).collect();
                    let mut expected = Vec::new();
                    while (plain.len() > room.count || plain.iter().map(|&(w, _)| w * 100).sum::<u64>() > room.bytes) && expected.len() < 40 {
                        expected.push(plain.remove(0).1);
                    }
                    assert_eq!(gone, expected, "step {step}");
                }
            }
            assert_eq!((pool.count, pool.bytes), (plain.len(), plain.iter().map(|&(w, _)| w * 100).sum()));
            assert!(pool.order.len() <= 2 * pool.count + 65, "{} in the order of {}", pool.order.len(), pool.count);
        }
        assert!(handle > 20_000);
    }

    #[test]
    fn the_views_go_before_their_texture() {
        let mut handles: Vec<u64> = spare(4, 7).handles().collect();
        assert_eq!(handles.pop(), Some(7));
        handles.sort_unstable();
        assert_eq!(handles, [71, 72]);
    }
}
