//! mac, `WINMAC_METAL_BARRIER_TRACK=1` (off unless set): which of the barriers between compute dispatches something
//! depends on.
//!
//! Metal's barriers are about stages: a dispatch after one waits for every dispatch before it. The title's stream has about
//! 440 a frame that reach the GPU, and the bridge adds one before each direct dispatch that changes the pipeline (about 90,
//! `WINMAC_METAL_SERIAL_COMPUTE=direct`), since the title leaves out some it needs (its exposure reads the histogram after a
//! barrier that names only where the exposure goes). Most of them order dispatches that share no memory.
//!
//! [`Order`] keeps, for one stream, the title memory its dispatches may read and may write, in two sets: `older`, those
//! that a barrier as before would come after by now, and `now`, those since the last such barrier. A dispatch needs a
//! barrier only when it conflicts with one of `older`: it may write what that one may touch, or read what it may write.
//! What cannot be told conflicts with everything it could. So of every two dispatches that were ordered before, the two are
//! ordered still, or shown to touch nothing in common that either writes; two that ran at once before may still.
//! `every_ordered_pair_that_conflicts_stays_ordered` checks that against random streams.
//!
//! The stream keeps every barrier where it was, marked [`LAZY`], and gets a [`NEED`] one where the tracker asks for it: the
//! bridge honours the one kind or the other, a submission at a time (`WINMAC_METAL_SIDES` compares them).
//!
//! What the tracker was told is checked again as the stream is submitted ([`Order::stale`]): a descriptor written since, or
//! a page the title has come to show at a second address, and the submission takes the barriers as before ([`DISTRUST`]).

use std::sync::atomic::{AtomicU64, Ordering};

type Range = (u64, u64);

/// `K_BARRIER` flags (`tools/metal/bridge/mtl4-cmd-submit.h`). `LAZY`: its order between dispatches is left to the
/// tracker's. `NEED`: the tracker's, nothing where the bridge does not track. `DISTRUST`: no barrier, the rest of the
/// submission is not tracked.
pub(crate) const LAZY: u64 = 1 << 9;
pub(crate) const NEED: u64 = 1 << 10;
pub(crate) const DISTRUST: u64 = 1 << 11;

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("WINMAC_METAL_BARRIER_TRACK").is_ok_and(|v| matches!(v.trim(), "1" | "sides"));
        if on {
            tracing::info!("WINMAC_METAL_BARRIER_TRACK: a dispatch waits for those before it whose memory it shares, not for all of them");
        }
        on
    })
}

/// Whether compute program `hash` (its 16 digits) takes every table descriptor from a place its metadata lists
/// (`WINMAC_METAL_BARRIER_TABLES=<file>`, made by `tools/metal/fixed-tables`). One that computes the place lists the first of
/// a range alone, and nothing else says so: without the list, or outside it, a program with tables may touch anything.
pub(crate) fn cleared(hash: u64) -> bool {
    static LIST: std::sync::OnceLock<std::collections::HashSet<u64>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let file = std::env::var("WINMAC_METAL_BARRIER_TABLES").unwrap_or_default();
        let text = if file.is_empty() { String::new() } else { std::fs::read_to_string(&file).unwrap_or_default() };
        // A replacement has its program's name and other code.
        let list: std::collections::HashSet<u64> = listed(&text).into_iter().filter(|h| !crate::shader_replace::names(&format!("{h:016x}"))).collect();
        tracing::info!(programs = list.len(), file, "WINMAC_METAL_BARRIER_TABLES: the programs whose table descriptors are known; any other counts as touching all memory");
        list
    })
    .contains(&hash)
}

fn listed(text: &str) -> std::collections::HashSet<u64> {
    text.lines().map(str::trim).filter(|l| l.len() == 16).filter_map(|l| u64::from_str_radix(l, 16).ok()).collect()
}

/// The title memory a dispatch may touch; `None`: any.
#[derive(Default, Clone, Debug)]
pub(crate) struct Reach {
    pub(crate) reads: Vec<Range>,
    pub(crate) writes: Vec<Range>,
    pub(crate) any_read: bool,
    pub(crate) any_write: bool,
}

impl Reach {
    pub(crate) fn clear(&mut self) {
        self.reads.clear();
        self.writes.clear();
        (self.any_read, self.any_write) = (false, false);
    }

    fn is_empty(&self) -> bool {
        !self.any_read && !self.any_write && self.reads.is_empty() && self.writes.is_empty()
    }

    fn does_write(&self) -> bool {
        self.any_write || !self.writes.is_empty()
    }

    /// Whether the two have to stay in order, put plainly: what [`Seen::conflicts`] answers.
    #[cfg(test)]
    fn conflicts(&self, other: &Reach) -> bool {
        let hit = |a: &[Range], b: &[Range]| a.iter().any(|&(s, e)| b.iter().any(|&(t, f)| s < f && t < e));
        if self.is_empty() || other.is_empty() || !(self.does_write() || other.does_write()) {
            return false;
        }
        self.any_write
            || other.any_write
            || self.any_read && other.does_write()
            || other.any_read && self.does_write()
            || hit(&self.writes, &other.writes)
            || hit(&self.writes, &other.reads)
            || hit(&self.reads, &other.writes)
    }
}

/// Ranges, with a bit for each 1 MiB of memory they lie in, by its address modulo 512 MiB: most questions end there.
#[derive(Default, Debug)]
struct Ranges {
    all: Vec<Range>,
    cells: [u64; 8],
}

impl Ranges {
    /// The words of `cells` a range's bits are in, and the bits. One of 64 MiB or more: every bit.
    fn bits((start, end): Range) -> impl Iterator<Item = (usize, u64)> {
        let (first, last) = (start >> 20, (end.max(start + 1) - 1) >> 20);
        let whole = last - first >= 64;
        (0..if whole { 8 } else { last - first + 1 }).map(move |i| {
            if whole { (i as usize, u64::MAX) } else { ((first + i) as usize >> 6 & 7, 1 << (first + i & 63)) }
        })
    }

    fn clear(&mut self) {
        self.all.clear();
        self.cells = [0; 8];
    }

    fn meets(&self, r: Range) -> bool {
        Self::bits(r).any(|(word, bits)| self.cells[word] & bits != 0) && self.all.iter().any(|&(s, e)| r.0 < e && s < r.1)
    }

    fn add(&mut self, r: Range) {
        let known = Self::bits(r).all(|(word, bits)| self.cells[word] & bits == bits) && self.all.contains(&r);
        if !known {
            Self::bits(r).for_each(|(word, bits)| self.cells[word] |= bits);
            self.all.push(r);
        }
    }
}

/// What a number of dispatches may have touched.
#[derive(Default, Debug)]
struct Seen {
    reads: Ranges,
    writes: Ranges,
    any_read: bool,
    any_write: bool,
}

impl Seen {
    fn clear(&mut self) {
        self.reads.clear();
        self.writes.clear();
        (self.any_read, self.any_write) = (false, false);
    }

    fn does_write(&self) -> bool {
        self.any_write || !self.writes.all.is_empty()
    }

    fn is_empty(&self) -> bool {
        !self.does_write() && !self.any_read && self.reads.all.is_empty()
    }

    fn conflicts(&self, r: &Reach) -> bool {
        if self.is_empty() || r.is_empty() || !(self.does_write() || r.does_write()) {
            return false;
        }
        self.any_write
            || r.any_write
            || self.any_read && r.does_write()
            || r.any_read && self.does_write()
            || r.writes.iter().any(|&w| self.writes.meets(w) || self.reads.meets(w))
            || r.reads.iter().any(|&w| self.writes.meets(w))
    }

    fn add(&mut self, reads: &[Range], writes: &[Range], any_read: bool, any_write: bool) {
        self.any_read |= any_read;
        self.any_write |= any_write;
        // More than is worth walking: anything.
        self.any_read |= !self.any_read && self.reads.all.len() + reads.len() > MOST;
        self.any_write |= !self.any_write && self.writes.all.len() + writes.len() > MOST;
        if self.any_read { self.reads.clear() } else { reads.iter().for_each(|r| self.reads.add(*r)) }
        if self.any_write { self.writes.clear() } else { writes.iter().for_each(|r| self.writes.add(*r)) }
    }
}

/// Ranges a set keeps.
const MOST: usize = 256;

/// One stream's dispatches since the last point of order.
#[derive(Debug)]
pub(crate) struct Order {
    older: Seen,
    now: Seen,
    pipeline: u64,
    /// The descriptors the reaches came from: heap, slot and the view's key (`crate::descriptor::metal`).
    slots: Vec<(usize, u32, u64)>,
    shown: u64,
}

impl Default for Order {
    fn default() -> Self {
        // What ran before the stream is not known, and a barrier marked lazy may have stood at its end.
        let any = Seen { any_read: true, any_write: true, ..Default::default() };
        Self { older: any, now: Seen::default(), pipeline: 0, slots: Vec::new(), shown: u64::MAX }
    }
}

impl Order {
    /// Where a barrier stood before: what is in `now` comes to be `older`.
    fn turn(&mut self) {
        if !self.now.is_empty() {
            let now = &self.now;
            self.older.add(&now.reads.all, &now.writes.all, now.any_read, now.any_write);
            self.now.clear();
        }
    }

    /// A barrier of the title's between dispatches, recorded [`LAZY`].
    pub(crate) fn lazy(&mut self) {
        self.turn();
    }

    /// A point of order: a barrier the bridge always honours, or a compute encoder's end.
    pub(crate) fn point(&mut self) {
        self.older.clear();
        self.now.clear();
    }

    /// Any other command, which may be compute work of the bridge's own: whether it needs a barrier before it.
    pub(crate) fn other(&mut self) -> bool {
        let need = !self.older.is_empty();
        if need {
            self.point();
        }
        self.now.any_read = true;
        self.now.any_write = true;
        self.pipeline = 0;
        need
    }

    /// A dispatch: whether it needs a barrier before it. `indirect`: the bridge adds none of its own before those.
    pub(crate) fn dispatch(&mut self, pipeline: u64, indirect: bool, reach: &Reach) -> bool {
        let before = !indirect && self.pipeline != pipeline;
        if before {
            self.turn();
        }
        let need = self.older.conflicts(reach);
        COUNTS[0].fetch_add(1, Ordering::Relaxed);
        COUNTS[1].fetch_add(u64::from(!self.older.is_empty()), Ordering::Relaxed);
        COUNTS[2].fetch_add(u64::from(need), Ordering::Relaxed);
        if need {
            COUNTS[3].fetch_add(u64::from(reach.any_read || reach.any_write), Ordering::Relaxed);
            COUNTS[4].fetch_add(u64::from(self.older.any_read || self.older.any_write), Ordering::Relaxed);
            self.point();
        }
        self.pipeline = pipeline;
        self.now.add(&reach.reads, &reach.writes, reach.any_read, reach.any_write);
        need
    }

    pub(crate) fn from_slot(&mut self, heap: usize, slot: u32, key: u64) {
        // The same table is bound for dispatch after dispatch.
        let n = self.slots.len();
        if !self.slots[n.saturating_sub(24)..].contains(&(heap, slot, key)) {
            self.slots.push((heap, slot, key));
        }
    }

    /// Told as its first reach is made, before any page is asked about.
    pub(crate) fn shown(&mut self, now: u64) {
        if self.shown == u64::MAX {
            self.shown = now;
        }
    }

    /// Whether what the tracker was told no longer holds: `key` is what a heap's slot holds now, `shown` how often a page
    /// came to be shown at another address so far.
    pub(crate) fn stale(&self, shown: u64, key: impl Fn(usize, u32) -> u64) -> bool {
        self.shown != u64::MAX && self.shown != shown || self.slots.iter().any(|&(heap, slot, k)| key(heap, slot) != k)
    }
}

/// Dispatches; those a barrier stood before; those that need one, those of them whose own reach is not all known, and
/// those that come after one whose reach is not. Streams submitted, and those not as they were recorded.
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub(crate) fn submitted(stale: bool) {
    COUNTS[5].fetch_add(1, Ordering::Relaxed);
    COUNTS[6].fetch_add(u64::from(stale), Ordering::Relaxed);
}

/// A dispatch of a program that is not [`cleared`].
pub(crate) fn uncleared() {
    COUNTS[7].fetch_add(1, Ordering::Relaxed);
}

/// Told every so many frames.
pub(crate) fn log(frames: f64) {
    if !on() {
        return;
    }
    let [all, before, need, own, others, streams, stale, uncleared] = std::array::from_fn(|i| COUNTS[i].swap(0, Ordering::Relaxed) as f64 / frames.max(1.0));
    tracing::info!(
        "barriers tracked, a frame: {all:.0} dispatches, {before:.0} with one before them, {need:.0} that need it ({own:.0} of a \
         reach not known, {others:.0} after such a one; {uncleared:.0} of programs not in the list); {streams:.0} streams, {stale:.2} changed since they were recorded"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u64);
    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % n
        }
    }

    fn some(r: &mut Random) -> Reach {
        let mut ranges = |most: u64| -> Vec<Range> {
            (0..r.below(most + 1)).map(|_| { let s = r.below(60); (s, s + 1 + r.below(6)) }).collect()
        };
        let (reads, writes) = (ranges(3), ranges(2));
        Reach { reads, writes, any_read: r.below(9) == 0, any_write: r.below(14) == 0 }
    }

    /// Streams of dispatches, title barriers, passes and other commands, recorded in turn. `was` and `is` number the
    /// commands by how many barriers came before them, with the barriers as before and with the tracker's.
    #[test]
    fn every_ordered_pair_that_conflicts_stays_ordered() {
        let mut r = Random(7);
        let (mut barriers_before, mut barriers_now, mut pairs) = (0u64, 0u64, 0u64);
        for _ in 0..4000 {
            let mut seen: Vec<(Reach, u64, u64)> = Vec::new();
            let (mut was, mut is) = (0u64, 0u64);
            // The bridge's own state: the last pipeline and whether a dispatch has run since the last barrier.
            let (mut bound, mut dirty) = (0u64, false);
            for _stream in 0..1 + r.below(3) {
                let mut o = Order::default();
                for _ in 0..r.below(14) {
                    match r.below(10) {
                        0..=1 => { o.lazy(); if dirty { was += 1; dirty = false; } }
                        2 => { o.point(); was += 1; is += 1; dirty = false; }
                        3 => {
                            // One of the bridge's own commands, which waits for the title's barriers alone.
                            if o.other() { is += 1; }
                            let any = Reach { any_read: true, any_write: true, ..Default::default() };
                            check(&seen, &any, was, is, &mut pairs);
                            seen.push((any, was, is));
                            (bound, dirty) = (0, true);
                        }
                        k => {
                            let (indirect, pipeline, reach) = (k < 6, 1 + r.below(3), some(&mut r));
                            if !indirect && dirty && bound != pipeline { was += 1; barriers_before += 1; }
                            if o.dispatch(pipeline, indirect, &reach) { is += 1; barriers_now += 1; }
                            check(&seen, &reach, was, is, &mut pairs);
                            seen.push((reach, was, is));
                            (bound, dirty) = (pipeline, true);
                        }
                    }
                }
            }
        }
        assert!(pairs > 20_000, "{pairs}");
        assert!(barriers_now > 1000 && barriers_before > 1000);

        fn check(seen: &[(Reach, u64, u64)], reach: &Reach, was: u64, is: u64, pairs: &mut u64) {
            for (before, w, i) in seen {
                if *w < was && before.conflicts(reach) {
                    assert!(*i < is, "{before:?} and {reach:?} were ordered");
                    *pairs += 1;
                }
            }
        }
    }

    #[test]
    fn the_list_takes_whole_names_only() {
        let l = listed("000113cc1e1aa543\r\n d511f57ab09c0a90 \n# note\nd511f57ab09c0a9\nzz11f57ab09c0a90\n\n");
        assert_eq!(l, [0x0001_13cc_1e1a_a543, 0xd511_f57a_b09c_0a90].into_iter().collect());
        assert!(listed("").is_empty() && !cleared(1));
    }

    #[test]
    fn the_cells_never_hide_a_meeting() {
        let mut r = Random(3);
        let mut met = 0;
        for _ in 0..20_000 {
            let mut range = || { let s = r.below(1 << 31); (s, s + 1 + (r.below(1 << 27) >> r.below(27))) };
            let mut set = Seen::default();
            let (reads, writes) = ([range(), range(), range()], [range(), range()]);
            set.add(&reads, &writes, false, false);
            let (asked, plain) = (Reach { reads: vec![range()], writes: vec![range()], ..Default::default() }, Reach { reads: reads.to_vec(), writes: writes.to_vec(), ..Default::default() });
            assert_eq!(set.conflicts(&asked), plain.conflicts(&asked), "{asked:?} {plain:?}");
            met += u32::from(set.conflicts(&asked));
        }
        assert!((500..19_500).contains(&met), "{met}");
    }

    fn reads(r: Range) -> Reach { Reach { reads: vec![r], ..Default::default() } }
    fn writes(r: Range) -> Reach { Reach { writes: vec![r], ..Default::default() } }

    #[test]
    fn each_hazard_asks_for_a_barrier_and_reads_do_not() {
        let (a, b) = ((0x1000, 0x2000), (0x1800, 0x1900));
        for (first, then, need) in [
            (writes(a), reads(b), true),   // read after write
            (reads(a), writes(b), true),   // write after read
            (writes(a), writes(b), true),  // write after write
            (reads(a), reads(b), false),
            (writes(a), reads((0x2000, 0x3000)), false),
            (Reach { any_read: true, ..Default::default() }, writes(b), true),
            (Reach { any_read: true, ..Default::default() }, reads(b), false),
            (Reach { any_write: true, ..Default::default() }, reads(b), true),
            (reads(a), Reach { any_read: true, ..Default::default() }, false),
            (writes(a), Reach { any_read: true, ..Default::default() }, true),
        ] {
            let mut o = Order::default();
            assert!(o.dispatch(1, false, &first), "a stream's first waits for the one before");
            assert_eq!(o.dispatch(2, false, &then), need, "{first:?} then {then:?}");
            // Of the same pipeline, with no barrier of the title's: at once, as before. With one: ordered.
            let mut o = Order::default();
            o.dispatch(1, false, &first);
            assert!(!o.dispatch(1, false, &then));
            let mut o = Order::default();
            o.dispatch(1, false, &first);
            o.lazy();
            assert_eq!(o.dispatch(1, false, &then), need);
        }
    }

    #[test]
    fn one_left_out_still_counts_for_the_next() {
        let mut o = Order::default();
        o.dispatch(1, false, &writes((0, 16)));
        assert!(!o.dispatch(2, false, &writes((16, 32))));
        assert!(o.dispatch(3, true, &reads((0, 4))), "an indirect one, which counted on the barrier before the second");
        assert!(!o.other(), "nothing owed");
        o.lazy();
        assert!(o.other());
    }

    #[test]
    fn a_changed_descriptor_or_a_page_shown_twice_since_is_stale() {
        let mut o = Order::default();
        assert!(!o.stale(5, |_, _| 0));
        o.shown(5);
        o.from_slot(1, 2, 77);
        o.from_slot(1, 2, 77);
        assert_eq!(o.slots.len(), 1);
        assert!(!o.stale(5, |_, _| 77));
        assert!(o.stale(5, |_, _| 78));
        assert!(o.stale(6, |_, _| 77));
    }
}
