//! mac: when the Metal memory governor's extra eviction passes stop paying
//! (`crate::metal::governor`, `WINMAC_METAL_GOVERNOR=1`). Plain std, so its
//! tests run everywhere.
//!
//! Past its target the governor asks for a pass every few frames, and every
//! texture made while the use stands past the target asks for one too. On a
//! 16 GB Mac the use stands at the target for whole sessions, and about 3 GiB
//! of it is memory no pass can let go (title memory wrapped and not yet used
//! by GPU work). In such a session (720p, 66 %, a 16 GB M5 Air) the governor
//! ran 190 to 490 passes a minute that let go 0 to 20 MiB a minute between
//! them; each pass walks every texture in the map (some 12,000) on the thread
//! that submits the frame's work.
//!
//! So a governor pass that lets go less than [`LOW_YIELD`] doubles the
//! frames before the next one, up to [`MAX_INTERVAL`]; one that lets go
//! [`LOW_YIELD`] or more puts the interval back to the base. Textures made
//! since the last pass of [`GROWTH_RESET`] or more make one due at the base
//! interval again, so a load's spike is met as before. The regular sweep the
//! pass also is (every 15 frames, `crate::metal::memory::reap`) is not held
//! back: only the governor's extra passes are.

/// A pass that lets go less than this is low-yield.
pub(crate) const LOW_YIELD: u64 = 16 << 20;
/// Textures made since the last pass of this much make a pass due at the
/// base interval, whatever the backoff.
pub(crate) const GROWTH_RESET: u64 = 64 << 20;
/// The longest interval between governor passes, in frames.
pub(crate) const MAX_INTERVAL: u64 = 60;

/// The governor's pass interval and when its last pass ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Backoff {
    /// Frames between passes; the base (`WINMAC_METAL_GOVERNOR_EVERY`) or more.
    interval: u64,
    /// The frame of the last pass; `None` before the first.
    last: Option<u64>,
}

impl Backoff {
    pub(crate) const fn new() -> Self {
        Backoff { interval: 0, last: None }
    }

    /// The interval now, at least `base`.
    pub(crate) fn interval(&self, base: u64) -> u64 {
        self.interval.max(base)
    }

    /// Whether a governor pass may run at `frame`, with `base` frames the
    /// base interval and `grown` bytes of textures made since the last pass.
    pub(crate) fn due(&self, frame: u64, base: u64, grown: u64) -> bool {
        let Some(last) = self.last else { return true };
        let since = frame.saturating_sub(last);
        since >= self.interval(base) || (grown >= GROWTH_RESET && since >= base)
    }

    /// A pass ran at `frame` and let go `freed` bytes.
    pub(crate) fn passed(&mut self, frame: u64, base: u64, freed: u64) {
        self.last = Some(frame);
        self.interval = if freed < LOW_YIELD { (self.interval(base) * 2).min(MAX_INTERVAL.max(base)) } else { base };
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn the_first_pass_is_always_due() {
        assert!(Backoff::new().due(0, 2, 0));
        assert!(Backoff::new().due(1234, 5, 0));
    }

    #[test]
    fn low_yield_passes_double_the_interval_up_to_the_cap() {
        let mut b = Backoff::new();
        let mut frame = 100;
        let mut seen = Vec::new();
        for _ in 0..8 {
            b.passed(frame, 2, MIB);
            seen.push(b.interval(2));
            frame += b.interval(2);
        }
        assert_eq!(seen, [4, 8, 16, 32, 60, 60, 60, 60]);
    }

    #[test]
    fn a_pass_that_pays_returns_to_the_base() {
        let mut b = Backoff::new();
        for f in [10, 14, 22, 38] {
            b.passed(f, 2, 0);
        }
        assert_eq!(b.interval(2), 32);
        b.passed(70, 2, LOW_YIELD);
        assert_eq!(b.interval(2), 2);
        assert!(b.due(72, 2, 0));
        assert!(!b.due(71, 2, 0));
    }

    #[test]
    fn growth_makes_a_pass_due_at_the_base_interval() {
        let mut b = Backoff::new();
        for f in [10, 14, 22, 38, 70] {
            b.passed(f, 2, 0);
        }
        // Backed off to 60 frames: not due 10 frames later without growth.
        assert!(!b.due(80, 2, GROWTH_RESET - 1));
        // With a load's worth of new textures it is, but not before the base interval.
        assert!(b.due(80, 2, GROWTH_RESET));
        assert!(!b.due(71, 2, GROWTH_RESET));
    }

    #[test]
    fn the_cap_never_falls_under_the_base() {
        let mut b = Backoff::new();
        b.passed(0, 100, 0);
        assert_eq!(b.interval(100), 100);
    }
}
