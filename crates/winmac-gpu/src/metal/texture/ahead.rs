//! mac (`WINMAC_METAL_UPLOAD_AHEAD`; off): the once-a-frame refresh of viewed textures begun before the submission
//! that waits for it.
//!
//! [`super::refresh_viewed`] runs in the title's own submission, the first of a frame, and that submission waits until
//! every changed texture is read and detiled. In 77 minutes on a 16 GB M5 Air it was 3.9 ms a frame, 6.8 in the
//! heaviest fifth, and each of its milliseconds went with 0.9 ms of idle GPU. The write watch knows a texture changed
//! long before that: here a thread of its own reads what changed so far at each time in [`WHEN`] of the way to the next
//! refresh, and the refresh finds only what was written since the last of them. What is left is mostly little, so with
//! this on the submitting thread does it with whoever is free, or alone ([`near`](super::near)).
//!
//! **What stays as it was:** which bytes the GPU sees, and when. A pass takes a texture's written pages as the refresh
//! does (guarded again first, then read), so a write after that makes them dirty again and the refresh uploads them
//! once more. Its uploads are only recorded: the next submission, whichever it is, puts them in front of itself
//! ([`collect`]), so nothing the GPU writes later can be overwritten by them. A submission or a copy
//! ([`settle`]) that comes while a pass runs ends it after the textures in hand; the rest is left to the refresh, and
//! no pass starts before that is over ([`Hold`]): it would take a texture the submission is about to look at.
//! Memory the watch does not track is left to it as well: a later write there would be missed.
//!
//! The same work is done, earlier and on another thread, plus a scan a pass. Whether frames get shorter is for a
//! session to show (`sides:<seconds a turn>,<start>,<length>`).

use std::sync::{Condvar, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::*;

pub(crate) static SIDE: crate::metal::letgo::Sided = crate::metal::letgo::Sided::new("WINMAC_METAL_UPLOAD_AHEAD", "ahead", "");

/// Passes begin this far into the time from one refresh to the next (the shorter of the last two).
const WHEN: [f32; 2] = [0.55, 0.85];
/// Textures in hand at once, and their tiled bytes: what a submission may have to wait for.
const TOGETHER: usize = 4;
const TOGETHER_BYTES: usize = 6 << 20;

/// What a pass read: uploads to record, the memory they copy from, and the textures, kept until they are queued.
#[derive(Default)]
pub(super) struct Found {
    cmds: Vec<UploadCmd>,
    staging: Vec<Staging>,
    of: Vec<Arc<MetalTexture>>,
}

/// While it lives no pass starts.
pub(crate) struct Hold<'a>(&'a Board);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.plan().holds -= 1;
        self.0.moved.notify_all();
    }
}

/// A submission's part ([`collect`]). It must go after the submission's uploads are queued: the textures live until
/// then, and no pass starts.
pub(crate) struct Taken {
    pub(crate) staging: Vec<Staging>,
    of: Vec<Arc<MetalTexture>>,
    _hold: Hold<'static>,
}

impl Taken {
    /// Whether a pass read nothing for it.
    pub(crate) fn is_empty(&self) -> bool {
        self.of.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Idle,
    Due(Instant),
    Running,
}

struct Plan {
    step: Step,
    /// The later passes of this frame, the next one last.
    more: Vec<Instant>,
    found: Found,
    /// When the last refresh was, and how long after the one before.
    last: Option<Instant>,
    gap: Duration,
    /// The [`Hold`]s.
    holds: usize,
}

struct Board {
    plan: Mutex<Plan>,
    moved: Condvar,
    /// A submission or a copy waits: the pass ends with what it has in hand.
    stop: AtomicBool,
}

/// Passes, those ended early, textures read, those left for the refresh; ns in passes, ns submissions waited for one.
static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

fn count(which: usize, n: u64) {
    COUNTS[which].fetch_add(n, Ordering::Relaxed);
}

/// When the next passes are due after a refresh at `now`; `gap`: the time between the two refreshes before it.
fn due(now: Instant, last: Option<Instant>, gap: Duration) -> Option<([Instant; WHEN.len()], Duration)> {
    let this = now.saturating_duration_since(last?);
    // The first two refreshes, and one after a pause (a menu, a loading screen), say nothing of the next.
    let shorter = if gap.is_zero() { this } else { this.min(gap) };
    (shorter <= Duration::from_millis(250)).then(|| (WHEN.map(|w| now + shorter.mul_f32(w)), this))
}

impl Board {
    const fn new() -> Self {
        Self {
            plan: Mutex::new(Plan {
                step: Step::Idle,
                more: Vec::new(),
                found: Found { cmds: Vec::new(), staging: Vec::new(), of: Vec::new() },
                last: None,
                gap: Duration::ZERO,
                holds: 0,
            }),
            moved: Condvar::new(),
            stop: AtomicBool::new(false),
        }
    }

    fn plan(&self) -> MutexGuard<'_, Plan> {
        self.plan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A frame's refresh ended `now`: the next pass is planned if `on`.
    fn refreshed(&self, now: Instant, on: bool) {
        let mut p = self.plan();
        let next = due(now, p.last, p.gap);
        p.gap = next.map_or(Duration::ZERO, |(_, this)| this);
        p.last = Some(now);
        p.more.clear();
        if let Some((at, _)) = next.filter(|_| on) {
            p.more.extend(at.iter().rev());
        }
        if p.step == Step::Running {
            return;
        }
        p.step = p.more.pop().map_or(Step::Idle, Step::Due);
        self.moved.notify_all();
    }

    /// Waits for a pass that is due and marks it running.
    fn next(&self) {
        let mut p = self.plan();
        loop {
            p = match p.step {
                Step::Due(at) if p.holds == 0 => {
                    let left = at.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        p.step = Step::Running;
                        self.stop.store(false, Ordering::Relaxed);
                        return;
                    }
                    self.moved.wait_timeout(p, left).unwrap_or_else(PoisonError::into_inner).0
                }
                _ => self.moved.wait(p).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// The running pass is over, with `found`.
    fn done(&self, found: Found) {
        let mut p = self.plan();
        p.found.cmds.extend(found.cmds);
        p.found.staging.extend(found.staging);
        p.found.of.extend(found.of);
        p.step = p.more.pop().map_or(Step::Idle, Step::Due);
        self.moved.notify_all();
    }

    /// Waits until no pass runs, having told the one that does to end, and holds the next.
    fn quiet(&self) -> (MutexGuard<'_, Plan>, Hold<'_>) {
        let mut p = self.plan();
        p.holds += 1;
        if p.step == Step::Running {
            let began = Instant::now();
            self.stop.store(true, Ordering::Release);
            while p.step == Step::Running {
                p = self.moved.wait(p).unwrap_or_else(PoisonError::into_inner);
            }
            count(5, began.elapsed().as_nanos() as u64);
        }
        (p, Hold(self))
    }
}

static BOARD: Board = Board::new();

/// The frame's refresh ended: the next pass is planned from it.
pub(crate) fn refreshed() {
    let on = SIDE.on();
    if on {
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            let _ = std::thread::Builder::new().name("winmac upload ahead".into()).spawn(|| {
                loop {
                    BOARD.next();
                    let began = Instant::now();
                    // A pass that fails must not leave a submission waiting for it.
                    let found = std::panic::catch_unwind(|| pass(candidates(), &BOARD.stop)).unwrap_or_default();
                    count(0, 1);
                    count(4, began.elapsed().as_nanos() as u64);
                    BOARD.done(found);
                }
            });
        });
    }
    BOARD.refreshed(Instant::now(), on);
}

/// For each submission, before anything it uploads itself: what a pass read, recorded into `stream`. Ends a pass that runs.
pub(crate) fn collect(stream: &mut Stream) -> Taken {
    // Under the lock in either case: a pass that starts later sees what was marked as the GPU's before this.
    let (found, hold) = {
        let (mut plan, hold) = BOARD.quiet();
        (std::mem::take(&mut plan.found), hold)
    };
    for c in found.cmds {
        stream.upload(c.buf, c.offset, c.row, c.image, c.tex, c.mip, c.slice, c.origin, c.size);
    }
    Taken { staging: found.staging, of: found.of, _hold: hold }
}

/// Ends a running pass; what it read stays for the next submission.
pub(super) fn settle() -> Hold<'static> {
    BOARD.quiet().1
}

/// A frame's part of [`COUNTS`] since the last call; `None`: no pass ran.
pub(crate) fn line(frames: f64) -> Option<String> {
    let c: [f64; 6] = std::array::from_fn(|i| COUNTS[i].swap(0, Ordering::Relaxed) as f64 / frames.max(1.0));
    (c[0] > 0.0).then(|| {
        format!(
            "metal uploads ahead, a frame: {:.2} passes of {:.2} ms together, {:.2} ended early; {:.1} textures read, {:.1} left to the refresh; submissions waited {:.3} ms for them",
            c[0], c[4] / 1e6, c[1], c[2], c[3], c[5] / 1e6
        )
    })
}

/// The viewed textures the write watch saw written, or never read, the largest first.
fn candidates() -> Vec<Arc<MetalTexture>> {
    let finals = crate::finals::on();
    let mut out: Vec<Arc<MetalTexture>> = {
        let viewed = VIEWED.read().unwrap_or_else(|e| e.into_inner());
        let wanted = |t: &MetalTexture| {
            let changed = match t.tracked_state.load(Ordering::Relaxed) {
                1 => {
                    let bit = t.tracked_bit.load(Ordering::Relaxed);
                    !t.tried.load(Ordering::Relaxed) || bit == u32::MAX || !crate::watch::clean_bit(Some(bit))
                }
                0 => !finals,
                _ => false,
            };
            changed && t.live_slots.load(Ordering::Relaxed) != 0 && !t.gpu_written.load(Ordering::Relaxed)
        };
        viewed.iter().filter(|e| wanted(&e.tex)).map(|e| e.tex.clone()).collect()
    };
    out.sort_by_cached_key(|t| std::cmp::Reverse(bytes(t)));
    out
}

fn bytes(t: &MetalTexture) -> usize {
    t.layout.as_ref().map_or(0, |l| l.size as usize)
}

/// Reads and detiles `todo` until `stop`: pages are taken here, one texture at a time as the refresh does, and a few
/// textures at once are detiled by the pool.
fn pass(todo: Vec<Arc<MetalTexture>>, stop: &AtomicBool) -> Found {
    let mut found = Found::default();
    let mut lanes: Vec<(Vec<UploadCmd>, StagingBatch)> = (0..TOGETHER).map(|_| Default::default()).collect();
    let mut todo = todo.into_iter().peekable();
    while todo.peek().is_some() && !stop.load(Ordering::Acquire) {
        let mut work: Vec<DirtyWork> = Vec::with_capacity(TOGETHER);
        let mut size = 0;
        while work.len() < TOGETHER && !stop.load(Ordering::Acquire) {
            let Some(t) = todo.next_if(|t| work.is_empty() || size + bytes(t) <= TOGETHER_BYTES) else { break };
            size += bytes(&t);
            work.extend(t.take_ahead());
        }
        work.par_iter().zip(lanes.par_iter_mut()).for_each(|(dw, (cmds, batch))| dw.tex.detile_dirty(dw, cmds, batch));
        found.of.extend(work.into_iter().map(|dw| dw.tex));
    }
    let left = todo.count() as u64;
    count(1, u64::from(left != 0));
    count(2, found.of.len() as u64);
    count(3, left);
    for (cmds, batch) in lanes {
        found.cmds.extend(cmds);
        found.staging.extend(batch.finish());
    }
    found
}

impl MetalTexture {
    /// [`MetalTexture::take_dirty`] for a pass: only of memory the write watch tracks, so that a write after it is
    /// seen; the frame's own look (`checked`) is left to the refresh, and so are finer levels a view newly takes.
    fn take_ahead(self: &Arc<Self>) -> Option<DirtyWork> {
        if self.target || self.card || self.gpu_written.load(Ordering::Relaxed) || self.needs_mip_upload.load(Ordering::Acquire) {
            return None;
        }
        let layout = self.layout.as_ref()?;
        let (memory, len) = (self.memory, layout.size as usize);
        if len == 0 || self.depth_or_layers == 0 || self.mips == 0 || layout.mips.is_empty() {
            return None;
        }
        if track_levels()
            && self.tracked_state.load(Ordering::Acquire) == 1
            && self.tracked_now(layout) > self.tracked_len.load(Ordering::Relaxed)
        {
            return None;
        }
        if !self.ensure_tracked() {
            return None;
        }
        let tried = self.tried.load(Ordering::Relaxed);
        let g = self.tracked.lock().unwrap_or_else(|e| e.into_inner());
        let tracker = g.as_ref()?;
        if tried && tracker.clean() || self.uploading.swap(true, Ordering::Acquire) {
            return None;
        }
        let (copy, zero) = tracker.take_split(memory, memory + len);
        if tried && copy.is_empty() && zero.is_empty() {
            self.uploading.store(false, Ordering::Release);
            return None;
        }
        drop(g);
        Some(DirtyWork { tex: self.clone(), tracked: true, tried, copy, zero, sum: 0 })
    }
}

#[cfg(test)]
pub(super) mod tests;
