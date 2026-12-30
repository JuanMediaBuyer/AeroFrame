//! mac, diagnostics: what the process had of the Mac in a long frame (`WINMAC_METAL_HITCH_MS`).
//!
//! In a session of 276 minutes 85 of 207 frames over 100 ms had neither the GPU, nor uploads, nor a submission, nor a new
//! pipeline in them: the title gave no work. They lie in bursts of streaming, with the memory compressor twice as busy as in the
//! seconds around them, which leaves two causes apart that want opposite cures: threads that stood ready with no core, and
//! threads that waited for a page. macOS counts both for a process; read once a frame (some 10 us) they tell which.

/// Since the process began, all its threads together.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Machine {
    ok: u64,
    /// Threads running.
    cpu_ns: u64,
    /// Threads running or ready to.
    ready_ns: u64,
    faults: u64,
    /// Faults that read from the disk.
    pageins: u64,
    /// Pages taken out of the memory compressor.
    decompressions: u64,
    /// The whole Mac's, not the process's: bytes its memory compressor takes up, bytes that lie packed in it, pages
    /// packed since it started, bytes of swap in use. 0 from a bridge that does not tell.
    pub(crate) compressor: u64,
    pub(crate) packed: u64,
    compressions: u64,
    pub(crate) swap: u64,
}

/// Between two readings `took` nanoseconds apart.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Had {
    /// Cores in use, on average.
    pub(crate) cores: f64,
    /// Threads that stood ready with no core, on average.
    pub(crate) queued: f64,
    pub(crate) faults: u64,
    pub(crate) pageins: u64,
    pub(crate) decompressions: u64,
    /// Pages the whole Mac packed.
    pub(crate) compressions: u64,
}

impl Machine {
    pub(crate) fn read(bridge: super::bridge::Bridge) -> Option<Self> {
        // `ok` 2: with the whole Mac's figures; a bridge that knows none leaves them 0.
        let mut now = Self { ok: 2, ..Self::default() };
        // SAFETY: laid out as `struct machine_args` in `metal-bridge.sh`, which fills it.
        let status = unsafe { bridge.call(super::bridge::Call::Machine, &mut now) };
        (status == 0 && now.ok == 1).then_some(now)
    }

    pub(crate) fn since(&self, before: &Self, took: u64) -> Had {
        let took = took.max(1) as f64;
        let cpu = self.cpu_ns.saturating_sub(before.cpu_ns);
        let ready = self.ready_ns.saturating_sub(before.ready_ns);
        // The kernel's counts are of 32 bits and wrap.
        let count = |now: u64, then: u64| u64::from((now as u32).wrapping_sub(then as u32));
        Had {
            cores: cpu as f64 / took,
            queued: ready.saturating_sub(cpu) as f64 / took,
            faults: count(self.faults, before.faults),
            pageins: count(self.pageins, before.pageins),
            decompressions: count(self.decompressions, before.decompressions),
            compressions: self.compressions.saturating_sub(before.compressions),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_told_against_the_one_before() {
        let a = Machine { ok: 1, cpu_ns: 5_000, ready_ns: 9_000, faults: u64::from(u32::MAX), pageins: 3, decompressions: 7, compressions: 2, ..Machine::default() };
        let b = Machine { ok: 1, cpu_ns: 11_000, ready_ns: 18_000, faults: 1, pageins: 5, decompressions: 7, compressions: 6, ..Machine::default() };
        assert_eq!(b.since(&a, 1_000), Had { cores: 6.0, queued: 3.0, faults: 2, pageins: 2, decompressions: 0, compressions: 4 });
        // A thread that ended takes its time ready with it: never under nothing.
        assert_eq!(a.since(&b, 1_000).queued, 0.0);
    }

    #[test]
    fn busy_threads_are_seen_running() {
        let Some(m) = super::super::metal() else { return };
        let first = Machine::read(m.bridge).expect("the counters");
        let began = std::time::Instant::now();
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| while began.elapsed().as_millis() < 200 { std::hint::spin_loop() });
            }
        });
        let had = Machine::read(m.bridge).expect("the counters").since(&first, began.elapsed().as_nanos() as u64);
        // Other tests run beside this one.
        assert!(had.cores > 1.0, "{had:?}");
    }
}
