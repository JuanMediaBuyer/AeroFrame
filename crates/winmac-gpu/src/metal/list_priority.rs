//! mac: `WINMAC_LIST_PRIORITY=1` (off unless set; `sides:...` for turns within one session): the title's recording threads
//! go before its other workers.
//!
//! The title gives its job workers a raised priority (9 above the usual one in the kernel's count) and the threads that
//! record its command lists none, so with every core taken the recorders stand in line while the graphics chip waits for
//! their lists. A thread that has begun [`LISTS`] lists is one of them and runs at [`RAISED`] from there on: ahead of the
//! workers, behind the threads that submit to and wait for the chip. One that the title or we placed as high already, or
//! below the usual, stays as it is.
//!
//! `WINMAC_RECORD_PRIORITY` ([`super::recorders`]) is the same thought at Windows' `THREAD_PRIORITY_HIGHEST`, which Wine
//! makes the workers' own 9: beside them, not ahead.
//!
//! From Silica (`metal/list_priority.rs`, 238b2029, GPL-3.0-or-later, https://github.com/Silica01/Silica), by way of
//! ViceMac (182f428b). Silica measured 1.3 to 1.8 ms a frame in three drives without Wine; nobody has in turns under
//! Rosetta. Changed here: through the bridge's entry for a thread's priority, and in turns.

use std::cell::Cell;

static SIDE: super::letgo::Sided = super::letgo::Sided::new("WINMAC_LIST_PRIORITY", "lists", "");

/// What the kernel gives a thread nobody placed.
const USUAL: u64 = 31;
const RAISED: u64 = USUAL + 14;
const LISTS: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thread {
    /// Has begun so many lists while the switch was on.
    New(u32),
    /// Not ours to raise.
    Left,
    /// The priority it had, and whether it is raised now.
    Recorder(u64, bool),
}

thread_local! {
    static THREAD: Cell<Thread> = const { Cell::new(Thread::New(0)) };
}

/// What a list's beginning makes of its thread. `swap` sets a priority and says the one before, `None` if it stays.
fn step(thread: Thread, wanted: bool, mut swap: impl FnMut(u64) -> Option<u64>) -> Thread {
    match thread {
        Thread::New(n) if wanted && n + 1 < LISTS => Thread::New(n + 1),
        Thread::New(_) if wanted => match swap(RAISED) {
            Some(had) if (USUAL..RAISED).contains(&had) => Thread::Recorder(had, true),
            Some(had) => {
                swap(had);
                Thread::Left
            }
            None => Thread::Left,
        },
        Thread::Recorder(had, raised) if raised != wanted => {
            swap(if wanted { RAISED } else { had });
            Thread::Recorder(had, wanted)
        }
        same => same,
    }
}

/// Once a present: whose turn it is.
pub(super) fn frame() {
    SIDE.frame();
}

/// A command list begins on the calling thread. Two loads when nothing changes.
pub(crate) fn list_begins() {
    let had = THREAD.get();
    let now = step(had, SIDE.on(), super::bridge::swap_current_thread_priority);
    if now != had {
        THREAD.set(now);
        if matches!(had, Thread::New(_)) && !matches!(now, Thread::New(_)) {
            tracing::info!(?now, "WINMAC_LIST_PRIORITY: a thread that records lists");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernel's side: a thread at `at`, after `turns` of so many lists each.
    fn run(mut at: u64, turns: &[(bool, u32)]) -> (u64, Vec<u64>) {
        let (mut thread, mut set) = (Thread::New(0), Vec::new());
        for &(wanted, lists) in turns {
            for _ in 0..lists {
                thread = step(thread, wanted, |p| {
                    set.push(p);
                    Some(std::mem::replace(&mut at, p))
                });
            }
        }
        (at, set)
    }

    #[test]
    fn a_thread_that_records_goes_up_once_and_back_with_the_switch() {
        assert_eq!(run(USUAL, &[(true, LISTS - 1)]), (USUAL, vec![]), "a few lists make no recorder");
        assert_eq!(run(USUAL, &[(true, 5 * LISTS)]), (RAISED, vec![RAISED]));
        assert_eq!(run(33, &[(true, LISTS), (false, 9), (true, 9), (false, 1)]), (33, vec![RAISED, 33, RAISED, 33]));
    }

    #[test]
    fn a_thread_somebody_placed_stays_where_it_was() {
        for at in [4, 20, RAISED, 47, 63] {
            assert_eq!(run(at, &[(true, 3 * LISTS)]), (at, vec![RAISED, at]), "{at}");
        }
        assert_eq!(step(Thread::New(LISTS), true, |_| None), Thread::Left, "the kernel says no");
    }

    #[test]
    fn off_it_does_nothing() {
        assert_eq!(run(USUAL, &[(false, 9 * LISTS)]), (USUAL, vec![]));
    }
}
