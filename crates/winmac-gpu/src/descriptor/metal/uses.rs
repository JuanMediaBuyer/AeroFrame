//! mac: which chunks of a heap may name a wrap, kept as bits by the heap itself (`WINMAC_METAL_LEAN_SYNC`; off).
//!
//! When a wrap goes, every slot made from it is forgotten ([`super::forget_uses_batch`]), and only the chunks that ever
//! named it are looked at. Until now a map for the whole process held them: 64 locks, each over the wraps' sets of
//! chunks, and every slot whose chunk had not named its wrap lately took one. The title names some 24,000 wraps in no
//! order, and a chunk remembered eight, so that was nearly every slot, from all the threads of a sync at once. Measured
//! on an M5 with the game's settings (`fast::tests::timing`, 200 wraps): 63 ns a slot of thread time with one thread, 80
//! with four, 124 with six; 25, 30 and 35 where eight wraps are all there is. In processes of their own, six threads
//! lose nothing.
//!
//! Here each chunk has a row of bits, one for every wrap id modulo [`BUCKETS`]. Naming a wrap sets its bit, and where it
//! is set already, which is the rule, only reads it: no lock, nothing shared is written. A bit may stand for several
//! wraps, and stays when its slot is written again, so a row names too much, never too little: a chunk is looked at once
//! more, slot by slot, by what the slots hold. That look makes the chunk's row anew.
//!
//! Rows are written holding `memory::BUILDING.read()`, with the slot, and looked at and made anew holding it for writing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Bits a row: some 24,000 wraps live at a time.
const BUCKETS: usize = 1 << 14;
pub(super) const WORDS: usize = BUCKETS / 64;

#[repr(align(128))]
struct Alone<T>(T);

/// A line of its own: every slot written asks.
static ON: Alone<AtomicBool> = Alone(AtomicBool::new(false));

/// Whether wraps are noted here, as the last present left it.
#[inline]
pub(crate) fn on() -> bool {
    ON.0.load(Ordering::Relaxed)
}

/// Whether heaps have rows at all: the switch is set, to anything but off.
pub(crate) fn wanted() -> bool {
    static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(test) || *SET.get_or_init(|| std::env::var("WINMAC_METAL_LEAN_SYNC").is_ok_and(|v| !matches!(v.trim(), "" | "0")))
}

/// Once a present: whose turn it is.
#[cfg(windows)]
pub(crate) fn frame() {
    static SIDE: crate::metal::letgo::Sided = crate::metal::letgo::Sided::new("WINMAC_METAL_LEAN_SYNC", "lean", "");
    if wanted() {
        let on = SIDE.frame();
        if on != self::on() {
            ON.0.store(on, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
pub(crate) fn force(on: bool) {
    ON.0.store(on, Ordering::Relaxed);
}

/// Wrap ids are counted up, so their low bits spread them evenly.
#[inline]
fn place(wrap_id: u64) -> (usize, u64) {
    let bucket = wrap_id as usize & (BUCKETS - 1);
    (bucket >> 6, 1 << (bucket & 63))
}

/// Wraps, as the bits that stand for them.
pub(super) struct Wanted(Vec<(usize, u64)>);

impl Wanted {
    pub(super) fn new(wrap_ids: &[u64]) -> Self {
        let mut words: Vec<(usize, u64)> = wrap_ids.iter().map(|&id| place(id)).collect();
        words.sort_unstable();
        words.dedup_by(|b, a| a.0 == b.0 && { a.1 |= b.1; true });
        Self(words)
    }
}

/// A row being made: what a chunk's slots name now.
pub(super) struct Row(Box<[u64; WORDS]>);

impl Row {
    pub(super) fn new() -> Self {
        Self(Box::new([0; WORDS]))
    }

    #[inline]
    pub(super) fn add(&mut self, wrap_id: u64) {
        let (word, bit) = place(wrap_id);
        self.0[word] |= bit;
    }
}

/// A heap's rows, and which bits any of them ever set.
pub(super) struct UseBits {
    rows: Box<[AtomicU64]>,
    any: Box<[AtomicU64]>,
}

impl UseBits {
    pub(super) fn new(chunks: usize) -> Self {
        let zeros = |n: usize| (0..if wanted() { n } else { 0 }).map(|_| AtomicU64::new(0)).collect();
        Self { rows: zeros(chunks * WORDS), any: zeros(WORDS) }
    }

    /// Chunk `chunk` names `wrap_id`, holding `BUILDING.read()`. False: there are no rows.
    #[inline]
    pub(super) fn note(&self, chunk: u32, wrap_id: u64) -> bool {
        let (word, bit) = place(wrap_id);
        let Some(row) = self.rows.get(chunk as usize * WORDS + word) else { return false };
        if row.load(Ordering::Relaxed) & bit == 0 {
            row.fetch_or(bit, Ordering::Relaxed);
            if self.any[word].load(Ordering::Relaxed) & bit == 0 {
                self.any[word].fetch_or(bit, Ordering::Relaxed);
            }
        }
        true
    }

    /// The chunks that may name one of `wanted`, added to `out`, holding `BUILDING.write()`.
    pub(super) fn chunks(&self, wanted: &Wanted, out: &mut Vec<u32>) {
        if self.rows.is_empty() {
            return;
        }
        let here: Vec<(usize, u64)> = wanted
            .0
            .iter()
            .map(|&(word, bits)| (word, bits & self.any[word].load(Ordering::Relaxed)))
            .filter(|&(_, bits)| bits != 0)
            .collect();
        if here.is_empty() {
            return;
        }
        let had = out.len();
        for (chunk, row) in self.rows.chunks_exact(WORDS).enumerate() {
            if here.iter().any(|&(word, bits)| row[word].load(Ordering::Relaxed) & bits != 0) {
                out.push(chunk as u32);
            }
        }
        if out.len() == had {
            for (word, bits) in here {
                self.any[word].fetch_and(!bits, Ordering::Relaxed);
            }
        }
    }

    /// Chunk `chunk` names what `row` has and nothing else, holding `BUILDING.write()`.
    pub(super) fn replace(&self, chunk: u32, row: &Row) {
        let at = chunk as usize * WORDS;
        let Some(rows) = self.rows.get(at..at + WORDS) else { return };
        for (has, &is) in rows.iter().zip(row.0.iter()) {
            if has.load(Ordering::Relaxed) != is {
                has.store(is, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(b: &UseBits, ids: &[u64]) -> Vec<u32> {
        let mut out = Vec::new();
        b.chunks(&Wanted::new(ids), &mut out);
        out
    }

    #[test]
    fn a_noted_wrap_is_found_in_its_chunks_until_the_row_is_made_anew() {
        let b = UseBits::new(5);
        for (chunk, id) in [(0, 7), (3, 7), (4, 8), (4, 7 + BUCKETS as u64)] {
            assert!(b.note(chunk, id));
        }
        // Chunk 4 names another wrap of the same bit: looked at too.
        assert_eq!(found(&b, &[7]), [0, 3, 4]);
        assert_eq!(found(&b, &[8]), [4]);
        assert_eq!(found(&b, &[9]), [] as [u32; 0]);
        assert_eq!(found(&b, &[9, 8, 10]), [4]);
        let mut row = Row::new();
        row.add(8);
        b.replace(4, &row);
        b.replace(3, &Row::new());
        assert_eq!(found(&b, &[7]), [0]);
        assert_eq!(found(&b, &[8]), [4]);
        // Nothing past the heap's chunks.
        assert!(!b.note(5, 7));
    }

    #[test]
    fn a_bit_no_chunk_has_is_let_go_and_comes_back() {
        let b = UseBits::new(2);
        b.note(1, 70);
        b.replace(1, &Row::new());
        assert_eq!(found(&b, &[70]), [] as [u32; 0]);
        assert_eq!(b.any[1].load(Ordering::Relaxed), 0);
        b.note(0, 70);
        assert_eq!(found(&b, &[70]), [0]);
    }
}
