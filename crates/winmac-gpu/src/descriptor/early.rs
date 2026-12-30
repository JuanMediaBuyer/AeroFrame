//! mac: the title's told heap slots ([`super::reports`]) mirrored as its lists close, not all of them at the submission
//! that needs them (`WINMAC_METAL_HEAP_EARLY`; off).
//!
//! About 71,000 slots a frame are told, nine in ten of them of new records, and every submission mirrored what had been
//! told since the last one before the GPU got anything: 8.5 ms a frame of the submitting thread (91 minutes, 2026-12-21).
//! Where that was under 6 ms a frame took 0.3 ms longer than its GPU time, over 10 ms 7.4 ms. The records are written
//! while lists are recorded, so a thread of its own can mirror them meanwhile. The recording threads have always done so
//! for the slots their tables name, under the same slot locks.
//!
//! What a submission may count on is as before: each slot told before it is mirrored when the GPU gets it. The thread
//! takes marks and mirrors their slots in one piece under [`Gate`]'s lock, and a submission takes the rest under it: it
//! waits for one piece at the most.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex};

/// Between the thread that mirrors ahead and the submissions.
pub(crate) struct Gate {
    piece: Mutex<()>,
    /// Submissions that are at the gate: the thread leaves them the rest.
    wanted: AtomicU32,
    rung: Mutex<bool>,
    bell: Condvar,
}

impl Gate {
    pub(crate) const fn new() -> Self {
        Self { piece: Mutex::new(()), wanted: AtomicU32::new(0), rung: Mutex::new(false), bell: Condvar::new() }
    }

    /// A submission's `take` of all marks: with no piece under way, whose slots would be neither in it nor mirrored.
    pub(crate) fn taking<T>(&self, take: impl FnOnce() -> T) -> T {
        self.wanted.fetch_add(1, Ordering::AcqRel);
        let guard = self.piece.lock().unwrap_or_else(|e| e.into_inner());
        let taken = take();
        drop(guard);
        self.wanted.fetch_sub(1, Ordering::AcqRel);
        taken
    }

    /// The thread's round: `piece` takes some marks and mirrors their slots, and says whether there may be more.
    pub(crate) fn round(&self, mut piece: impl FnMut() -> bool) {
        while self.wanted.load(Ordering::Acquire) == 0 {
            let guard = self.piece.lock().unwrap_or_else(|e| e.into_inner());
            let more = piece();
            drop(guard);
            if !more {
                return;
            }
        }
    }

    /// There may be something to mirror.
    pub(crate) fn ring(&self) {
        let mut rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        if !std::mem::replace(&mut *rung, true) {
            drop(rung);
            self.bell.notify_one();
        }
    }

    pub(crate) fn wait(&self) {
        let mut rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        while !*rung {
            rung = self.bell.wait(rung).unwrap_or_else(|e| e.into_inner());
        }
        *rung = false;
    }
}

#[cfg(windows)]
pub(crate) use live::{log, ring, taking, turn};

#[cfg(windows)]
mod live {
    use super::Gate;
    use crate::descriptor::{Heap, SHADER_HEAPS, increment, reports, told_ranges};
    use crate::metal::letgo::{Mode, Turns, mode};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};

    static GATE: Gate = Gate::new();
    /// Whether the thread mirrors ahead at this moment.
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static SLOTS: AtomicU64 = AtomicU64::new(0);
    static ROUNDS: AtomicU64 = AtomicU64::new(0);
    static BUSY_NS: AtomicU64 = AtomicU64::new(0);

    /// Slots a piece takes, by whole chunks of marks: about 0.15 ms.
    const PIECE: u32 = 1024;

    fn set() -> Mode {
        static MODE: OnceLock<Mode> = OnceLock::new();
        *MODE.get_or_init(|| {
            let set = mode(std::env::var("WINMAC_METAL_HEAP_EARLY").ok().as_deref());
            if set != Mode::Off {
                tracing::info!(mode = ?set, "WINMAC_METAL_HEAP_EARLY: told heap slots are mirrored as lists close");
            }
            set
        })
    }

    /// Once a present: whether the thread has this moment.
    pub(crate) fn turn() {
        static BEGAN: OnceLock<std::time::Instant> = OnceLock::new();
        static TURNS: Mutex<Option<Turns>> = Mutex::new(None);
        let active = match set() {
            Mode::Off => return,
            Mode::On => true,
            Mode::Sides(window) => {
                let at = BEGAN.get_or_init(std::time::Instant::now).elapsed();
                let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(line) = turns.get_or_insert_with(|| Turns::named("heap", window)).frame(at) {
                    tracing::info!("{line}");
                }
                window.is_b(at)
            }
        };
        ACTIVE.store(active && runs(), Ordering::Relaxed);
    }

    /// A list closed.
    #[inline]
    pub(crate) fn ring() {
        if ACTIVE.load(Ordering::Relaxed) {
            GATE.ring();
        }
    }

    /// A submission's taking of the told slots.
    pub(crate) fn taking<T>(take: impl FnOnce() -> T) -> T {
        // A piece can be under way after the thread's turn: asked by the setting, not the moment.
        if set() == Mode::Off { take() } else { GATE.taking(take) }
    }

    fn runs() -> bool {
        static RUNS: OnceLock<bool> = OnceLock::new();
        *RUNS.get_or_init(|| {
            std::thread::Builder::new()
                .name("winmac heap mirror".into())
                .spawn(|| {
                    loop {
                        GATE.wait();
                        // A submission waits for the piece under way (`WINMAC_METAL_HELPER_PRIORITY`).
                        crate::helper_rank::follow();
                        let t = std::time::Instant::now();
                        let mut chunk = 0;
                        {
                            // Held throughout: a heap is not dropped while its slots are made. Before the gate, as a
                            // submission's sync has it (the other way round, a heap's registration waiting between
                            // the two would stop both).
                            let heaps = SHADER_HEAPS.read().unwrap_or_else(|e| e.into_inner());
                            GATE.round(|| piece(&heaps, &mut chunk));
                        }
                        ROUNDS.fetch_add(1, Ordering::Relaxed);
                        BUSY_NS.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
                    }
                })
                .is_ok()
        })
    }

    /// Takes the marks of the marked heap from chunk `chunk` on, up to [`PIECE`] slots, and mirrors them.
    fn piece(heaps: &[(u64, u64, usize)], chunk: &mut usize) -> bool {
        for &(start, _, at) in heaps {
            // SAFETY: registered heaps are live (removed when dropped).
            let heap = unsafe { &*(at as *const Heap) };
            if reports::told(start, heap.desc.count) != reports::Told::Use {
                continue;
            }
            let (Some(twin), Some(step)) = (heap.metal_made(), increment(heap.desc.kind)) else { return false };
            let step = u64::from(step);
            let told = reports::take_some(start, chunk, PIECE);
            if told.is_empty() {
                return false;
            }
            let (ranges, slots) = told_ranges(told, start, step, heap.desc.count);
            if !ranges.is_empty() {
                twin.sync_ranges(&ranges, start, step);
            }
            SLOTS.fetch_add(slots, Ordering::Relaxed);
            return true;
        }
        false
    }

    /// With the frame line (`frames` since the last one).
    pub(crate) fn log(frames: f64) {
        if set() == Mode::Off {
            return;
        }
        let [slots, rounds, ns] = [&SLOTS, &ROUNDS, &BUSY_NS].map(|c| c.swap(0, Ordering::Relaxed) as f64 / frames);
        tracing::info!(
            "heap slots mirrored ahead of their submission (WINMAC_METAL_HEAP_EARLY): {slots:.0} a frame in {rounds:.1} rounds, {:.2} ms of the thread",
            ns / 1e6
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64};

    /// Two threads write records and tell of them, one mirrors ahead, one submits: at each submission everything told
    /// before it is mirrored, or newer.
    #[test]
    fn a_submission_finds_all_that_was_told_before_it() {
        const SLOTS: usize = 512;
        struct S {
            gate: Gate,
            record: Vec<AtomicU64>,
            told: Vec<AtomicU8>,
            mirror: Vec<AtomicU64>,
            locks: Vec<Mutex<()>>,
            stop: AtomicBool,
            ahead: AtomicU64,
        }
        impl S {
            fn take(&self, from: &mut usize, most: usize) -> Vec<usize> {
                let mut out = Vec::new();
                while *from < SLOTS && out.len() < most {
                    if self.told[*from].swap(0, Ordering::AcqRel) != 0 {
                        out.push(*from);
                    }
                    *from += 1;
                }
                out
            }
            fn make(&self, slots: &[usize]) {
                for &i in slots {
                    let _slot = self.locks[i].lock().unwrap();
                    self.mirror[i].store(self.record[i].load(Ordering::Acquire), Ordering::Release);
                }
            }
        }
        let s = Arc::new(S {
            gate: Gate::new(),
            record: (0..SLOTS).map(|_| AtomicU64::new(0)).collect(),
            told: (0..SLOTS).map(|_| AtomicU8::new(0)).collect(),
            mirror: (0..SLOTS).map(|_| AtomicU64::new(0)).collect(),
            locks: (0..SLOTS).map(|_| Mutex::new(())).collect(),
            stop: AtomicBool::new(false),
            ahead: AtomicU64::new(0),
        });
        let mut threads: Vec<_> = (0..2)
            .map(|half| {
                let s = s.clone();
                std::thread::spawn(move || {
                    let mut n = half as u64 + 1;
                    while !s.stop.load(Ordering::Relaxed) {
                        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let i = (n >> 40) as usize % (SLOTS / 2) * 2 + half;
                        s.record[i].fetch_add(1, Ordering::AcqRel);
                        s.told[i].store(1, Ordering::Release);
                        if n >> 60 == 0 {
                            s.gate.ring();
                        }
                    }
                })
            })
            .collect();
        threads.push({
            let s = s.clone();
            std::thread::spawn(move || {
                while !s.stop.load(Ordering::Relaxed) {
                    s.gate.wait();
                    let mut from = 0;
                    s.gate.round(|| {
                        let slots = s.take(&mut from, 16);
                        s.make(&slots);
                        s.ahead.fetch_add(slots.len() as u64, Ordering::Relaxed);
                        from < SLOTS
                    });
                }
            })
        });
        for _ in 0..20_000 {
            // What has been told of by now: each record as it was when its mark was last seen set or gone.
            let before: Vec<u64> = s.record.iter().map(|r| r.load(Ordering::Acquire)).collect();
            // A record is told after it is written: these are only sure to be told once a mark follows them.
            for t in &s.told {
                t.store(1, Ordering::Release);
            }
            let slots = s.gate.taking(|| s.take(&mut 0, usize::MAX));
            s.make(&slots);
            for (i, &r) in before.iter().enumerate() {
                assert!(s.mirror[i].load(Ordering::Acquire) >= r, "slot {i}");
            }
        }
        s.stop.store(true, Ordering::Relaxed);
        s.gate.ring();
        threads.into_iter().for_each(|t| t.join().unwrap());
        assert!(s.ahead.load(Ordering::Relaxed) > 0, "the thread had its part");
    }
}
