//! mac: tells a title thread that waits for the GPU when there is something new to look at.
//!
//! A title waits for the GPU by reading, again and again, the memory a bottom-of-pipe write or a Signal goes to. On the
//! Metal backend that memory is written by one place only, the completion thread (`metal::queue`'s `pay`), so between two
//! payments a look finds nothing. [`Paid`] counts the payments and lets a thread sleep until the next.
//!
//! Nothing is lost between a look and the sleep: a caller hands in the count it was given *before* its last look, and a
//! payment since then ends the sleep at once. Every sleep has a limit too, for values that come another way.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub struct Paid {
    count: AtomicU64,
    waiting: AtomicU64,
    lock: Mutex<()>,
    came: Condvar,
}

/// The Metal queue's.
pub static PAID: Paid = Paid::new();

impl Paid {
    pub const fn new() -> Self {
        Self { count: AtomicU64::new(0), waiting: AtomicU64::new(0), lock: Mutex::new(()), came: Condvar::new() }
    }

    /// Values were written: after the writes.
    pub fn tell(&self) {
        self.count.fetch_add(1, SeqCst);
        if self.waiting.load(SeqCst) != 0 {
            // A waiter that read the old count holds the lock until it sleeps.
            drop(self.lock.lock().unwrap_or_else(PoisonError::into_inner));
            self.came.notify_all();
        }
    }

    /// Payments so far.
    pub fn count(&self) -> u64 {
        self.count.load(SeqCst)
    }

    /// Sleeps until the count is no longer `seen`, or for `limit`: the count now.
    pub fn wait(&self, seen: u64, limit: Duration) -> u64 {
        let now = self.count();
        if now != seen {
            return now;
        }
        let until = Instant::now() + limit;
        self.waiting.fetch_add(1, SeqCst);
        let mut guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let count = loop {
            let count = self.count();
            let left = until.saturating_duration_since(Instant::now());
            if count != seen || left.is_zero() {
                break count;
            }
            guard = self.came.wait_timeout(guard, left).unwrap_or_else(PoisonError::into_inner).0;
        };
        drop(guard);
        self.waiting.fetch_sub(1, SeqCst);
        count
    }
}

impl Default for Paid {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
pub use live::{frame, on, title_waits};

/// `WINMAC_FENCE_WAIT` (`winmac_hle::modules::sleep_direct` finds the title's wait).
#[cfg(windows)]
mod live {
    use super::PAID;
    use crate::metal::letgo::{Mode, Turns, mode};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    /// The longest sleep: a value that comes another way than through [`PAID`] is seen this late at most.
    const LIMIT: Duration = Duration::from_millis(1);

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static SLEEPS: AtomicU64 = AtomicU64::new(0);
    static NANOS: AtomicU64 = AtomicU64::new(0);

    thread_local! {
        /// The payments counted before this thread's last look.
        static SEEN: Cell<u64> = const { Cell::new(u64::MAX) };
    }

    fn set() -> Mode {
        static MODE: OnceLock<Mode> = OnceLock::new();
        *MODE.get_or_init(|| {
            let set = mode(std::env::var("WINMAC_FENCE_WAIT").ok().as_deref());
            if set != Mode::Off {
                tracing::info!(mode = ?set, "WINMAC_FENCE_WAIT: the title's wait for the GPU sleeps until a fence is written");
            }
            ACTIVE.store(set == Mode::On, Relaxed);
            set
        })
    }

    /// Whether the switch is set.
    pub fn on() -> bool {
        set() != Mode::Off
    }

    /// One round of the title's wait: sleeps until a payment since this thread's last look. False, and nothing done,
    /// outside the switch's turn and before the first payment (another backend).
    pub fn title_waits() -> bool {
        if !ACTIVE.load(Relaxed) || PAID.count() == 0 {
            return false;
        }
        let began = Instant::now();
        SEEN.set(PAID.wait(SEEN.get(), LIMIT));
        SLEEPS.fetch_add(1, Relaxed);
        NANOS.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        true
    }

    /// Once a present: the turn, and a line every five seconds.
    pub fn frame() {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        static TURNS: Mutex<Option<Turns>> = Mutex::new(None);
        static TOLD: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
        match set() {
            Mode::Off => return,
            Mode::On => {}
            Mode::Sides(window) => {
                let at = BEGAN.get_or_init(Instant::now).elapsed();
                let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(line) = turns.get_or_insert_with(|| Turns::named("fence", window)).frame(at) {
                    tracing::info!("{line}");
                }
                ACTIVE.store(window.is_b(at), Relaxed);
            }
        }
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        let (since, frames) = told.get_or_insert_with(|| (Instant::now(), 0));
        *frames += 1;
        if since.elapsed() >= Duration::from_secs(5) {
            let n = *frames as f64;
            let (slept, sleeps) = (NANOS.swap(0, Relaxed) as f64 / 1e6 / n, SLEEPS.swap(0, Relaxed) as f64 / n);
            tracing::info!("title's wait for the GPU: slept {slept:.2} ms a frame in {sleeps:.1} sleeps, {frames} frames");
            (*since, *frames) = (Instant::now(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_payment_before_the_sleep_ends_it_and_none_leaves_the_limit() {
        let p = Paid::new();
        let seen = p.count();
        p.tell();
        let t = Instant::now();
        assert_eq!(p.wait(seen, Duration::from_secs(20)), 1);
        assert!(t.elapsed() < Duration::from_secs(5));
        let t = Instant::now();
        assert_eq!(p.wait(1, Duration::from_millis(5)), 1);
        assert!(t.elapsed() >= Duration::from_millis(5));
        assert_eq!(p.waiting.load(SeqCst), 0);
    }

    /// A payer and three threads that wait as the title does: look at the value, sleep, look again. A wakeup lost would
    /// leave one asleep for the limit, which is far longer than the whole test may take.
    #[test]
    fn no_payment_is_missed() {
        const PAYMENTS: u64 = 20_000;
        let (p, value) = (Arc::new(Paid::new()), Arc::new(AtomicU64::new(0)));
        let started = Instant::now();
        let waiters: Vec<_> = (0..3)
            .map(|k| {
                let (p, value) = (p.clone(), value.clone());
                std::thread::spawn(move || {
                    let mut seen = p.count();
                    for want in (1 + k..=PAYMENTS).step_by(1 + k as usize) {
                        while value.load(std::sync::atomic::Ordering::Acquire) < want {
                            seen = p.wait(seen, Duration::from_secs(60));
                        }
                    }
                })
            })
            .collect();
        for v in 1..=PAYMENTS {
            value.store(v, std::sync::atomic::Ordering::Release);
            p.tell();
            if v % 64 == 0 {
                std::thread::sleep(Duration::from_micros(20));
            }
        }
        for w in waiters {
            w.join().unwrap();
        }
        assert!(started.elapsed() < Duration::from_secs(50), "a wakeup was lost");
    }
}
