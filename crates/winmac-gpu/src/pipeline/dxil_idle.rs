//! `WINMAC_DXIL_IDLE_S=<s>` (off unless set; `0` off): the translated DXIL of shaders that no pipeline was made from for
//! `s` seconds is given back. It is needed only to make pipelines, and what a session keeps of it (264 MiB in 5,388
//! shaders on 23 December) hardly compresses. The next pipeline makes it again from the title's container on disk
//! (`WINMAC_SPILL_SHADERS=1`, without which nothing is given back) and the translation cache. The governor's line tells
//! what is kept. After Silica's a39d7ce, a port of mtl4's cb9712f1 (GPL-3.0).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use super::{DXIL_HELD, SHADERS, SPILL_DIR, Shader, Translated, spill_path, translate};

/// DXIL made again, and the µs it took.
static REMADE: AtomicU64 = AtomicU64::new(0);
static REMADE_US: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since the first call.
fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Translated {
    pub(crate) fn new(
        mut host: winmac_shader::emit::HostShader,
        used: Vec<winmac_shader::UsedResource>,
        format: bool,
    ) -> Translated {
        let dxil: Arc<[u8]> = std::mem::take(&mut host.dxil).into();
        Translated {
            host,
            used,
            format,
            dxil: Mutex::new(Some(dxil)),
            dxil_used_ms: AtomicU64::new(now_ms()),
            remake: OnceLock::new(),
        }
    }

    /// The host's DXIL container: the one kept, or made again. Empty, and said, if that fails: the pipeline is refused.
    pub(crate) fn dxil(&self) -> Arc<[u8]> {
        self.dxil_from(SPILL_DIR.get().map(PathBuf::as_path))
    }

    /// [`Translated::dxil`], with the containers in `dir`.
    fn dxil_from(&self, dir: Option<&Path>) -> Arc<[u8]> {
        self.dxil_used_ms.store(now_ms(), Relaxed);
        let mut slot = self.dxil.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dxil) = &*slot {
            return dxil.clone();
        }
        let started = Instant::now();
        let made = self.remake.get().and_then(|(full, stage, options)| {
            let container = crate::read_file(&spill_path(dir?, full)).ok()?;
            let made = translate(stage, &container, *options).0.ok()?;
            made.dxil.lock().unwrap_or_else(|e| e.into_inner()).take()
        });
        REMADE.fetch_add(1, Relaxed);
        REMADE_US.fetch_add(started.elapsed().as_micros() as u64, Relaxed);
        let Some(dxil) = made else {
            // Not kept: the next pipeline tries again.
            tracing::warn!("a shader's DXIL that was given back could not be made again");
            return Arc::from(Vec::new());
        };
        DXIL_HELD.fetch_add(dxil.len() as u64, Relaxed);
        *slot = Some(dxil.clone());
        dxil
    }

    /// Gives the DXIL back if nobody asked for it since `idle_ms` before `now` and its container is in `dir`; its bytes.
    fn give_back(&self, now: u64, idle_ms: u64, dir: &Path) -> usize {
        let Some((full, ..)) = self.remake.get() else { return 0 };
        if now.saturating_sub(self.dxil_used_ms.load(Relaxed)) < idle_ms {
            return 0;
        }
        let mut slot = self.dxil.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() || !spill_path(dir, full).is_file() {
            return 0;
        }
        let bytes = slot.take().map_or(0, |dxil| dxil.len());
        DXIL_HELD.fetch_sub(bytes as u64, Relaxed);
        bytes
    }
}

/// Starts the thread that gives DXIL back, if the switch asks for it.
pub(super) fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let idle = std::env::var("WINMAC_DXIL_IDLE_S").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
        let Some(dir) = SPILL_DIR.get().filter(|_| idle > 0) else { return };
        tracing::info!(idle_s = idle, "WINMAC_DXIL_IDLE_S: the DXIL of idle shaders is given back");
        let _ = std::thread::Builder::new().name("winmac dxil idle".into()).spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                sweep(idle * 1000, dir);
            }
        });
    });
}

fn sweep(idle_ms: u64, dir: &Path) {
    let all: Vec<Arc<Shader>> = SHADERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default();
    let now = now_ms();
    let (mut shaders, mut bytes) = (0, 0);
    for shader in &all {
        let given = shader.translated.get().and_then(Option::as_ref).map_or(0, |t| t.give_back(now, idle_ms, dir));
        shaders += usize::from(given > 0);
        bytes += given;
    }
    tracing::info!(
        shaders,
        mib = bytes >> 20,
        kept_mib = DXIL_HELD.load(Relaxed) >> 20,
        remade = REMADE.swap(0, Relaxed),
        remade_ms = REMADE_US.swap(0, Relaxed) / 1000,
        "idle shaders' DXIL given back"
    );
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Given back only when idle and with its container on disk, and the same bytes when asked for again; without the
    /// container it is said and nothing is remembered, so a later try finds it.
    #[test]
    fn dxil_given_back_comes_again_the_same() {
        let bytes = super::super::thread_dispatch_tests::texel_per_thread_container();
        let full = *blake3::hash(&bytes).as_bytes();
        let dir = tempfile::tempdir().unwrap();
        let t = translate("compute", &bytes, None).0.expect("translates");
        let first = t.dxil();
        assert!(!first.is_empty() && t.host.dxil.is_empty());
        let later = now_ms() + 10_000;
        assert_eq!(t.give_back(later, 5000, dir.path()), 0, "nothing makes it again");
        t.remake.set((full, "compute", None)).unwrap();
        assert_eq!(t.give_back(later, 5000, dir.path()), 0, "its container is not on disk");
        let path = spill_path(dir.path(), &full);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(t.give_back(later, 60_000, dir.path()), 0, "not idle");
        // What the shader's first translation counted.
        DXIL_HELD.fetch_add(first.len() as u64, Relaxed);
        assert_eq!(t.give_back(later, 5000, dir.path()), first.len());
        assert_eq!(t.give_back(later, 5000, dir.path()), 0, "given back once");
        std::fs::rename(&path, dir.path().join("away")).unwrap();
        assert!(t.dxil_from(Some(dir.path())).is_empty());
        std::fs::rename(dir.path().join("away"), &path).unwrap();
        assert!(t.dxil_from(Some(dir.path())) == first, "other DXIL came");
    }
}
