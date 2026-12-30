//! mac: the title's recording threads at a raised priority (`WINMAC_RECORD_PRIORITY`; off).
//!
//! The title's render thread waits for the command lists its job threads record. Those run at normal priority, beside
//! job threads the title itself sets higher; with the CPU full a list stands in line for a core. Raised, a thread that
//! resets a command list, and that the title left at normal priority, runs at `THREAD_PRIORITY_HIGHEST` from there on.
//! A thread the title gave a priority of its own keeps it, and one of WinMac's is never touched.
//!
//! From Florida Driving Sim (`crates/fds-gpu/src/gpu_threads.rs`, GPL-3.0-or-later,
//! https://codeberg.org/RobinWithoutBatman/florida-driving-sim), which measured a frame 4.8 ms shorter with it in one
//! drive on another Mac. Not measured in play here: `sides:<seconds a turn>,<start>,<length>` compares in one session.

use std::cell::Cell;

static SIDE: super::letgo::Sided = super::letgo::Sided::new("WINMAC_RECORD_PRIORITY", "recorder", "");

/// `THREAD_PRIORITY_NORMAL`, `THREAD_PRIORITY_HIGHEST`.
const NORMAL: i32 = 0;
const HIGHEST: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thread {
    /// Has reset no list while the switch was on.
    New,
    /// Not ours to raise.
    Left,
    /// A normal one: raised or not.
    Normal(bool),
}

thread_local! {
    static THREAD: Cell<Thread> = const { Cell::new(Thread::New) };
}

/// What a list's reset makes of its thread: the state from here on and the priority to set, if one is.
fn step(thread: Thread, wanted: bool, own: impl FnOnce() -> Option<i32>) -> (Thread, Option<i32>) {
    let thread = match thread {
        // Nothing is asked of a thread until it matters.
        Thread::New if !wanted => return (Thread::New, None),
        Thread::New if own() == Some(NORMAL) => Thread::Normal(false),
        Thread::New => Thread::Left,
        known => known,
    };
    match thread {
        Thread::Normal(raised) if raised != wanted => (Thread::Normal(wanted), Some(if wanted { HIGHEST } else { NORMAL })),
        same => (same, None),
    }
}

/// Once a present: whose turn it is.
pub(super) fn frame() {
    SIDE.frame();
}

/// A command list was reset on the calling thread. Costs two loads when nothing changes.
pub(crate) fn list_reset() {
    let had = THREAD.get();
    let (now, set) = step(had, SIDE.on(), || {
        // WinMac's threads have names in Rust; of the title's only the first has.
        let ours = std::thread::current().name().is_some_and(|n| n != "title-main");
        (!ours).then(priority)
    });
    if now != had {
        THREAD.set(now);
    }
    if let Some(p) = set {
        set_priority(p);
    }
}

#[cfg(windows)]
fn priority() -> i32 {
    use windows::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};
    // SAFETY: a plain query of this thread itself.
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

#[cfg(windows)]
fn set_priority(p: i32) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
    // SAFETY: a plain call on this thread itself.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(p)) };
}

#[cfg(not(windows))]
fn priority() -> i32 {
    NORMAL
}

#[cfg(not(windows))]
fn set_priority(_: i32) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(own: Option<i32>, wanted: &[bool]) -> Vec<i32> {
        let mut thread = Thread::New;
        let mut set = Vec::new();
        for &w in wanted {
            let (next, p) = step(thread, w, || own);
            thread = next;
            set.extend(p);
        }
        set
    }

    #[test]
    fn a_normal_thread_goes_up_and_down_with_the_switch_and_only_then() {
        assert_eq!(run(Some(NORMAL), &[false, true, true, false, false, true]), [HIGHEST, NORMAL, HIGHEST]);
        assert_eq!(run(Some(NORMAL), &[false; 4]), []);
    }

    #[test]
    fn a_thread_with_a_priority_of_its_own_and_one_of_ours_keep_theirs() {
        for own in [Some(1), Some(2), Some(-1), Some(15), None] {
            assert_eq!(run(own, &[true, false, true]), []);
        }
    }

    #[test]
    fn a_switch_that_is_off_never_asks_for_a_threads_priority() {
        assert_eq!(step(Thread::New, false, || panic!("asked")), (Thread::New, None));
    }
}
