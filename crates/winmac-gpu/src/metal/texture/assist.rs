use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

pub(super) struct Helpers {
    /// Threads of their own; `None`: the global pool's.
    pool: Option<rayon::ThreadPool>,
    limit: usize,
    pending: Arc<AtomicUsize>,
}

/// The global pool's threads as helpers (`WINMAC_METAL_UPLOAD_NEAR`): the caller works too and never waits for one
/// that has not begun.
pub(super) fn global() -> &'static Helpers {
    static GLOBAL: OnceLock<Helpers> = OnceLock::new();
    GLOBAL.get_or_init(|| Helpers { pool: None, limit: rayon::current_num_threads().clamp(2, 8) - 1, pending: Arc::default() })
}

/// The helpers: with `WINMAC_UPLOAD_ASSIST=1`, and while `WINMAC_METAL_HELPER_PRIORITY` has its helpers raised (the
/// global pool's threads, one a core, are too many to raise).
pub(super) fn pool() -> Option<&'static Helpers> {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static HELPERS: OnceLock<Option<Helpers>> = OnceLock::new();
    if !crate::helper_rank::raised() && !*ASKED.get_or_init(|| crate::switch::on("WINMAC_UPLOAD_ASSIST")) {
        return None;
    }
    HELPERS
        .get_or_init(|| {
            Helpers::new(3)
                .map_err(|error| tracing::warn!(%error, "using global pool for texture uploads"))
                .ok()
        })
        .as_ref()
}

impl Helpers {
    fn new(threads: usize) -> Result<Self, rayon::ThreadPoolBuildError> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("upload {index}"))
            .build()?;
        Ok(Self {
            limit: pool.current_num_threads(),
            pool: Some(pool),
            pending: Arc::default(),
        })
    }

    pub(super) fn run<Output: Send + 'static>(
        &self,
        count: usize,
        encode: impl Fn(usize) -> Output + Send + Sync + 'static,
    ) -> Vec<Output> {
        let next = AtomicUsize::new(0);
        let (send, receive) = mpsc::channel();
        let consume = Arc::new(move || {
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= count {
                    break;
                }
                let result = catch_unwind(AssertUnwindSafe(|| encode(index)));
                if send.send((index, result)).is_err() {
                    break;
                }
            }
        });
        let limit = self.limit;
        for _ in 0..count.saturating_sub(1).min(limit) {
            if self
                .pending
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |pending| {
                    (pending < limit).then_some(pending + 1)
                })
                .is_err()
            {
                break;
            }
            let pending = self.pending.clone();
            let weak = Arc::downgrade(&consume);
            let own = self.pool.is_some();
            let job = move || {
                // The global pool's threads keep their priority: they do other work too.
                if own {
                    crate::helper_rank::follow();
                }
                if let Some(run) = weak.upgrade() {
                    run();
                }
                pending.fetch_sub(1, Ordering::Relaxed);
            };
            match &self.pool {
                Some(pool) => pool.spawn(job),
                None => rayon::spawn(job),
            }
        }
        consume();
        drop(consume);
        let mut results: Vec<_> = receive.iter().take(count).collect();
        assert_eq!(results.len(), count);
        results.sort_unstable_by_key(|item| item.0);
        results
            .into_iter()
            .map(|(_, result)| result.unwrap_or_else(|error| resume_unwind(error)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_finishes_without_waiting_for_busy_workers() {
        let helpers = Helpers::new(1).unwrap();
        let (started, ready) = mpsc::channel();
        let (release, waiting) = mpsc::channel();
        helpers.pool.as_ref().unwrap().spawn(move || {
            started.send(()).unwrap();
            let _ = waiting.recv_timeout(std::time::Duration::from_secs(5));
        });
        ready.recv().unwrap();
        let caller = std::thread::current().id();
        for _ in 0..2 {
            let output = helpers.run(8, move |index| {
                assert_eq!(std::thread::current().id(), caller);
                index
            });
            assert_eq!(output, (0..8).collect::<Vec<_>>());
            assert_eq!(helpers.pending.load(Ordering::Relaxed), 1);
        }
        release.send(()).unwrap();
    }

    #[test]
    fn a_late_first_bucket_keeps_its_position() {
        let helpers = Helpers::new(1).unwrap();
        let (send, receive) = mpsc::channel();
        let waiting = std::sync::Mutex::new(receive);
        let output = helpers.run(2, move |index| {
            if index == 0 {
                waiting
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            } else {
                send.send(()).unwrap();
            }
            (index, std::thread::current().id())
        });
        assert_eq!((output[0].0, output[1].0), (0, 1));
        assert_ne!(output[0].1, output[1].1);
    }

    #[test]
    fn each_bucket_runs_once_and_results_keep_their_order() {
        let helpers = Helpers::new(3).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..100 {
            let counter = calls.clone();
            let output = helpers.run(8, move |index| {
                counter.fetch_add(1, Ordering::Relaxed);
                if index.is_multiple_of(2) {
                    std::thread::yield_now();
                }
                index
            });
            assert_eq!(output, (0..8).collect::<Vec<_>>());
        }
        assert_eq!(calls.load(Ordering::Relaxed), 800);
    }
}
