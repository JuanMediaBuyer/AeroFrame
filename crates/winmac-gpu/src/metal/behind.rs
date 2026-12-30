//! mac (`WINMAC_DSTORAGE_BEHIND`; off): the threads that read and inflate streamed files stand behind the title's for the
//! performance cores.
//!
//! In 276 minutes on a 16 GB M5 Air the title used 6.5 of ten cores on average, and 72 stretches of 5 s with a frame over 100 ms that
//! nothing on our side explains had twice the reads of the stretches around them, with the GPU out of work twice as often. Under
//! such a burst the workers run at the rank of the threads a frame waits for. In a model (`helper_rank`, eight threads of a
//! fork-and-join frame, one busy beside them and four that inflate; the title was not measured) at macOS's utility rank:
//!
//! | workers | a frame | P99 | their work |
//! |---|---|---|---|
//! | none | 15.3 ms | 15.4 | |
//! | normal | 20.4 | 23.5 | 3.3 cores |
//! | below normal | 17.4 | 22.7 | 2.5 |
//! | utility | 16.5 | 18.2 | 2.4 |
//!
//! Only the reading and inflating is done there. Before a worker takes the queues' lock it has the priority back that it had: a
//! thread with no core that holds it would have the title wait. It is the one the kernel says, not macOS's default: the
//! process runs above normal (`WINMAC_PROCESS_PRIORITY`), where the title's threads are at 40 and the default, 31, is behind
//! them too.
//!
//! With cores to spare they lose little. What the title queued at a high priority keeps its rank, and so does a read
//! that has waited for [`MOST`]: streaming that falls behind shows as missing things, which is worse.

use std::cell::Cell;
use std::time::Duration;

static SIDE: super::letgo::Sided = super::letgo::Sided::new("WINMAC_DSTORAGE_BEHIND", "behind", "");

/// The longest a read may have waited and still be done behind.
pub const MOST: Duration = Duration::from_millis(400);

/// Once a present.
pub(super) fn frame() {
    SIDE.frame();
}

/// The scheduling priority of macOS's utility class.
const UTILITY: u64 = 20;

/// Whether a read is done behind the title's threads: `high`, the title's own priority for it; `waited`, how long the read
/// has waited.
fn stands_back(on: bool, high: bool, waited: Duration) -> bool {
    on && !high && waited < MOST
}

thread_local! {
    /// The priority this thread had before it went behind.
    static BEFORE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Before a worker's read: whether it is done behind the title's threads. The thread's Windows priority must not be told
/// until [`streamed_read_done`]: Wine would undo it.
pub fn streamed_read_behind(high: bool, waited: Duration) -> bool {
    // On for good, it holds from the first read, which comes before the first present.
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        if std::env::var("WINMAC_DSTORAGE_BEHIND").is_ok_and(|v| v.trim() == "1") {
            SIDE.frame();
        }
    });
    if !stands_back(SIDE.on(), high, waited) {
        return false;
    }
    BEFORE.set(super::bridge::swap_current_thread_priority(UTILITY));
    BEFORE.get().is_some()
}

/// After its read: this thread has the priority again that it had.
pub fn streamed_read_done() {
    if let Some(before) = BEFORE.take() {
        super::bridge::swap_current_thread_priority(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urgent_and_late_reads_keep_their_rank() {
        let short = Duration::from_millis(20);
        assert!(stands_back(true, false, short));
        assert!(!stands_back(false, false, short));
        assert!(!stands_back(true, true, short));
        assert!(!stands_back(true, false, MOST));
    }

    /// Down for the read and back to what the thread had, whatever Windows priority that was.
    #[test]
    fn a_thread_goes_behind_and_comes_back() {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY};
        if super::super::metal().is_none() {
            return;
        }
        let now = || super::super::bridge::swap_current_thread_priority(UTILITY).unwrap();
        for windows in [-1, 0, 1, 2] {
            std::thread::spawn(move || {
                // SAFETY: this thread's own.
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(windows)) }.unwrap();
                let had = now();
                super::super::bridge::swap_current_thread_priority(had).unwrap();
                println!("Windows {windows}: {had}");
                SIDE.force(false);
                assert!(!streamed_read_behind(false, Duration::ZERO));
                SIDE.force(true);
                assert!(!streamed_read_behind(true, Duration::ZERO) && !streamed_read_behind(false, MOST));
                let began = std::time::Instant::now();
                for _ in 0..2000 {
                    assert!(streamed_read_behind(false, Duration::ZERO));
                    streamed_read_done();
                }
                println!("down and up: {:.2} us", began.elapsed().as_secs_f64() * 1e6 / 2000.0);
                // Work in between: the kernel's own figure sinks with it, what comes back must not.
                assert!(streamed_read_behind(false, Duration::ZERO));
                while began.elapsed() < Duration::from_millis(300) {
                    std::hint::spin_loop();
                }
                assert_eq!(now(), UTILITY);
                streamed_read_done();
                assert_eq!(now(), had);
                // Done twice, or with nothing to undo, it leaves the thread alone.
                streamed_read_done();
                assert_eq!(now(), UTILITY);
                SIDE.unforce();
            })
            .join()
            .unwrap();
        }
    }
}
