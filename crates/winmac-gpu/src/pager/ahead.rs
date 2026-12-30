//! `WINMAC_ARENA_AHEAD` (off unless set; `1`, or `sides:...` for turns): the arena's next step is made memory before a
//! hand-out needs it.
//!
//! A step of 32 MiB was committed by the title's thread that asked for the block, with the title's own lock held: 53 to 365
//! times in a session of a 16 GB Mac, 38 to 50 ms each, over 100 at worst, and the five-second windows with one had twice the
//! frames over 60 ms of those without (four sessions; streaming is heavier in those too). Blocks are handed out from the
//! lowest address up, so the step needed next is known: the lowest of the half that is not committed. With this on the thread
//! that gives empty steps back ([`super::reaper`]) commits that one, under no lock of the title's or the allocator's, whenever a half has no
//! empty step; and [`KEEP`] empty ones a half stay, so that a step given back is not made again seconds later. Up to 128 MiB
//! more stand committed for it.
//!
//! That steps should stay is vodka's `LARP_ARENA_KEEP`, by way of Silica (29de969, GPL-3.0).

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{AHEAD, HELD_NS, IDLE_STEPS, State, add, state, step_pages};
use crate::metal::letgo::Sided;

pub(crate) static SIDE: Sided = Sided::new("WINMAC_ARENA_AHEAD", "arena", "");

/// The empty steps of a half that stay committed while this is on, the lowest.
pub(super) const KEEP: usize = 2;

/// The step made ahead last, and whether the host made it.
static DONE: Mutex<Option<(usize, bool)>> = Mutex::new(None);
static MADE: Condvar = Condvar::new();
/// Whether a hand-out took a step since the thread last looked.
static TAKEN: Mutex<bool> = Mutex::new(false);
static WAKE: Condvar = Condvar::new();

/// A hand-out took an empty step, or made one.
pub(super) fn taken() {
    if SIDE.on() {
        *TAKEN.lock().unwrap_or_else(|e| e.into_inner()) = true;
        WAKE.notify_one();
    }
}

/// Until a hand-out takes a step, `most` at most.
pub(super) fn rest(most: Duration) {
    let taken = TAKEN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut taken, _) = WAKE.wait_timeout_while(taken, most, |taken| !*taken).unwrap_or_else(|e| e.into_inner());
    *taken = false;
}

/// Waits for the step that is being made; whether the host made it. The one who makes it needs neither the allocator's
/// lock nor the title's to get there, both of which the caller holds.
pub(super) fn wait(step: usize) -> bool {
    let started = Instant::now();
    let done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let done = MADE.wait_while(done, |done| done.is_none_or(|(s, _)| s != step)).unwrap_or_else(|e| e.into_inner());
    add(HELD_NS, started.elapsed().as_nanos() as u64);
    done.is_some_and(|(_, ok)| ok)
}

/// Makes the next step of each half that has no empty one. False if the host refused one.
pub(super) fn fill() -> bool {
    for gpu in [false, true] {
        let next = state().as_mut().and_then(|st| st.next_ahead(gpu).map(|step| (step, st.step_range(step), st.committer)));
        let Some((step, (at, len), committer)) = next else { continue };
        let ok = committer(at, len, gpu);
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some((step, ok));
        MADE.notify_all();
        if let Some(st) = state().as_mut() {
            st.made_ahead(step, ok);
        }
        if !ok {
            return false;
        }
    }
    true
}

impl State {
    pub(super) fn steps_in_half(&self, gpu: bool) -> std::ops::Range<usize> {
        let first_gpu = self.half.div_ceil(step_pages()) as usize;
        if gpu { first_gpu..self.steps.len() } else { 0..first_gpu }
    }

    /// The step to make for a half that is in use and has no empty one: marked as being made.
    fn next_ahead(&mut self, gpu: bool) -> Option<usize> {
        let half = self.steps_in_half(gpu);
        let steps = &self.steps[half.clone()];
        if !steps.iter().any(|s| s.live > 0) || steps.iter().any(|s| s.committed && !s.decommitting && s.live == 0) {
            return None;
        }
        let step = half.start + steps.iter().position(|s| !s.committed && !s.decommitting && !s.committing)?;
        *DONE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.steps[step].committing = true;
        Some(step)
    }

    /// The step is made (or refused): empty from now. By whoever comes first, its maker or a hand-out that waited for it.
    pub(super) fn made_ahead(&mut self, step: usize, ok: bool) {
        let len = self.step_range(step).1 as u64;
        let s = &mut self.steps[step];
        if !std::mem::take(&mut s.committing) || !ok {
            return;
        }
        s.committed = true;
        s.idle = Some(Instant::now());
        IDLE_STEPS.fetch_add(1, super::Relaxed);
        super::COMMITTED.fetch_add(len, super::Relaxed);
        add(AHEAD, 1);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::super::tests::{STEP, STEPS_COMMITTED, STEPS_GONE, TURN, arena, destination, map};
    use super::super::{Locked, alloc_map_locked, free_map_locked};
    use super::*;

    /// (being made or committed, empty) of the first steps of the CPU's half.
    fn steps(n: usize) -> Vec<(bool, bool)> {
        let st = state();
        let st = st.as_ref().unwrap();
        st.steps[..n].iter().map(|s| (s.committed, s.live == 0)).collect()
    }

    /// The step after the one in use is made before it is needed, the hand-out that comes to it makes none, and of the
    /// empty ones the lowest stay.
    #[test]
    fn the_next_step_stands_ready() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let (title, base) = arena(512 << 20);
        assert!(fill());
        assert_eq!(STEPS_COMMITTED.load(Relaxed), 0, "nothing is in use");
        let alloc = |bytes: u64| {
            let mut m = map(&[bytes], &[]);
            // SAFETY: a map of the title's shape, ours.
            assert!(unsafe { alloc_map_locked(m.as_mut_ptr(), Locked::of(title)) }.is_ok());
            m
        };
        let first = alloc(1 << 20);
        assert_eq!(steps(3), [(true, false), (false, true), (false, true)]);
        assert!(fill() && fill());
        assert_eq!(STEPS_COMMITTED.load(Relaxed), 2, "one more, of the half in use, and once");
        assert_eq!(steps(3), [(true, false), (true, true), (false, true)]);
        assert_eq!(IDLE_STEPS.load(Relaxed), 1);
        let second = alloc(32 << 20);
        assert_eq!(destination(&second, 0), base + STEP, "the step that stood ready");
        assert_eq!((STEPS_COMMITTED.load(Relaxed), IDLE_STEPS.load(Relaxed)), (2, 0), "none was made for it");
        assert!(fill());
        let third = alloc(32 << 20);
        assert_eq!((destination(&third, 0), STEPS_COMMITTED.load(Relaxed)), (base + 2 * STEP, 3));
        for mut m in [first, second, third] {
            // SAFETY: as above.
            unsafe { free_map_locked(m.as_mut_ptr(), Locked::of(title)) };
        }
        let later = Instant::now() + Duration::from_secs(1);
        let (due, gone) = state().as_mut().unwrap().collect_reap(later, KEEP);
        assert_eq!(due.iter().map(|d| d.0).collect::<Vec<_>>(), [2], "the lowest two stay");
        let results: Vec<_> = due.iter().map(|&(step, at, len)| (step, len, gone(at, len))).collect();
        assert_eq!((state().as_mut().unwrap().finish_reap(&results), STEPS_GONE.load(Relaxed)), (1, 1));
        assert_eq!(steps(3), [(true, true), (true, true), (false, true)]);
        assert_eq!(super::super::BREACHES.load(Relaxed), 0);
        *state() = None;
        super::super::ARENA[1].store(0, Relaxed);
    }

    static SLOW: AtomicUsize = AtomicUsize::new(0);

    fn slow_commit(_: usize, _: usize, _: bool) -> bool {
        let n = SLOW.fetch_add(1, Relaxed);
        std::thread::sleep(Duration::from_millis(150));
        n != 1
    }

    /// A hand-out that comes while its step is being made waits for it and is not refused; where the host refused it ahead,
    /// the hand-out asks for itself.
    #[test]
    fn a_hand_out_waits_for_the_step_being_made() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        for refused in [false, true] {
            let (title, base) = arena(512 << 20);
            let mut m = map(&[1 << 20], &[]);
            // SAFETY: a map of the title's shape, ours.
            assert!(unsafe { alloc_map_locked(m.as_mut_ptr(), Locked::of(title)) }.is_ok());
            SLOW.store(usize::from(refused), Relaxed);
            state().as_mut().unwrap().committer = slow_commit;
            let making = std::thread::spawn(fill);
            while SLOW.load(Relaxed) == usize::from(refused) {
                std::thread::yield_now();
            }
            let mut big = map(&[32 << 20], &[]);
            // SAFETY: as above.
            assert!(unsafe { alloc_map_locked(big.as_mut_ptr(), Locked::of(title)) }.is_ok());
            assert_eq!(destination(&big, 0), base + STEP);
            assert_eq!(making.join().unwrap(), !refused);
            assert_eq!(SLOW.load(Relaxed), if refused { 3 } else { 1 }, "made once");
            assert_eq!(steps(2), [(true, false), (true, false)]);
            assert_eq!(IDLE_STEPS.load(Relaxed), 0);
            assert!(state().as_ref().unwrap().steps.iter().all(|s| !s.committing));
        }
        *state() = None;
        super::super::ARENA[1].store(0, Relaxed);
    }

    /// With real memory, as in the title: steps that show Metal buffers in both windows are made and given back by one thread
    /// while another hands blocks out, writes them, and finds in both windows what it wrote before it gives them back. Says how
    /// long hand-outs took. `WINMAC_ARENA_TEST_S` seconds each way (1).
    #[test]
    fn blocks_keep_what_was_written_while_steps_come_and_go() {
        use std::sync::atomic::AtomicBool;
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        if crate::metal::metal().is_none() {
            println!("SKIPPED: no bridge");
            return;
        }
        const LEN: usize = 1 << 30;
        let seconds = std::env::var("WINMAC_ARENA_TEST_S").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
        for on in [false, true, true, false] {
            let (title, _) = arena(400 << 20);
            // SAFETY: two reservations of our own, committed whole as the runtime's direct ones are.
            let [base, other] = [0; 2].map(|_| unsafe {
                VirtualAlloc(std::ptr::null(), LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) as usize
            });
            assert!(base != 0 && other != 0 && base % super::super::PAGE == 0);
            super::super::DIRECT.store(true, Relaxed);
            super::super::WINDOW_B.store(other, Relaxed);
            super::super::ARENA[0].store(base, Relaxed);
            *state() = Some(State::new(base, (LEN / super::super::PAGE) as u32));
            let stop = AtomicBool::new(false);
            let give_back = |idle: Duration, keep: usize| {
                let batch = state().as_mut().map(|s| s.collect_reap(Instant::now() - idle, keep));
                let (due, gone) = batch.unwrap();
                let results: Vec<_> = due.iter().map(|&(step, at, len)| (step, len, gone(at, len))).collect();
                state().as_mut().unwrap().finish_reap(&results);
            };
            let mut took: Vec<u128> = Vec::new();
            std::thread::scope(|threads| {
                threads.spawn(|| {
                    while !stop.load(Relaxed) {
                        assert!(!on || fill());
                        give_back(Duration::from_millis(40), if on { KEEP } else { 0 });
                        std::thread::sleep(Duration::from_millis(2));
                    }
                });
                let (mut seed, mut held, mut live) = (0x9E37_79B9_7F4A_7C15_u64, 0_u64, std::collections::VecDeque::new());
                let mut random = move || {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    seed
                };
                let words = |m: &[u8], i: usize, bytes: u64| {
                    let at = destination(m, i);
                    let gpu = at >= base + LEN / 2;
                    (0..bytes as usize / 4096).map(move |p| (at + p * 4096, gpu.then(|| other + (at - base) + p * 4096)))
                };
                let check = |mut m: Vec<u8>, sizes: [u64; 2], stamp: u64| {
                    for (i, &bytes) in sizes.iter().enumerate() {
                        for (k, (at, twin)) in words(&m, i, bytes).enumerate() {
                            for at in std::iter::once(at).chain(twin) {
                                // SAFETY: a page of a block handed out to us, in either window.
                                assert_eq!(unsafe { (at as *const u64).read() }, stamp ^ k as u64, "other bytes at {at:#x}");
                            }
                        }
                    }
                    // SAFETY: a map of the title's shape, ours.
                    unsafe { free_map_locked(m.as_mut_ptr(), Locked::of(title)) };
                    sizes[0] + sizes[1]
                };
                let began = Instant::now();
                let mut stamp = 0_u64;
                while began.elapsed().as_secs_f64() < seconds {
                    // Waves, so that steps empty and fill.
                    let most = if began.elapsed().as_millis() / 150 % 2 == 0 { 300 << 20 } else { 60 << 20 };
                    while held > most {
                        let (m, sizes, stamp) = live.pop_front().unwrap();
                        held -= check(m, sizes, stamp);
                    }
                    let sizes = [((random() % 32) + 1) << 16, ((random() % 128) + 1) << 16];
                    let mut m = map(&sizes[..1], &sizes[1..]);
                    let started = Instant::now();
                    // SAFETY: as above.
                    let given = unsafe { alloc_map_locked(m.as_mut_ptr(), Locked::of(title)) }.is_ok();
                    took.push(started.elapsed().as_micros());
                    if given {
                        stamp += 1 << 32;
                        for (i, &bytes) in sizes.iter().enumerate() {
                            for (k, (at, _)) in words(&m, i, bytes).enumerate() {
                                // SAFETY: as above.
                                unsafe { (at as *mut u64).write(stamp ^ k as u64) };
                            }
                        }
                        held += sizes[0] + sizes[1];
                        live.push_back((m, sizes, stamp));
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                for (m, sizes, stamp) in live {
                    check(m, sizes, stamp);
                }
                stop.store(true, Relaxed);
            });
            give_back(Duration::ZERO, 0);
            assert!(state().as_ref().unwrap().steps.iter().all(|s| !s.committed), "a step stayed");
            took.sort_unstable();
            println!(
                "ahead {}: {} hand-outs, over 1 ms {}, the longest {:.1} ms, in all {:.1} ms",
                u8::from(on),
                took.len(),
                took.iter().filter(|&&t| t > 1000).count(),
                took[took.len() - 1] as f64 / 1e3,
                took.iter().sum::<u128>() as f64 / 1e3
            );
            assert_eq!(super::super::BREACHES.load(Relaxed), 0);
            *state() = None;
            super::super::DIRECT.store(false, Relaxed);
            super::super::WINDOW_B.store(0, Relaxed);
            super::super::ARENA[1].store(0, Relaxed);
            // SAFETY: ours, and nothing is shown in them any more.
            [base, other].into_iter().for_each(|at| assert_ne!(unsafe { VirtualFree(at as *mut _, 0, MEM_RELEASE) }, 0));
        }
    }
}
