//! mac (`WINMAC_METAL_UPLOAD_NEAR`; off unless set, on in the 16 GB Air's profile): who reads and detiles a submission's changed textures.
//!
//! The global pool did it all while the submitting thread slept ([`Way::Pool`]). In play most of that time was not the
//! work: 9 of 23 dirty textures a frame had other bytes, and the time hardly followed their number. It was the way to
//! sleep and back, and the wait for eight threads to get a core beside the title's own.
//!
//! With the switch, and with `WINMAC_METAL_UPLOAD_AHEAD`, which leaves little to it, the submitting thread works too and takes what no helper has begun ([`Way::Shared`]); where there is
//! little to read it wakes nobody ([`Way::Alone`]). The parts are balanced by the bytes to read, not by the textures'
//! sizes: one changed page of a large texture is little work. The same bytes are uploaded in every way.

use super::*;
use winmac_formats::texture::{Error as LayoutError, Layout};

pub(super) static SIDE: crate::metal::letgo::Sided = crate::metal::letgo::Sided::new("WINMAC_METAL_UPLOAD_NEAR", "near", "");

/// Up to this many bytes to read the submitting thread does alone.
pub(super) const ALONE: usize = 768 << 10;

/// Beyond that, about as many bytes a part. In the city of 30 December a submission read 2 MiB in seven parts, 2.6 ms of
/// work in all, and the submitting thread waited 5.4 ms for it: with 15 threads ready and no core for them, each helper
/// woken is one more in that queue, and the last one still at its part is waited for.
const EACH: usize = 512 << 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    Pool,
    Shared,
    Alone,
}

pub(super) fn way(work: &[DirtyWork]) -> Way {
    if !SIDE.on() && !super::ahead::SIDE.on() {
        Way::Pool
    } else if work.iter().map(bytes).sum::<usize>() <= ALONE {
        Way::Alone
    } else {
        Way::Shared
    }
}

/// The bytes a texture's refresh reads at least: its changed pages, or all of it the first time.
pub(super) fn bytes(dw: &DirtyWork) -> usize {
    let whole = dw.tex.layout.as_ref().map_or(0, |l| l.size as usize);
    if dw.tried && dw.tracked { dw.copy.iter().map(|&(from, to)| to - from).sum::<usize>().min(whole) } else { whole }
}

/// The parts of a [`Way::Shared`] reading, the submitting thread's own among them; at most `most`.
pub(super) fn parts(work: &[DirtyWork], most: usize) -> usize {
    parts_of(work.iter().map(bytes).sum(), most)
}

fn parts_of(bytes: usize, most: usize) -> usize {
    bytes.div_ceil(EACH).max(2).min(most)
}

/// The whole of a flat level of `height` rows and more than [`ALONE`] bytes, detiled as the readings are: in bands, which
/// this thread does itself as far as no helper has begun them. The global pool did every level from 512 KiB on in four
/// bands while the thread slept, so that a submission reading alone or with others still waited for sleepers.
pub(super) fn level(layout: &Layout, tiled: &[u8], (mip, slice): (u32, u32), linear: &mut [u8], row: usize, height: u32) -> Result<(), LayoutError> {
    let rows = (height.div_ceil(parts_of(linear.len(), 4) as u32) + 1) & !1;
    let whole = Level { layout, tiled, linear: linear.as_mut_ptr(), len: linear.len() };
    let bands = height.div_ceil(rows) as usize;
    // `run` returns, or unwinds, after every band it handed out has ended, so what `whole` points to outlives them.
    let done = assist::global().run(bands, move |band| {
        let whole = &whole;
        let from = band as u32 * rows;
        let to = (from + rows).min(height);
        let at = from as usize * row;
        let end = if to == height { whole.len } else { to as usize * row };
        assert!(at <= end && end <= whole.len);
        // SAFETY: the level's memory, which lives through `run`; each band is run once and has rows of its own.
        let (layout, tiled, out) = unsafe { (&*whole.layout, &*whole.tiled, std::slice::from_raw_parts_mut(whole.linear.add(at), end - at)) };
        layout.detile_rows_band(tiled, mip, slice, out, row, from..to)
    });
    done.into_iter().collect()
}

struct Level {
    layout: *const Layout,
    tiled: *const [u8],
    linear: *mut u8,
    len: usize,
}

// SAFETY: `layout` and `tiled` are only read, and `linear` is written in bands that do not overlap (`level`).
unsafe impl Send for Level {}
// SAFETY: as above.
unsafe impl Sync for Level {}

pub(super) fn texels(dw: &DirtyWork) -> usize {
    let t = &dw.tex;
    t.width.max(1) as usize * t.height.max(1) as usize * t.depth_or_layers.max(1) as usize
}

/// The places of `work` in `count` parts of about the same `cost`: the dearest first, each to the part with least.
pub(super) fn buckets(work: &[DirtyWork], count: usize, cost: impl Fn(&DirtyWork) -> usize) -> Vec<Vec<usize>> {
    shares(&work.iter().map(cost).collect::<Vec<_>>(), count)
}

fn shares(costs: &[usize], count: usize) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..costs.len()).collect();
    order.sort_by_key(|&at| std::cmp::Reverse(costs[at]));
    let mut parts = vec![Vec::new(); count];
    let mut loads = vec![0usize; count];
    for at in order {
        let least = (0..count).min_by_key(|&p| loads[p]).unwrap_or(0);
        parts[least].push(at);
        loads[least] = loads[least].saturating_add(costs[at].max(1));
    }
    parts
}

/// Of the submissions' reading since the last [`line`]: times, textures, those never read before; bytes to read, of the
/// latter, uploaded; parts, ns in them together, ns of the longest of each time, ns until the first of each began; then
/// the textures that the table no longer has (the title let go of them, or they were made again: only a heap slot nobody
/// wrote since still shows them) and their bytes to read. How much of the reading that is was never seen in play.
static SPENT: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

/// All textures read since the start, for [`Cost`].
static READ: AtomicU64 = AtomicU64::new(0);

fn count(which: usize, n: u64) {
    SPENT[which].fetch_add(n, Ordering::Relaxed);
}

/// One reading's clock: how long its parts take and wait.
#[derive(Clone)]
pub(super) struct Spent(Arc<(std::time::Instant, AtomicU64, AtomicU64)>);

pub(super) struct Part<'a>(&'a Spent, std::time::Instant);

impl Spent {
    pub(super) fn new(work: &[DirtyWork]) -> Self {
        let new = || work.iter().filter(|dw| !dw.tried);
        let gone = || work.iter().filter(|dw| dw.tex.is_evicted());
        READ.fetch_add(work.len() as u64, Ordering::Relaxed);
        count(0, 1);
        count(1, work.len() as u64);
        count(10, gone().count() as u64);
        count(11, gone().map(bytes).sum::<usize>() as u64);
        count(2, new().count() as u64);
        count(3, work.iter().map(bytes).sum::<usize>() as u64);
        count(4, new().map(bytes).sum::<usize>() as u64);
        Self(Arc::new((std::time::Instant::now(), AtomicU64::new(0), AtomicU64::new(u64::MAX))))
    }

    /// A part begins; it ends when this is dropped.
    pub(super) fn part(&self) -> Part<'_> {
        self.0.2.fetch_min(self.0.0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        Part(self, std::time::Instant::now())
    }

    /// All parts are done, with this many bytes to upload.
    pub(super) fn uploaded(self, bytes: u64) {
        count(5, bytes);
        count(8, self.0.1.load(Ordering::Relaxed));
        count(9, self.0.2.load(Ordering::Relaxed));
    }
}

impl Drop for Part<'_> {
    fn drop(&mut self) {
        let ns = self.1.elapsed().as_nanos() as u64;
        self.0.0.1.fetch_max(ns, Ordering::Relaxed);
        count(6, 1);
        count(7, ns);
    }
}

/// A frame's part of [`SPENT`] since the last call; `None`: nothing was read.
pub(crate) fn line(frames: f64) -> Option<String> {
    let c: [f64; 12] = std::array::from_fn(|i| SPENT[i].swap(0, Ordering::Relaxed) as f64 / frames.max(1.0));
    let mib = |b: f64| b / 1048576.0;
    (c[0] > 0.0).then(|| {
        format!(
            "metal uploads' reading, a frame: {:.2} times, {:.1} textures ({:.1} for the first time), {:.2} MiB to read ({:.2} of those), {:.2} MiB uploaded; {:.1} parts of {:.2} ms together, the longest {:.2} ms, the first begun after {:.3} ms; {:.1} of the textures, {:.2} MiB, were let go of or made again since",
            c[0], c[1], c[2], mib(c[3]), mib(c[4]), mib(c[5]), c[6], c[7] / 1e6, c[8] / 1e6, c[9] / 1e6, c[10], mib(c[11])
        )
    })
}

/// Textures to read in a frame from which it is one of a streaming stretch: 7.5 a frame in the calm of air-1226-161515, 13
/// to 39 on average in the heavier stretches of its streaming.
const MANY: u64 = 10;

/// What a turn's uploads cost the submitting thread, and its frames with [`MANY`] textures apart: they are the fewer,
/// and a turn's mean hides them (`sides.py --near` reads the lines).
#[derive(Default)]
struct Cost {
    turn: Option<(u32, bool)>,
    /// When the turn began, and the last present with the totals as they stood.
    began: std::time::Duration,
    last: Option<(std::time::Duration, u64, u64)>,
    /// Of all the turn's frames and of those with many: how many, ns of uploads, ns from present to present.
    sums: [[u64; 3]; 2],
}

impl Cost {
    /// Frames of the turn before are still under way at its start, as in [`crate::metal::letgo::Turns`].
    const SETTLE: std::time::Duration = std::time::Duration::from_millis(750);

    /// A present `at` this time in turn `turn`, with `upload` ns of uploads and `read` textures so far. The finished
    /// turn's line at the first of the next.
    fn frame(&mut self, turn: Option<(u32, bool)>, at: std::time::Duration, upload: u64, read: u64) -> Option<String> {
        let mut line = None;
        if turn != self.turn {
            let [all, many] = self.sums;
            let ms = |ns: u64, n: u64| ns as f64 / 1e6 / n.max(1) as f64;
            line = self.turn.filter(|_| all[0] != 0).map(|(t, b)| {
                format!(
                    "near uploads: turn {t} side {}: {} frames, {:.3} ms of uploads a frame; {} with {MANY} textures to read or more, {:.3} ms of uploads, {:.3} ms a frame",
                    if b { 'B' } else { 'A' }, all[0], ms(all[1], all[0]), many[0], ms(many[1], many[0]), ms(many[2], many[0])
                )
            });
            *self = Self { turn, began: at, ..Self::default() };
        }
        if turn.is_some() && at.saturating_sub(self.began) >= Self::SETTLE {
            if let Some((then, uploaded, had)) = self.last.replace((at, upload, read)) {
                let add = [1, upload.saturating_sub(uploaded), at.saturating_sub(then).as_nanos() as u64];
                for sums in self.sums.iter_mut().take(1 + usize::from(read.saturating_sub(had) >= MANY)) {
                    sums.iter_mut().zip(add).for_each(|(sum, n)| *sum += n);
                }
            }
        }
        line
    }
}

/// For the frame's end: whose turn it is (`sides:`).
pub(crate) fn frame() {
    static COST: Mutex<Option<(std::time::Instant, Cost)>> = Mutex::new(None);
    SIDE.frame();
    let turn = SIDE.turn();
    let mut cost = COST.lock().unwrap_or_else(|e| e.into_inner());
    if turn.is_none() && cost.is_none() {
        return;
    }
    let (start, cost) = cost.get_or_insert_with(|| (std::time::Instant::now(), Cost::default()));
    if let Some(line) = cost.frame(turn, start.elapsed(), crate::metal::queue::upload_all_ns(), READ.load(Ordering::Relaxed)) {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests;
