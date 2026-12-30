//! mac: the last step of a gone Metal object's life, off the submit thread (`WINMAC_METAL_REAP_THREAD`; off).
//!
//! `crate::metal::memory::reap` runs at each present on the submit thread and finds what may be released: gone for
//! some frames, no pin left, and every submission of its frame run by the GPU. The releases themselves go on there
//! too, one bridge call of about 8 us each. In a 68-minute session on a 16 GB M5 that was 0.7 ms a frame on average
//! and up to 6 ms a frame over a whole window of 5 s while a city streamed in.
//!
//! [`Outbox`] hands them to a thread of their own. **That it helps is not shown, so it is off.** Upstream's own form of
//! it (WinMac #498, which moves the governor, the evictions and the unmaps too) took `reap_ms` from 0.88 to 0.01 on a
//! 16 GB M5 Air, and the frames got slower: 17.9 to 16.9 fps, P99 98 to 105 ms. This one moves the releases alone, at
//! utility priority. [`Turns`] puts the two side by side within one session (`sides:<seconds a turn>,<start>,<length>`).
//!
//! **Nothing is decided here:** a batch is let go only after `reap` found it done, so an object's life gets longer by
//! the hand-over and never shorter. Within a batch, memory of ours goes after the objects that wrap it, and batches go
//! in order. Few objects are released where they are: waking a thread costs as much. When more than [`Outbox::most`]
//! wait, the submit thread releases its own batch as before, so what waits is bounded and memory cannot pile up behind
//! a thread that gets no time. (Bounded retirement is Victory Bogdy's idea, v2.8 and v3.0; its fence counts and batch
//! sizes are D3D12's and none is used.)

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// What one present let go: Metal handles, then allocations of ours they may have wrapped.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Batch {
    pub(crate) objects: Vec<u64>,
    pub(crate) memories: Vec<usize>,
}

impl Batch {
    pub(crate) fn len(&self) -> usize {
        self.objects.len() + self.memories.len()
    }
}

#[derive(Default)]
struct Waiting {
    batches: VecDeque<Batch>,
    /// Entries of `batches` and of the batch being let go.
    entries: usize,
    /// The most entries at once since [`Outbox::take_peak`].
    peak: usize,
}

pub(crate) struct Outbox {
    waiting: Mutex<Waiting>,
    arrived: Condvar,
    /// Batches up to this size stay with the caller.
    few: usize,
    /// Entries that may wait.
    most: usize,
}

impl Outbox {
    pub(crate) const fn new(few: usize, most: usize) -> Self {
        Self {
            waiting: Mutex::new(Waiting { batches: VecDeque::new(), entries: 0, peak: 0 }),
            arrived: Condvar::new(),
            few,
            most,
        }
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `batch` for the thread, or gives it back for the caller to let go itself: a small one, or one that
    /// does not fit.
    pub(crate) fn hand_over(&self, batch: Batch) -> Option<Batch> {
        let n = batch.len();
        if n <= self.few {
            return Some(batch);
        }
        {
            let mut w = self.waiting();
            if w.entries + n > self.most {
                return Some(batch);
            }
            w.entries += n;
            w.peak = w.peak.max(w.entries);
            w.batches.push_back(batch);
        }
        self.arrived.notify_one();
        None
    }

    /// The next batch, waited for. Its entries count as waiting until [`Outbox::gone`].
    pub(crate) fn next(&self) -> Batch {
        let mut w = self.waiting();
        loop {
            if let Some(b) = w.batches.pop_front() {
                return b;
            }
            w = self.arrived.wait(w).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// `n` entries of a batch taken have been let go.
    pub(crate) fn gone(&self, n: usize) {
        let mut w = self.waiting();
        w.entries = w.entries.saturating_sub(n);
    }

    /// The most entries that waited at once since the last call.
    pub(crate) fn take_peak(&self) -> usize {
        let mut w = self.waiting();
        let now = w.entries;
        std::mem::replace(&mut w.peak, now)
    }
}

/// How `WINMAC_METAL_REAP_THREAD` says it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    /// The submit thread releases (unset, `0`, or anything not understood).
    Off,
    /// The release thread does.
    On,
    /// They take turns in a window, for [`Turns`]; off outside it.
    Sides(Window),
}

/// Turns of `turn` from `start` on, for `length`, in the order A B B A, so that a slow drift of the scene falls on both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    turn: Duration,
    start: Duration,
    length: Duration,
    /// The sides trade places in every B turn of this length (`<turn>x<against>`): a seventh comparison beside six of
    /// doubled lengths, independent of each.
    against: Option<Duration>,
    /// On once the window is over (`,on`), instead of off.
    after: bool,
}

pub(crate) fn mode(value: Option<&str>) -> Mode {
    let v = value.unwrap_or("").trim();
    if let Some(w) = v.strip_prefix("sides:") {
        let (w, after) = w.strip_suffix(",on").map_or((w, false), |w| (w, true));
        let (w, against) = match w.split_once('x').and_then(|(turn, rest)| Some((turn, rest.split_once(',')?))) {
            Some((turn, (against, rest))) => (format!("{turn},{rest}"), Some(against.trim().parse().unwrap_or(0.0))),
            None => (w.to_string(), None),
        };
        // Whole turns in it, or a turn would change sides half way.
        let fits = |turn: f64| against.is_none_or(|a: f64| a > turn && a < 1e6 && a % turn == 0.0);
        let n: Vec<f64> = w.split(',').filter_map(|x| x.trim().parse().ok()).filter(|x: &f64| x.is_finite() && *x >= 0.0).collect();
        return match n[..] {
            [turn, start, length] if (2.0..1e6).contains(&turn) && start < 1e6 && length > 0.0 && length < 1e6 && fits(turn) => Mode::Sides(Window {
                turn: Duration::from_secs_f64(turn),
                start: Duration::from_secs_f64(start),
                length: Duration::from_secs_f64(length),
                against: against.map(Duration::from_secs_f64),
                after,
            }),
            _ => Mode::Off,
        };
    }
    if matches!(v, "1" | "on" | "true" | "yes") { Mode::On } else { Mode::Off }
}

impl Window {
    /// The turn `at` this time since the start; `None` outside the window.
    fn turn(&self, at: Duration) -> Option<u32> {
        let into = at.checked_sub(self.start)?;
        (into < self.length).then(|| (into.as_nanos() / self.turn.as_nanos()) as u32)
    }

    /// Whether the release thread has this moment.
    pub(crate) fn is_b(&self, at: Duration) -> bool {
        self.turn(at).map_or(self.after && at >= self.start, |t| self.side(t))
    }

    /// Whether turn `turn` is B's.
    fn side(&self, turn: u32) -> bool {
        let trade = self.against.is_some_and(|a| side_b((self.turn.as_nanos() * u128::from(turn) / a.as_nanos()) as u32));
        side_b(turn) != trade
    }
}

const fn side_b(turn: u32) -> bool {
    matches!(turn & 3, 1 | 2)
}

/// The frames of the turn under way, for a line a turn (`tools/macos/sides.py` reads them).
pub(crate) struct Turns {
    what: &'static str,
    window: Window,
    turn: Option<u32>,
    last: Option<Duration>,
    frames: Vec<f32>,
}

impl Turns {
    /// The start of a turn that is not counted: frames of the turn before are still under way.
    const SETTLE: Duration = Duration::from_millis(750);

    pub(crate) const fn new(window: Window) -> Self {
        Self::named("release", window)
    }

    /// For another comparison than this module's: `what` starts its lines.
    pub(crate) const fn named(what: &'static str, window: Window) -> Self {
        Self { what, window, turn: None, last: None, frames: Vec::new() }
    }

    /// A present `at` this time since the start; the finished turn's line at the first of the next.
    pub(crate) fn frame(&mut self, at: Duration) -> Option<String> {
        let turn = self.window.turn(at);
        let mut line = None;
        if turn != self.turn {
            if let Some(t) = self.turn
                && self.frames.len() > 1
            {
                let n = self.frames.len();
                let sum: f32 = self.frames.iter().sum();
                // From each frame to the next: work done in one frame of many leaves the mean as it is and shows here.
                let step = self.frames.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (n - 1) as f32;
                self.frames.sort_unstable_by(f32::total_cmp);
                line = Some(format!(
                    "{} sides: turn {t} side {}: {n} frames in {:.2} s, {:.3} ms a frame, P95 {:.3} ms, step {step:.3} ms, {} over 100 ms",
                    self.what,
                    if self.window.side(t) { 'B' } else { 'A' },
                    sum / 1e3,
                    sum / n as f32,
                    self.frames[(n * 95 / 100).min(n - 1)],
                    self.frames.iter().filter(|&&f| f > 100.0).count()
                ));
            }
            self.turn = turn;
            self.frames.clear();
            self.last = None;
        }
        if let Some(t) = turn
            && at.checked_sub(self.window.start + self.window.turn * t).is_some_and(|d| d >= Self::SETTLE)
        {
            if let Some(last) = self.last {
                self.frames.push(at.saturating_sub(last).as_secs_f32() * 1e3);
            }
            self.last = Some(at);
        }
        line
    }
}

/// A switch of the submit thread's that is off, on, or takes turns with itself off ([`Mode`]); asked once a present.
pub(crate) struct Sided {
    env: &'static str,
    /// Starts its lines (`tools/macos/sides.py` reads them).
    what: &'static str,
    /// What stands before the mode in the variable (`critical` of `critical:sides:2,300,900`), or nothing.
    word: &'static str,
    mode: OnceLock<Mode>,
    began: OnceLock<Instant>,
    turns: Mutex<Option<Turns>>,
    now: AtomicBool,
    /// What a test asked for ([`Sided::force`]): 0 nothing, 1 off, 2 on.
    #[cfg(test)]
    forced: std::sync::atomic::AtomicU8,
}

impl Sided {
    pub(crate) const fn new(env: &'static str, what: &'static str, word: &'static str) -> Self {
        Self {
            env,
            what,
            word,
            mode: OnceLock::new(),
            began: OnceLock::new(),
            turns: Mutex::new(None),
            now: AtomicBool::new(false),
            #[cfg(test)]
            forced: std::sync::atomic::AtomicU8::new(0),
        }
    }

    /// `1`, `sides:...`; with a word, `<word>` and `<word>:sides:...`.
    fn parse(&self, value: Option<&str>) -> Mode {
        let Some(v) = value else { return Mode::Off };
        if self.word.is_empty() {
            return mode(Some(v));
        }
        match v.trim().strip_prefix(self.word) {
            Some("") => Mode::On,
            Some(rest) => rest.strip_prefix(':').map_or(Mode::Off, |m| mode(Some(m))),
            None => Mode::Off,
        }
    }

    /// Once a present: whether it is on from here to the next one.
    pub(crate) fn frame(&self) -> bool {
        let mode = *self.mode.get_or_init(|| {
            let mode = self.parse(std::env::var(self.env).ok().as_deref());
            if mode != Mode::Off {
                tracing::info!(?mode, "{}", self.env);
            }
            mode
        });
        let on = match mode {
            Mode::Off => false,
            Mode::On => true,
            Mode::Sides(window) => {
                let at = self.began.get_or_init(Instant::now).elapsed();
                let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(line) = turns.get_or_insert_with(|| Turns::named(self.what, window)).frame(at) {
                    tracing::info!("{line}");
                }
                window.is_b(at)
            }
        };
        #[cfg(test)]
        let on = match self.forced.load(Ordering::Relaxed) {
            0 => on,
            f => f == 2,
        };
        self.now.store(on, Ordering::Relaxed);
        on
    }

    /// The turn under way and whether it is B's; `None`: it takes no turns, or not now.
    pub(crate) fn turn(&self) -> Option<(u32, bool)> {
        let Some(Mode::Sides(window)) = self.mode.get() else { return None };
        let turn = window.turn(self.began.get()?.elapsed())?;
        Some((turn, window.side(turn)))
    }

    /// On or off whatever the variable says, over presents too, until [`Sided::unforce`]: for a test.
    #[cfg(test)]
    pub(crate) fn force(&self, on: bool) {
        self.forced.store(1 + u8::from(on), Ordering::Relaxed);
        self.now.store(on, Ordering::Relaxed);
    }

    /// As the variable says again, from the next present on.
    #[cfg(test)]
    pub(crate) fn unforce(&self) {
        self.forced.store(0, Ordering::Relaxed);
    }

    /// As the last present left it.
    pub(crate) fn on(&self) -> bool {
        self.now.load(Ordering::Relaxed)
    }
}

/// One thing to let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Object(u64),
    Memory(usize),
}

/// mac (`WINMAC_METAL_REAP_IDLE`; off): what is done with, let go by the submit thread itself while it waits for the
/// next submission.
///
/// The releases of a frame came in one piece at the present, with the next submission behind them: 2.9 ms a frame on
/// average and up to 33 ms at once while a city streamed in (68 minutes on a 16 GB M5 Air), though the thread waits 22
/// to 27 ms of every frame. Here they go a few at a time, only while its queue is empty. No thread is added, which is
/// where a release thread's gain went.
///
/// All goes in the order it came, a batch's memory after the objects that wrap it. With the device's memory past the
/// governor's target, or more than [`Later::most`] waiting, all of it goes at the present, as before.
pub(crate) struct Later {
    waiting: Mutex<VecDeque<Item>>,
    /// How many wait, to look without the lock.
    left: AtomicUsize,
    most: usize,
}

impl Later {
    pub(crate) const fn new(most: usize) -> Self {
        Self { waiting: Mutex::new(VecDeque::new()), left: AtomicUsize::new(0), most }
    }

    pub(crate) fn any(&self) -> bool {
        self.left.load(Ordering::Relaxed) != 0
    }

    /// Puts `batch` behind what waits. What is to be let go here and now, in order: nothing, or all of it.
    pub(crate) fn put(&self, batch: &Batch, now: bool) -> Vec<Item> {
        let mut w = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        w.extend(batch.objects.iter().map(|&h| Item::Object(h)));
        w.extend(batch.memories.iter().map(|&m| Item::Memory(m)));
        let out = if now || w.len() > self.most { w.drain(..).collect() } else { Vec::new() };
        self.left.store(w.len(), Ordering::Relaxed);
        out
    }

    pub(crate) fn len(&self) -> usize {
        self.left.load(Ordering::Relaxed)
    }

    /// The oldest `n`, or all there are.
    pub(crate) fn first(&self, n: usize) -> Vec<Item> {
        let mut w = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let n = n.min(w.len());
        let out = w.drain(..n).collect();
        self.left.store(w.len(), Ordering::Relaxed);
        out
    }

    /// The next few, oldest first.
    pub(crate) fn some<const N: usize>(&self) -> [Option<Item>; N] {
        let mut w = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let out = std::array::from_fn(|_| w.pop_front());
        self.left.store(w.len(), Ordering::Relaxed);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn batch(objects: std::ops::Range<u64>, memories: std::ops::Range<usize>) -> Batch {
        Batch { objects: objects.collect(), memories: memories.collect() }
    }

    /// A share at a time and whatever comes in between: all of it once, in the order it came.
    #[test]
    fn a_share_at_a_time_lets_all_go_in_order() {
        let later = Later::new(5000);
        let (mut next, mut gone) = (0u64, Vec::new());
        for step in 0..400usize {
            let n = if step < 200 { (step as u64 * 37) % 90 } else { 0 };
            assert!(later.put(&batch(next..next + n, 0..0), false).is_empty());
            next += n;
            gone.extend(later.first((later.len() / 8).max(16)));
        }
        assert_eq!((later.len(), later.any()), (0, false));
        assert_eq!(gone, (0..next).map(Item::Object).collect::<Vec<_>>());
        assert_eq!(later.put(&batch(0..6000, 0..0), false).len(), 6000, "more than may wait");
    }

    #[test]
    fn a_small_batch_and_one_that_does_not_fit_stay_with_the_caller() {
        let o = Outbox::new(4, 10);
        assert_eq!(o.hand_over(batch(0..3, 0..1)), Some(batch(0..3, 0..1)));
        assert_eq!(o.hand_over(batch(0..6, 0..0)), None);
        // 6 wait: 5 more would be 11.
        assert_eq!(o.hand_over(batch(0..5, 0..0)), Some(batch(0..5, 0..0)));
        // A batch taken still counts until it is gone.
        assert_eq!(o.next(), batch(0..6, 0..0));
        assert_eq!(o.hand_over(batch(0..5, 0..0)), Some(batch(0..5, 0..0)));
        o.gone(6);
        assert_eq!(o.hand_over(batch(0..5, 0..0)), None);
        assert_eq!((o.take_peak(), o.take_peak()), (6, 5));
    }

    /// Random batches from one thread to another: each entry is let go exactly once, the batches in order, a batch's
    /// memory after its objects, and never more waiting than allowed.
    #[test]
    fn everything_goes_once_in_order_and_what_waits_is_bounded() {
        const MOST: usize = 600;
        let o = Arc::new(Outbox::new(4, MOST));
        let log = Arc::new(Mutex::new(Vec::<(u64, bool)>::new()));
        let (stop, taken) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let thread = {
            let (o, log, stop, taken) = (o.clone(), log.clone(), stop.clone(), taken.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    let b = o.next();
                    let n = b.len();
                    {
                        let mut l = log.lock().unwrap();
                        l.extend(b.objects.iter().map(|&h| (h, true)));
                        l.extend(b.memories.iter().map(|&m| (m as u64, false)));
                    }
                    if n.is_multiple_of(7) {
                        std::thread::yield_now();
                    }
                    o.gone(n);
                    taken.fetch_add(n, Ordering::Release);
                }
            })
        };
        let (mut seed, mut next, mut kept, mut handed) = (0x9e37_79b9_u64, 1u64, Vec::new(), Vec::new());
        for _ in 0..4000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (n, m) = ((seed >> 33) % 90, (seed >> 50) % 6);
            let b = batch(next..next + n, (next + n) as usize..(next + n + m) as usize);
            let all: Vec<(u64, bool)> =
                b.objects.iter().map(|&h| (h, true)).chain(b.memories.iter().map(|&x| (x as u64, false))).collect();
            next += n + m;
            match o.hand_over(b) {
                Some(_) => kept.extend(all),
                None => handed.extend(all),
            }
            assert!(o.take_peak() <= MOST);
        }
        // One more, to let the thread see `stop` after everything before it.
        while taken.load(Ordering::Acquire) < handed.len() {
            std::thread::yield_now();
        }
        stop.store(true, Ordering::Release);
        assert_eq!(o.hand_over(batch(0..5, 0..0)), None);
        thread.join().unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log[..handed.len()], handed[..], "in order, once, objects before memory");
        assert_eq!(kept.len() + handed.len(), next as usize - 1);
        assert!(!kept.is_empty() && !handed.is_empty());
    }

    #[test]
    fn the_switch_is_off_unless_asked() {
        for v in [None, Some(""), Some("0"), Some("off"), Some("sides"), Some("sides:1,5,9"), Some("sides:8,5"), Some("sides:8,5,0"), Some("sides:2x64"), Some("sides:2x3,5,9"), Some("sides:2x,5,9"), Some("sides:4x2,5,9")] {
            assert_eq!(mode(v), Mode::Off, "{v:?}");
        }
        assert_eq!(mode(Some(" 1 ")), Mode::On);
        assert!(matches!(mode(Some("sides:8,1290,780")), Mode::Sides(_)));
    }

    #[test]
    fn on_after_the_window_where_asked() {
        let s = Duration::from_secs_f64;
        for (v, after) in [("sides:8,100,64", false), ("sides:8,100,64,on", true)] {
            let Mode::Sides(w) = mode(Some(v)) else { panic!("{v}") };
            assert_eq!([0.0, 99.9, 100.0, 108.0, 163.9, 164.0, 9e4].map(|t| w.is_b(s(t))), [false, false, false, true, false, after, after], "{v}");
        }
    }

    /// `evaluate.sh`'s seven switches over one window: each pair is together as often as apart, so none's effect is told as
    /// another's.
    #[test]
    fn turns_of_doubled_lengths_are_independent() {
        let sides = ["2", "4", "8", "16", "32", "64", "2x64"].map(|turn| {
            let Mode::Sides(w) = mode(Some(&format!("sides:{turn},300,1792,on"))) else { panic!() };
            (300..2092).map(|t| if w.is_b(Duration::from_secs(t)) { 1 } else { -1 }).collect::<Vec<i32>>()
        });
        for (i, a) in sides.iter().enumerate() {
            assert_eq!(a.iter().sum::<i32>(), 0);
            for b in &sides[..i] {
                assert_eq!(a.iter().zip(b).map(|(x, y)| x * y).sum::<i32>(), 0);
            }
        }
    }

    #[test]
    fn turns_go_a_b_b_a_and_each_says_its_own_frames() {
        let Mode::Sides(w) = mode(Some("sides:8,100,64")) else { panic!() };
        let s = Duration::from_secs_f64;
        assert_eq!([99.9, 100.0, 108.0, 116.0, 124.0, 132.0, 163.9, 164.0].map(|t| w.turn(s(t))), [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(7), None]);
        assert_eq!([99.0, 101.0, 109.0, 117.0, 125.0, 133.0, 141.0, 170.0].map(|t| w.is_b(s(t))), [false, false, true, true, false, false, true, false]);
        let (mut turns, mut lines, mut at) = (Turns::new(w), Vec::new(), 90.0);
        while at < 170.0 {
            lines.extend(turns.frame(s(at)));
            // B a little slower, with one long frame a turn.
            at += if w.is_b(s(at)) { 0.050 } else { 0.040 };
        }
        assert_eq!(lines.len(), 8);
        assert!(lines[0].starts_with("release sides: turn 0 side A: ") && lines[0].contains(", 40.000 ms a frame, P95 40.0") && lines[0].contains(" ms, step 0.000 ms, "), "{}", lines[0]);
        assert!(lines[1].starts_with("release sides: turn 1 side B: ") && lines[1].contains(", 50.000 ms a frame"), "{}", lines[1]);
        assert!(lines.iter().all(|l| l.ends_with("0 over 100 ms")));
    }

    /// Work done in every fourth frame: the mean is that of the same work spread out, the step is not.
    #[test]
    fn a_turn_tells_the_step_from_frame_to_frame() {
        let Mode::Sides(w) = mode(Some("sides:8,0,8")) else { panic!() };
        let (mut turns, mut at, mut line) = (Turns::new(w), 0.0, None);
        for i in 0.. {
            line = line.or(turns.frame(Duration::from_secs_f64(at)));
            if at > 9.0 {
                break;
            }
            at += if i % 4 == 0 { 0.048 } else { 0.036 };
        }
        let line = line.expect("a turn's line");
        let step: f64 = line.split(", step ").nth(1).and_then(|s| s.split(' ').next()).unwrap().parse().unwrap();
        assert!((step - 6.0).abs() < 0.2, "{line}");
    }

    /// What the submit thread pays for a burst like the session's largest, at 8 us an object.
    #[test]
    #[ignore = "times a hand-over"]
    fn the_submit_threads_share_of_a_burst() {
        let spin = |us: u128| {
            let t = std::time::Instant::now();
            while t.elapsed().as_nanos() < us * 1000 {
                std::hint::spin_loop();
            }
        };
        static BOX: Outbox = Outbox::new(8, 16_384);
        std::thread::spawn(move || {
            loop {
                let b = BOX.next();
                b.objects.iter().for_each(|_| spin(8));
                BOX.gone(b.len());
            }
        });
        for n in [50u64, 400, 1_200, 7_600] {
            let mut own = Vec::new();
            let mut handed = Vec::new();
            for _ in 0..9 {
                let t = std::time::Instant::now();
                (0..n).for_each(|_| spin(8));
                own.push(t.elapsed().as_secs_f64() * 1e3);
                let b = batch(0..n, 0..0);
                let t = std::time::Instant::now();
                assert!(BOX.hand_over(b).is_none());
                handed.push(t.elapsed().as_secs_f64() * 1e3);
                while BOX.waiting().entries != 0 {
                    std::thread::yield_now();
                }
            }
            own.sort_by(f64::total_cmp);
            handed.sort_by(f64::total_cmp);
            println!("{n:>5} objects: {:.2} ms on the submit thread before, {:.4} ms now", own[4], handed[4]);
        }
    }

    /// Whatever is put in comes out once and in order, some of it idle and all of it when asked or too much.
    #[test]
    fn what_waits_for_idle_time_goes_once_in_order_and_is_bounded() {
        let l = Later::new(50);
        let (mut put, mut out, mut seed, mut next) = (Vec::new(), Vec::new(), 7u64, 1u64);
        for step in 0..5000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (n, m) = ((seed >> 40) % 20, (seed >> 50) % 4);
            let b = batch(next..next + n, (next + n) as usize..(next + n + m) as usize);
            next += n + m;
            put.extend(b.objects.iter().map(|&h| Item::Object(h)));
            put.extend(b.memories.iter().map(|&x| Item::Memory(x)));
            let now = step % 97 == 0;
            out.extend(l.put(&b, now));
            assert!(put.len() - out.len() <= 50 && (!now || put.len() == out.len()));
            assert_eq!(l.any(), put.len() != out.len());
            for _ in 0..(seed >> 60) {
                out.extend(l.some::<4>().into_iter().flatten());
            }
        }
        out.extend(l.put(&Batch::default(), true));
        assert_eq!(put, out);
        assert!(!l.any());
    }

    #[test]
    fn a_switch_with_a_word_before_its_mode() {
        let s = Sided::new("X", "submit", "critical");
        assert_eq!(s.parse(None), Mode::Off);
        for off in ["", "0", "1", "highest", "critically", "critical:", "critical:0", "sides:2,1,8"] {
            assert_eq!(s.parse(Some(off)), Mode::Off, "{off}");
        }
        assert_eq!(s.parse(Some(" critical ")), Mode::On);
        assert_eq!(s.parse(Some("critical:sides:2,300,900,on")), mode(Some("sides:2,300,900,on")));
        assert_ne!(s.parse(Some("critical:sides:2,300,900,on")), Mode::Off);
        assert_eq!(Sided::new("X", "reap", "").parse(Some("1")), Mode::On);
    }
}
