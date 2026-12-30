//! mac: the wraps found by address, for every thread to read without a lock (`WINMAC_METAL_LEAN_SYNC`; off).
//!
//! A thread keeps 4,096 wraps it found ([`super::memory::translate_kept`]) and the title has some 24,000, most of 64 KiB,
//! named in no order: what a thread does not have is looked up in the wraps' tree, under a lock every recording thread
//! takes, and all of it again on every thread once a wrap moves. Here is what any thread found, in a table of 64 KiB
//! pages: read by copy, a place being written when its first word is odd or has changed meanwhile. An entry is right
//! while the epoch it was found in stands, by the rule of the threads' own tables.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering, fence};

/// Pages it has room for, two places to a line of 128 bytes.
const PLACES: usize = 1 << 16;
/// Bits of the last word that hold the page table's id and one more (0: none).
const ID_BITS: u32 = 20;

/// The words: how often written, the epoch, `start`, `end`, the buffer's offset and GPU address at `start`, its handle,
/// and the instance with the page table's id.
#[derive(Default)]
#[repr(align(64))]
struct Slot([AtomicU64; 8]);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Found {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) base_offset: u64,
    pub(super) base_gpu: u64,
    pub(super) handle: u64,
    pub(super) id: Option<u32>,
    pub(super) wrap_id: u64,
}

pub(super) struct Table(Box<[Slot]>);

impl Table {
    pub(super) fn new() -> Self {
        Self((0..PLACES).map(|_| Slot::default()).collect())
    }

    #[inline]
    fn line(va: u64) -> usize {
        ((va >> 16).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - PLACES.trailing_zeros())) as usize & !1
    }

    /// The wrap that holds `[va, end)` whole, if a lookup of its page in `epoch` found it.
    #[inline]
    pub(super) fn get(&self, va: u64, end: u64, epoch: u64) -> Option<Found> {
        let line = Self::line(va);
        self.0[line..line + 2].iter().find_map(|Slot(w)| {
            let written = w[0].load(Ordering::Acquire);
            if written & 1 != 0 || w[1].load(Ordering::Relaxed) != epoch {
                return None;
            }
            let [start, to, base_offset, base_gpu, handle, last] = std::array::from_fn(|i| w[i + 2].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if w[0].load(Ordering::Relaxed) != written || va < start || end > to {
                return None;
            }
            let id = (last & ((1 << ID_BITS) - 1)) as u32;
            Some(Found { start, end: to, base_offset, base_gpu, handle, id: id.checked_sub(1), wrap_id: last >> ID_BITS })
        })
    }

    /// Keeps what a lookup of `va` found in `epoch`, read before the lookup.
    pub(super) fn put(&self, va: u64, epoch: u64, f: &Found) {
        let id = f.id.map_or(0, |id| u64::from(id) + 1);
        if epoch == 0 || id >> ID_BITS != 0 || f.wrap_id >> (64 - ID_BITS) != 0 {
            return;
        }
        let line = Self::line(va);
        // The place of an older epoch, else the one written less.
        let [a, b] = [&self.0[line].0, &self.0[line + 1].0];
        let old = |w: &[AtomicU64; 8]| w[1].load(Ordering::Relaxed) != epoch;
        let w = if old(a) || !old(b) && a[0].load(Ordering::Relaxed) <= b[0].load(Ordering::Relaxed) { a } else { b };
        let written = w[0].load(Ordering::Relaxed);
        if written & 1 != 0 || w[0].compare_exchange(written, written | 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            return;
        }
        fence(Ordering::Release);
        for (word, value) in w[1..].iter().zip([epoch, f.start, f.end, f.base_offset, f.base_gpu, f.handle, f.wrap_id << ID_BITS | id]) {
            word.store(value, Ordering::Relaxed);
        }
        w[0].store(written + 2, Ordering::Release);
    }
}

/// The process's.
pub(super) fn shared() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(Table::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(page: u64, salt: u64) -> Found {
        let start = page << 16;
        Found { start, end: start + 0x10000, base_offset: salt * 3, base_gpu: start ^ salt << 40, handle: salt * 7, id: (salt % 5 != 0).then_some(salt as u32 & 0x3ffff), wrap_id: salt }
    }

    #[test]
    fn what_was_found_is_found_again_in_its_epoch_and_range() {
        let t = Table::new();
        let f = of(0x7fff_1234, 11);
        assert_eq!(t.get(f.start + 8, f.start + 16, 3), None);
        t.put(f.start + 8, 3, &f);
        assert_eq!(t.get(f.start + 400, f.end, 3), Some(f));
        assert_eq!(t.get(f.start + 400, f.end + 1, 3), None, "past its end");
        assert_eq!(t.get(f.start + 8, f.start + 16, 4), None, "a wrap moved");
        assert_eq!(t.get(f.start + 8, f.start + 16, 2), None);
        // Another of the same page, of a later epoch, takes its place or the one beside it.
        let g = Found { id: None, ..of(0x7fff_1234, 12) };
        t.put(g.start, 4, &g);
        assert_eq!(t.get(g.start, g.end, 4), Some(g));
        // An instance too large to be said is not kept.
        let big = Found { wrap_id: 1 << 44, ..of(9, 1) };
        t.put(big.start, 4, &big);
        assert_eq!(t.get(big.start, big.end, 4), None);
    }

    /// Threads that write and read the same few places: whatever is read is one that was written, whole.
    #[test]
    fn what_is_read_was_written_whole() {
        let t = Table::new();
        let pages: Vec<u64> = (0..1u64 << 20).filter(|p| Table::line(p << 16) == 64).take(6).collect();
        assert_eq!(pages.len(), 6);
        let hits = AtomicU64::new(0);
        std::thread::scope(|s| {
            for k in 0..4u64 {
                let (t, pages, hits) = (&t, &pages, &hits);
                s.spawn(move || {
                    for n in 0..60_000u64 {
                        let page = pages[((n * 7 + k) % 6) as usize];
                        if n % 3 == 0 {
                            t.put(page << 16, 1 + n % 2, &of(page, 1 + (n * 4 + k) % 1000));
                        }
                        // Its own of just now as well, so that there are always some to find.
                        if let Some(f) = t.get(page << 16, (page << 16) + 16, 1 + n % 2) {
                            assert_eq!(f, of(page, f.wrap_id));
                            hits.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        assert!(hits.into_inner() > 1000);
    }
}
