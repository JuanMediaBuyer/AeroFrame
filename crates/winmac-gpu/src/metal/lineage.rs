//! mac, `WINMAC_METAL_LINEAGE=<file>[@<seconds>[,<seconds>...]]` (a diagnostic, off unless set): who writes and who reads
//! each image and buffer, for the few frames that follow each of the times (seconds after the first present; 600 unless
//! given), in the order the GPU is given the work. One file a time, `<file>.1` and on. `tools/metal/lineage.py` reads them:
//! a dispatch whose results nothing reads is work that can be left out, and nothing else shows it.
//!
//! A line is an event, its fields parted by tabs:
//!
//! - `F <frame>`: a present. `P <texture>`: what it shows.
//! - `L <number>`: a segment of a list begins here.
//! - `C <program> <groups or indirect> <flags>`, `D <program>+<program> <flags>`, `X <what>`, then `R` or `W` and one place
//!   each: a dispatch, a draw (indirect or not) and work of ours, copies and clears among it.
//! - `V <hash>` in a dispatch's line: its root constants.
//! - A place is `<address>+<bytes>` for a buffer (and `~<hash>` for what a dispatch found in it, `~<hash>!` where its size
//!   is not known and 4 KiB were read, `~?` over 64 KiB), `<address>:<width>x<height>x<depth or layers>/<mips>,<format>` for an
//!   image, and `=<format>.<dimension>.<words>` for the view of it.
//!
//! The flags: `m` reads title memory at addresses it works out, `M` also writes there, `h` takes descriptors from the heap
//! by a number it works out, `H` also writes through them, `?` a view that could not be told, `skipped` a dispatch this
//! layer leaves out. What reads so may read anything: the tool says where its answer rests on that.
//!
//! A list recorded before the first of the frames is not in the file: the first two frames are not whole.

use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Frames whose lists are noted, and those after them whose submissions are still taken.
const FRAMES: u32 = 8;
const TAIL: u32 = 3;

static NOTING: AtomicBool = AtomicBool::new(false);

/// Whether lists note what they record. The whole cost while nothing is asked for.
#[inline]
pub(crate) fn noting() -> bool {
    NOTING.load(Ordering::Relaxed)
}

/// What a value of the variable asks for.
fn asked(value: &str) -> Option<(String, Vec<Duration>)> {
    let value = value.trim();
    let (file, times) = match value.rsplit_once('@') {
        Some((file, times)) => (file, times),
        None => (value, "600"),
    };
    let mut times: Vec<Duration> = times.split(',').map(|t| t.trim().parse::<u32>().ok().map(|s| Duration::from_secs(s.into()))).collect::<Option<_>>()?;
    times.sort();
    (!file.is_empty() && !times.is_empty()).then(|| (file.to_string(), times))
}

struct State {
    file: String,
    times: Vec<Duration>,
    next: usize,
    start: Option<Instant>,
    /// Presents since the first noted frame.
    frame: Option<u32>,
    lines: Vec<String>,
    lists: u64,
}

impl State {
    /// A present: what is to be written, once the frames are over.
    fn present(&mut self, frame: u64, now: Instant) -> Option<(String, Vec<String>)> {
        let start = *self.start.get_or_insert(now);
        match self.frame {
            None => {
                if self.times.get(self.next).is_some_and(|t| now.duration_since(start) >= *t) {
                    self.next += 1;
                    self.frame = Some(0);
                    self.lines.push(format!("F\t{frame}"));
                    NOTING.store(true, Ordering::Relaxed);
                }
                None
            }
            Some(n) => {
                self.lines.push(format!("F\t{frame}"));
                self.frame = Some(n + 1);
                if n + 1 == FRAMES {
                    NOTING.store(false, Ordering::Relaxed);
                }
                if n + 1 < FRAMES + TAIL {
                    return None;
                }
                self.frame = None;
                Some((format!("{}.{}", self.file, self.next), std::mem::take(&mut self.lines)))
            }
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// 0 not asked yet, 1 off, 2 on.
static ON: AtomicU8 = AtomicU8::new(0);

fn on() -> bool {
    match ON.load(Ordering::Relaxed) {
        0 => {
            static ONCE: OnceLock<()> = OnceLock::new();
            ONCE.get_or_init(|| {
                let value = std::env::var("WINMAC_METAL_LINEAGE").unwrap_or_default();
                let asked = asked(&value);
                if let Some((file, times)) = &asked {
                    tracing::info!(file, ?times, frames = FRAMES, "WINMAC_METAL_LINEAGE: who writes and reads what is noted for a few frames at these times");
                } else if !value.trim().is_empty() {
                    tracing::warn!(value, "WINMAC_METAL_LINEAGE is not a file and times: nothing is noted");
                }
                ON.store(1 + u8::from(asked.is_some()), Ordering::Relaxed);
                *lock() = asked.map(|(file, times)| State { file, times, next: 0, start: None, frame: None, lines: Vec::new(), lists: 0 });
            });
            ON.load(Ordering::Relaxed) == 2
        }
        n => n == 2,
    }
}

fn lock() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A hash of `bytes`, eight at a time.
pub(crate) fn hash(bytes: &[u8]) -> u64 {
    bytes.chunks(8).fold(0xcbf2_9ce4_8422_2325 ^ bytes.len() as u64, |h, c| {
        let mut word = [0; 8];
        word[..c.len()].copy_from_slice(c);
        (h ^ u64::from_le_bytes(word)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
    })
}

/// What the buffer place of `bytes` at `at` holds now, as a dispatch's line has it. `read` fills its buffer from an
/// address, or says it cannot.
pub(crate) fn content(at: u64, bytes: u64, read: impl Fn(u64, &mut [u8]) -> bool) -> String {
    if bytes > 65536 {
        return "~?".into();
    }
    // Of a view whose size is not known no page after its own is touched.
    let most = if bytes == 0 { 4096 - at % 4096 } else { bytes };
    let mut held = vec![0; most as usize];
    if at == 0 || !read(at, &mut held) {
        return "~?".into();
    }
    format!("~{:x}{}", hash(&held), if bytes == 0 { "!" } else { "" })
}

/// A segment goes to the GPU: its notes, in their place.
pub(crate) fn submitted(notes: &[String]) {
    if notes.is_empty() {
        return;
    }
    if let Some(s) = lock().as_mut().filter(|s| s.frame.is_some()) {
        s.lists += 1;
        s.lines.push(format!("L\t{}", s.lists));
        s.lines.extend_from_slice(notes);
    }
}

/// The title presents `texture`.
pub(crate) fn presented(frame: u64, texture: Option<u64>) {
    if !on() {
        return;
    }
    let done = {
        let mut state = lock();
        let Some(s) = state.as_mut() else { return };
        if let (Some(_), Some(t)) = (s.frame, texture) {
            s.lines.push(format!("P\t{t:x}"));
        }
        s.present(frame, Instant::now())
    };
    if let Some((file, lines)) = done {
        // Not on the title's thread: some tens of MB.
        std::thread::spawn(move || {
            let events = lines.len();
            let mut text = lines.join("\n");
            text.push('\n');
            match std::fs::write(&file, text) {
                Ok(()) => tracing::info!(file, events, "WINMAC_METAL_LINEAGE: written"),
                Err(e) => tracing::warn!(file, %e, "WINMAC_METAL_LINEAGE: cannot be written"),
            }
        });
    }
}

/// The place of a resource as its description (14 words, `crate::resource::ResourceDesc`) gives it.
pub(crate) fn place(address: u64, desc: &[u32; 14]) -> String {
    let wide = u64::from(desc[4]) | u64::from(desc[5]) << 32;
    if desc[0] == 1 {
        return format!("{address:x}+{wide:x}");
    }
    format!("{address:x}:{wide}x{}x{}/{},{}", desc[6], desc[7] & 0xffff, desc[7] >> 16, desc[8])
}

/// The view's description behind the place.
pub(crate) fn viewed(place: &mut String, desc: Option<&[u32; 10]>) {
    if let Some(d) = desc {
        let _ = write!(place, "={}.{}", d[0], d[1]);
        for w in &d[2..8] {
            let _ = write!(place, ".{w:x}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_is_told_by_what_it_holds() {
        let held = |at: u64, to: &mut [u8]| {
            to.iter_mut().enumerate().for_each(|(i, b)| *b = (at as usize + i) as u8);
            at != 13
        };
        assert_eq!(content(256, 32, held), content(512, 32, held));
        assert_ne!(content(256, 32, held), content(257, 32, held));
        assert_ne!(content(256, 32, held), content(256, 40, held));
        assert!(content(4096, 0, held).ends_with('!'));
        assert_eq!([content(13, 8, held), content(0, 8, held), content(256, 65537, held)], ["~?", "~?", "~?"]);
        assert_ne!(hash(&[0]), hash(&[0, 0]));
    }

    #[test]
    fn the_value_names_a_file_and_times() {
        let s = Duration::from_secs;
        assert_eq!(asked("Z:\\a\\b"), Some(("Z:\\a\\b".into(), vec![s(600)])));
        assert_eq!(asked("Z:\\a@b\\c@900,60"), Some(("Z:\\a@b\\c".into(), vec![s(60), s(900)])));
        assert_eq!(asked(""), None);
        assert_eq!(asked("x@soon"), None);
        assert_eq!(asked("@5"), None);
    }

    #[test]
    fn frames_are_noted_once_a_time_and_written_after_their_tail() {
        let t0 = Instant::now();
        let mut s = State { file: "f".into(), times: vec![Duration::from_secs(1), Duration::from_secs(2)], next: 0, start: None, frame: None, lines: Vec::new(), lists: 0 };
        assert_eq!(s.present(1, t0), None);
        assert_eq!(s.frame, None);
        for time in 1..=2u64 {
            let now = t0 + Duration::from_secs(time);
            for n in 0..u64::from(FRAMES + TAIL) {
                assert_eq!(s.present(n, now), None);
                assert_eq!(s.frame, Some(n as u32));
            }
            let (file, lines) = s.present(99, now).expect("written");
            assert_eq!((file, lines.len()), (format!("f.{time}"), (FRAMES + TAIL + 1) as usize));
            assert_eq!((s.frame, s.lines.len()), (None, 0));
        }
        assert_eq!(s.present(1, t0 + Duration::from_secs(9)), None);
        assert_eq!(s.frame, None);
        NOTING.store(false, Ordering::Relaxed);
    }

    #[test]
    fn places_say_what_they_are() {
        let mut d = [0u32; 14];
        (d[0], d[4], d[6], d[7], d[8]) = (3, 1920, 1080, 1 | 5 << 16, 26);
        let mut p = place(0x1000, &d);
        assert_eq!(p, "1000:1920x1080x1/5,26");
        viewed(&mut p, Some(&[26, 4, 0, 1, 0, 0, 0, 0, 0, 0]));
        assert_eq!(p, "1000:1920x1080x1/5,26=26.4.0.1.0.0.0.0");
        (d[0], d[4]) = (1, 256);
        assert_eq!(place(0x1000, &d), "1000+100");
    }
}
