//! mac: the priority of the threads a frame waits for (`WINMAC_METAL_HELPER_PRIORITY`; off).
//!
//! The title's submitting thread mirrors the told descriptor slots before a submission and shares a wide pass with the
//! heap sync threads (`descriptor::pool`), then waits for them. They ran at the recording threads' priority: with the CPU
//! full a helper that has taken its part stands behind eight recording threads, and the submission with it. The
//! completion thread, which tells the title that the GPU is done, stood in the same line.
//!
//! On a 16 GB M5 Air (four performance cores), 25 passes of 192 slots as one frame has them, beside threads that record:
//!
//! | recording | helpers as they were | raised |
//! |---|---|---|
//! | 8, caller normal | 7.4 to 7.8 ms | 5.1 ms |
//! | 9, caller normal | 8.6 to 9.6 ms | 4.9 to 5.3 ms |
//! | 8, caller highest | 6.2 to 6.5 ms | 3.6 to 4.0 ms |
//!
//! Textures to upload are detiled the same way, by the global pool with the submitting thread asleep. Raised, three
//! helpers of their own share them with it (`metal::texture::assist`): 1.9 ms for 2.6 beside nine recording threads
//! (P95 2.4 for 4.1), the same beside five.
//!
//! Raised is the priority `WINMAC_METAL_SUBMIT_PRIORITY=highest` gives the submit thread: three helpers at a time
//! and the submit thread are no more than the performance cores (the completion thread sleeps but for some 60 us a
//! submission). They work only while a submission waits for them. Never real-time.

use std::cell::Cell;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// The Windows priority the threads should have now: normal, or `THREAD_PRIORITY_HIGHEST`.
static WANTED: AtomicI32 = AtomicI32::new(NORMAL);
const NORMAL: i32 = 0;
const HIGHEST: i32 = 2;

thread_local! {
    static HAS: Cell<i32> = const { Cell::new(NORMAL) };
}

/// Whether they are raised now.
pub(crate) fn raised() -> bool {
    WANTED.load(Relaxed) != NORMAL
}

/// For such a thread, when it has something to do: takes the priority wanted now through `set`. Costs a load otherwise.
fn follow_with(wanted: i32, set: impl FnOnce(i32)) {
    if HAS.get() != wanted {
        HAS.set(wanted);
        set(wanted);
    }
}

/// [`follow_with`] the switch's.
pub(crate) fn follow() {
    follow_with(WANTED.load(Relaxed), |_wanted| {
        #[cfg(windows)]
        {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
            // SAFETY: a plain call on this thread itself.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(_wanted)) };
        }
    });
}

#[cfg(windows)]
pub(crate) use live::{frame, note_caller};

#[cfg(windows)]
mod live {
    use super::{HIGHEST, NORMAL, WANTED};
    use crate::metal::letgo::{Mode, Turns, mode};
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::{Mutex, Once, OnceLock};
    use std::time::Instant;

    fn set() -> Mode {
        static MODE: OnceLock<Mode> = OnceLock::new();
        *MODE.get_or_init(|| {
            let set = mode(std::env::var("WINMAC_METAL_HELPER_PRIORITY").ok().as_deref());
            if set != Mode::Off {
                tracing::info!(mode = ?set, "WINMAC_METAL_HELPER_PRIORITY: heap sync, upload and completion threads at the submit thread's priority");
            }
            set
        })
    }

    /// Once a present: whose turn it is.
    pub(crate) fn frame() {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        static TURNS: Mutex<Option<Turns>> = Mutex::new(None);
        let raised = match set() {
            Mode::Off => return,
            Mode::On => true,
            Mode::Sides(window) => {
                let at = BEGAN.get_or_init(Instant::now).elapsed();
                let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(line) = turns.get_or_insert_with(|| Turns::named("helper", window)).frame(at) {
                    tracing::info!("{line}");
                }
                window.is_b(at)
            }
        };
        WANTED.store(if raised { HIGHEST } else { NORMAL }, Relaxed);
    }

    /// Says once what priority the title's submitting thread has: the helpers' work is its own.
    pub(crate) fn note_caller() {
        static SAID: Once = Once::new();
        SAID.call_once(|| {
            use windows::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
            // SAFETY: a plain call on this thread itself.
            let priority = unsafe { GetThreadPriority(GetCurrentThread()) };
            tracing::info!(priority, "the title's submitting thread: its priority as the title set it (0 normal, 2 highest)");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_changes_its_priority_only_when_the_wanted_one_changed() {
        let mut set = Vec::new();
        for wanted in [NORMAL, NORMAL, HIGHEST, HIGHEST, NORMAL, HIGHEST] {
            follow_with(wanted, |p| set.push(p));
        }
        assert_eq!(set, [HIGHEST, NORMAL, HIGHEST]);
        // Another thread has its own, and starts at normal.
        std::thread::spawn(|| follow_with(NORMAL, |_| panic!("set without need"))).join().unwrap();
    }

    /// A frame of fork and join (the title's job threads) beside threads that inflate streamed files, at a normal rank, at
    /// below normal and at macOS's utility: what the frame takes, and what the streaming still does. Printed, not judged.
    /// `CROWD_JOBS`, `CROWD_BUSY`, `CROWD_STREAMS`: threads of each kind.
    #[cfg(windows)]
    #[test]
    #[ignore = "a measurement"]
    fn frames_beside_streaming() {
        use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
        use std::sync::{Arc, Barrier};
        use std::time::Instant;
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
        let n = |name: &str, or: usize| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        let (jobs, busy, streams) = (n("CROWD_JOBS", 7), n("CROWD_BUSY", 1), n("CROWD_STREAMS", 4));
        fn spin(rounds: u64) -> u64 {
            let mut x = rounds | 1;
            for i in 0..rounds {
                x = (x ^ i).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(17);
            }
            x
        }
        assert!(crate::metal::metal().is_some(), "the bridge sets the priorities");
        // The process above normal, as the launcher has it (`WINMAC_PROCESS_PRIORITY=1`); `CROWD_RAISE=0`: as it is.
        if n("CROWD_RAISE", 1) == 1 {
            use windows::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
            // SAFETY: the pseudo-handle of this process.
            unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) }.unwrap();
        }
        let began = Instant::now();
        std::hint::black_box(spin(20_000_000));
        let per_ms = (20_000_000.0 / (began.elapsed().as_secs_f64() * 1e3)) as u64;
        let ways = ["no streaming", "normal", "below normal", "utility"];
        let mut frames: [Vec<f64>; 4] = Default::default();
        let mut rates = [0.0f64; 4];
        // An order of chance, the same each time: a fixed one favours who comes after a rest.
        for turn in [2usize, 0, 3, 1, 1, 3, 2, 0, 3, 1, 0, 2, 1, 2, 0, 3] {
            let stop = Arc::new(AtomicBool::new(false));
            let (inflated, taken, left) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let gate = Arc::new(Barrier::new(jobs + 1));
            let mut threads = Vec::new();
            for _ in 0..busy {
                let stop = stop.clone();
                threads.push(std::thread::spawn(move || while !stop.load(Relaxed) { std::hint::black_box(spin(per_ms / 4)); }));
            }
            for _ in 0..if turn == 0 { 0 } else { streams } {
                let (stop, inflated) = (stop.clone(), inflated.clone());
                threads.push(std::thread::spawn(move || {
                    match turn {
                        // SAFETY: this thread's own.
                        2 => drop(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(-1)) }),
                        3 => drop(crate::metal::bridge::swap_current_thread_priority(20).expect("the priority taken")),
                        _ => {}
                    }
                    while !stop.load(Relaxed) {
                        std::hint::black_box(spin(per_ms / 2));
                        inflated.fetch_add(1, Relaxed);
                    }
                }));
            }
            // Three joins a frame of 24 parts of 0.7 ms, with 2 ms of the main thread's own between them.
            let part = move |taken: &AtomicUsize, left: &AtomicUsize| {
                while taken.fetch_add(1, Relaxed) < 24 {
                    std::hint::black_box(spin(per_ms * 7 / 10));
                    left.fetch_sub(1, std::sync::atomic::Ordering::Release);
                }
            };
            for _ in 0..jobs {
                let (stop, taken, left, gate) = (stop.clone(), taken.clone(), left.clone(), gate.clone());
                threads.push(std::thread::spawn(move || loop {
                    gate.wait();
                    if stop.load(Relaxed) {
                        return;
                    }
                    part(&taken, &left);
                }));
            }
            let start = Instant::now();
            while start.elapsed().as_millis() < 1500 {
                let frame = Instant::now();
                for _ in 0..3 {
                    std::hint::black_box(spin(per_ms * 2));
                    taken.store(0, Relaxed);
                    left.store(24, Relaxed);
                    gate.wait();
                    part(&taken, &left);
                    while left.load(std::sync::atomic::Ordering::Acquire) != 0 {
                        std::thread::yield_now();
                    }
                }
                if start.elapsed().as_millis() > 200 {
                    frames[turn].push(frame.elapsed().as_secs_f64() * 1e3);
                }
            }
            rates[turn] += inflated.load(Relaxed) as f64 / 2.0 / start.elapsed().as_secs_f64() / 1e3 / 4.0;
            stop.store(true, Relaxed);
            gate.wait();
            for t in threads {
                t.join().unwrap();
            }
        }
        for (way, (mut took, rate)) in ways.iter().zip(frames.into_iter().zip(rates)) {
            took.sort_by(f64::total_cmp);
            let at = |q: f64| took[((took.len() - 1) as f64 * q) as usize];
            println!("{jobs} jobs, {busy} busy, {streams} streams, {way:<12} frame {:.1} ms, P95 {:.1}, P99 {:.1}; streaming {rate:.2} cores' work",
                took.iter().sum::<f64>() / took.len() as f64, at(0.95), at(0.99));
        }
    }
}
