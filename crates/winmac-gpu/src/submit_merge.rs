//! mac: when the Metal submit thread merges queued submissions into one
//! command buffer (`crate::metal::queue`'s submit worker). Plain std, so its
//! tests run everywhere.
//!
//! The submit thread merges the non-empty batches already queued behind the
//! one it takes, up to a window of words, so that a backed-up queue makes
//! fewer command buffers. The merged command buffer is committed only once
//! all of it is encoded. When the GPU has already finished everything
//! committed, it then waits for all of that encoding: in the 1080p baseline
//! (`air-1080p-fsr4lite-045`, `WINMAC_METAL_CPU_TIMES=1`) the GPU was idle
//! about 1.3 s of every 5 s, 1.1 s of it before the next command buffer was
//! committed.
//!
//! So with the GPU dry, the batch taken is committed alone, as a lone queued
//! batch always is, and the batches behind it are taken next: the GPU starts
//! on the first while the next is encoded. With work still on the GPU, the
//! window is as before. Nothing is reordered and no wait or barrier changes:
//! each batch is a whole submission of its own, which merging only
//! concatenates. `WINMAC_METAL_DRY_COMMIT=0` merges as before.

/// The words the batches queued behind the one taken may be merged up to:
/// `window` while the GPU has work committed (`completed < committed`),
/// none (the batch taken committed alone) once it has finished all of it.
pub(crate) fn merge_limit(window: usize, enabled: bool, completed: u64, committed: u64) -> usize {
    if enabled && completed >= committed { 0 } else { window }
}

/// `WINMAC_METAL_DRY_COMMIT`: on unless `0`.
pub(crate) fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dry_gpu_takes_the_batch_alone() {
        assert_eq!(merge_limit(56_000, true, 41, 41), 0);
        // The completion word can pass the submit thread's own serial (a present's command buffer).
        assert_eq!(merge_limit(56_000, true, 42, 41), 0);
        // Nothing committed yet.
        assert_eq!(merge_limit(56_000, true, 0, 0), 0);
    }

    #[test]
    fn a_busy_gpu_keeps_the_window() {
        assert_eq!(merge_limit(56_000, true, 40, 41), 56_000);
        assert_eq!(merge_limit(88_000, true, 0, 7), 88_000);
    }

    #[test]
    fn switched_off_it_merges_as_before() {
        assert_eq!(merge_limit(56_000, false, 41, 41), 56_000);
        assert_eq!(merge_limit(56_000, false, 0, 0), 56_000);
    }

    #[test]
    fn the_switch() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(enabled(on), "{on:?}");
        }
        for off in ["0", " 0 "] {
            assert!(!enabled(Some(off)), "{off}");
        }
    }
}
