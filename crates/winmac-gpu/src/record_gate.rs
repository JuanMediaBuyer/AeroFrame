//! mac: how many of the title's recording threads record at the same time (`WINMAC_RECORD_LIMIT`).
//!
//! `WINMAC_SUBRENDER_WORKERS=8` was measured on an M5 Pro. On a Mac with four performance cores eight of them, the
//! render, submit and streaming threads want more cores than there are, and what the submit thread loses the GPU waits
//! for. The number of threads is set before the title runs; this limit can change while it does, so both can be weighed
//! within one session.
//!
//! A recording thread takes a place *before* it takes the next task off the title's queue and gives it back when the task
//! is done. So tasks start in the title's order and no more than the limit are under way: what the title does with that
//! many threads, and nothing it does with five can wait for a task that has no place. That is why the limit is never less
//! than five. An end mark on the queue gives the place back at once.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// The title's own number of recording threads: the least a limit can be.
pub const LEAST: usize = 5;

struct State {
    limit: usize,
    /// Places taken.
    taken: usize,
    /// Threads asleep for a place.
    asleep: usize,
    /// Places given to sleeping threads that have not woken yet (counted in `taken`).
    given: usize,
}

pub struct Gate {
    state: Mutex<State>,
    free: Condvar,
    waits: AtomicU64,
    nanos: AtomicU64,
}

pub static GATE: Gate = Gate::new();

impl Gate {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State { limit: usize::MAX, taken: 0, asleep: 0, given: 0 }),
            free: Condvar::new(),
            waits: AtomicU64::new(0),
            nanos: AtomicU64::new(0),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a place, asleep until there is one.
    pub fn enter(&self) {
        let mut s = self.state();
        if s.taken < s.limit {
            s.taken += 1;
            return;
        }
        let began = Instant::now();
        s.asleep += 1;
        while s.given == 0 {
            s = self.free.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
        s.given -= 1;
        drop(s);
        self.waits.fetch_add(1, Relaxed);
        self.nanos.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    }

    /// Gives a place back: to a sleeping thread if there is one.
    pub fn leave(&self) {
        let mut s = self.state();
        s.taken -= 1;
        self.fill(&mut s);
    }

    /// The limit from now on; threads past a lower one finish what they do.
    pub fn limit(&self, limit: usize) {
        let mut s = self.state();
        if s.limit != limit {
            s.limit = limit;
            self.fill(&mut s);
        }
    }

    /// Gives free places to sleeping threads.
    fn fill(&self, s: &mut State) {
        while s.asleep > 0 && s.taken < s.limit {
            s.asleep -= 1;
            s.taken += 1;
            s.given += 1;
            self.free.notify_one();
        }
    }
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

/// `<n>`, or `<n>:sides:<turn>,<start>,<length>[,on]`: the limit and when it holds. `None` when unset, `0` or not
/// understood, or with nothing to limit among `threads`.
fn asked(value: Option<&str>, threads: usize) -> Option<(usize, &str)> {
    let v = value?.trim();
    let (n, when) = v.split_once(':').unwrap_or((v, "1"));
    let n = n.trim().parse::<usize>().ok()?;
    (LEAST..threads).contains(&n).then_some((n, when))
}

#[cfg(windows)]
pub use live::{frame, start};

#[cfg(windows)]
mod live {
    use super::{GATE, asked};
    use crate::metal::letgo::{Mode, Turns, mode};
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static SET: OnceLock<(usize, Mode)> = OnceLock::new();

    /// Whether `WINMAC_RECORD_LIMIT` asks for less than `threads`: then the title's hooks are worth placing.
    pub fn start(threads: usize) -> bool {
        let value = std::env::var("WINMAC_RECORD_LIMIT").ok();
        let Some((n, when)) = asked(value.as_deref(), threads) else {
            if value.as_deref().is_some_and(|v| !matches!(v.trim(), "" | "0")) {
                tracing::warn!("WINMAC_RECORD_LIMIT={} is no limit for {threads} recording threads (5 to {}): left out", value.unwrap_or_default(), threads.saturating_sub(1));
            }
            return false;
        };
        let when = mode(Some(when));
        if when == Mode::Off {
            return false;
        }
        tracing::info!(limit = n, threads, mode = ?when, "WINMAC_RECORD_LIMIT: recording threads at work at the same time");
        if when == Mode::On {
            GATE.limit(n);
        }
        SET.set((n, when)).is_ok()
    }

    /// Once a present: the turn, and a line every five seconds.
    pub fn frame() {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        static TURNS: Mutex<Option<Turns>> = Mutex::new(None);
        static TOLD: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
        let Some(&(n, when)) = SET.get() else { return };
        if let Mode::Sides(window) = when {
            let at = BEGAN.get_or_init(Instant::now).elapsed();
            let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(line) = turns.get_or_insert_with(|| Turns::named("record", window)).frame(at) {
                tracing::info!("{line}");
            }
            GATE.limit(if window.is_b(at) { n } else { usize::MAX });
        }
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        let (since, frames) = told.get_or_insert_with(|| (Instant::now(), 0));
        *frames += 1;
        if since.elapsed() >= Duration::from_secs(5) {
            let f = *frames as f64;
            let (waited, waits) = (GATE.nanos.swap(0, Relaxed) as f64 / 1e6 / f, GATE.waits.swap(0, Relaxed) as f64 / f);
            tracing::info!("recording limit: tasks waited {waited:.2} ms a frame for a place, {waits:.1} of them, {frames} frames");
            (*since, *frames) = (Instant::now(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    #[test]
    fn a_limit_is_five_or_more_and_less_than_the_threads() {
        assert_eq!(asked(None, 8), None);
        for v in ["", "0", "4", "8", "9", "x", "-5"] {
            assert_eq!(asked(Some(v), 8), None, "{v}");
        }
        assert_eq!(asked(Some(" 5 "), 8), Some((5, "1")));
        assert_eq!(asked(Some("6:sides:4,300,1792,on"), 8), Some((6, "sides:4,300,1792,on")));
        assert_eq!(asked(Some("5"), 5), None);
    }

    /// The title's queue with eight threads: a token a mark, taken before the queue's lock; tasks some of which wait for
    /// one queued earlier, as its phases do; an end mark a thread at each frame's end. The limit changes all the while.
    #[test]
    fn every_task_runs_once_in_order_under_a_limit_that_changes() {
        const THREADS: usize = 8;
        const FRAMES: usize = 400;
        const TASKS: usize = 40;
        struct Title {
            queue: Mutex<(VecDeque<Option<usize>>, usize)>,
            came: Condvar,
            done: Vec<AtomicBool>,
            started: Mutex<Vec<usize>>,
            at_work: AtomicUsize,
            most: AtomicUsize,
            gate: Gate,
        }
        let t = Arc::new(Title {
            queue: Mutex::new((VecDeque::new(), 0)),
            came: Condvar::new(),
            done: (0..FRAMES * TASKS).map(|_| AtomicBool::new(false)).collect(),
            started: Mutex::new(Vec::new()),
            at_work: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            gate: Gate::new(),
        });
        t.gate.limit(LEAST);
        let (ended, end) = mpsc::channel();
        for _ in 0..THREADS {
            let (t, ended) = (t.clone(), ended.clone());
            std::thread::spawn(move || {
                let mut ends = 0;
                while ends < FRAMES {
                    {
                        let mut q = t.queue.lock().unwrap();
                        while q.1 == 0 {
                            q = t.came.wait(q).unwrap();
                        }
                        q.1 -= 1;
                    }
                    t.gate.enter();
                    let task = {
                        let mut q = t.queue.lock().unwrap();
                        let task = q.0.pop_front().unwrap();
                        if let Some(task) = task {
                            t.started.lock().unwrap().push(task);
                        }
                        task
                    };
                    let Some(task) = task else {
                        t.gate.leave();
                        ends += 1;
                        ended.send(()).unwrap();
                        continue;
                    };
                    t.most.fetch_max(t.at_work.fetch_add(1, SeqCst) + 1, SeqCst);
                    if task % TASKS >= 3 && task % 3 == 0 {
                        while !t.done[task - 3].load(SeqCst) {
                            std::thread::yield_now();
                        }
                    }
                    assert!(!t.done[task].swap(true, SeqCst));
                    t.at_work.fetch_sub(1, SeqCst);
                    t.gate.leave();
                }
            });
        }
        for f in 0..FRAMES {
            if f > FRAMES / 2 {
                t.gate.limit([LEAST, usize::MAX, 6][f % 3]);
            }
            for k in 0..TASKS + THREADS {
                let mut q = t.queue.lock().unwrap();
                q.0.push_back((k < TASKS).then_some(f * TASKS + k));
                q.1 += 1;
                t.came.notify_one();
            }
            // The title waits for the end marks before it queues the next frame.
            for _ in 0..THREADS {
                end.recv_timeout(Duration::from_secs(30)).expect("a recording thread is stuck");
            }
            if f == FRAMES / 2 {
                assert!(t.most.load(SeqCst) <= LEAST, "{} at work under a limit of {LEAST}", t.most.load(SeqCst));
            }
        }
        assert!(t.started.lock().unwrap().iter().copied().eq(0..FRAMES * TASKS), "tasks started out of order");
        let s = t.gate.state();
        assert_eq!((s.taken, s.asleep, s.given), (0, 0, 0));
    }
}
