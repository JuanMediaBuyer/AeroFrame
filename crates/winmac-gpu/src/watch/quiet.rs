//! mac (`WINMAC_WATCH_QUIET`, off unless set; ported from Silica01/Silica `ef81c10`, GPL-3.0):
//! An announced write (`super::Writing`) takes its 4 MiB stripe locks only when a block in the
//! range is guarded or another thread currently holds one of those stripes. DirectStorage announces
//! up to ~170 streamed pieces per frame in dense city driving, and ~95% hit unguarded memory.
//!
//! `1`: on. `2`: toggles on/off every `WINDOWS` log windows for A/B comparison in one run.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);
/// `[0]`: announced writes that skipped stripe locks; `[1]`: those that took them.
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
const WINDOWS: u64 = 3;

fn mode() -> u8 {
    static MODE: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("WINMAC_WATCH_QUIET").unwrap_or_default().trim() {
        "" | "0" => 0,
        "2" => 2,
        _ => 1,
    })
}

/// Reads the switch outside any page fault (called on frame summary / first present).
pub(crate) fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if mode() != 0 {
            tracing::info!(
                mode = mode(),
                "WINMAC_WATCH_QUIET: announced writes skip stripe locks where nothing is guarded"
            );
            ON.store(true, Relaxed);
        }
    });
}

pub(super) fn on() -> bool {
    #[cfg(test)]
    return TEST_ON.get();
    #[cfg(not(test))]
    ON.load(Relaxed)
}

pub(super) fn count(none: bool) {
    COUNTS[usize::from(!none)].fetch_add(1, Relaxed);
}

/// Emits per-window stats and flips mode when `WINMAC_WATCH_QUIET=2`.
pub(crate) fn log(frames: f64) {
    if mode() == 0 {
        return;
    }
    let was = ON.load(Relaxed);
    let [none, some] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames.max(1.0));
    if mode() == 2 {
        static WINDOW: AtomicU64 = AtomicU64::new(0);
        ON.store((WINDOW.fetch_add(1, Relaxed) + 1) / WINDOWS % 2 == 0, Relaxed);
    }
    tracing::info!(
        "watch quiet: {} this window, {none:.1} looks/frame skipped locks, {some:.1} locked",
        if was { "on" } else { "off" }
    );
}

#[cfg(test)]
thread_local! {
    static TEST_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn set(on: bool) -> u64 {
    TEST_ON.set(on);
    COUNTS[0].load(Relaxed)
}
