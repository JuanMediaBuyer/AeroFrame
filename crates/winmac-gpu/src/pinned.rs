//! mac (`WINMAC_PIN_TABLES=1`, off unless set; ported from Silica01/Silica `ef81c10`, GPL-3.0):
//! Tables read heavily on nearly every frame (descriptor slot tables and placed-view shape slabs)
//! are locked into RAM (`VirtualLock` -> `mlock` in Wine). Under 16 GB unified memory pressure,
//! macOS otherwise compresses and decompresses these hot tables repeatedly while driving.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("WINMAC_PIN_TABLES").is_ok_and(|v| v.trim() != "" && v.trim() != "0"))
}

static PINNED: AtomicU64 = AtomicU64::new(0);

/// Keeps `[at, at + bytes)` of committed process memory resident until [`unpin`] or drop.
pub(crate) fn pin(at: usize, bytes: usize) {
    if bytes == 0 || !on() {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{Foundation::GetLastError, System::Memory::VirtualLock};
        // SAFETY: committed heap/slab memory owned by caller; contents unchanged.
        if unsafe { VirtualLock(at as *const _, bytes) } == 0 {
            // SAFETY: plain query.
            let error = unsafe { GetLastError() };
            tracing::warn!(mb = bytes >> 20, error, "WINMAC_PIN_TABLES: table could not be locked in memory");
            return;
        }
    }
    let all = PINNED.fetch_add(bytes as u64, Relaxed) + bytes as u64;
    tracing::info!(kb = bytes >> 10, all_mb = all >> 20, "WINMAC_PIN_TABLES: pinned table in memory");
}

/// Unlocks a range previously passed to [`pin`] before it is freed.
pub(crate) fn unpin(at: usize, bytes: usize) {
    if bytes == 0 || !on() {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Memory::VirtualUnlock;
        // SAFETY: paired with `pin`; harmless if the OS declined to lock it.
        if unsafe { VirtualUnlock(at as *const _, bytes) } == 0 {
            return;
        }
    }
    PINNED.fetch_sub(bytes as u64, Relaxed);
}
