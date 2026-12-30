//! mac (`WINMAC_DSTORAGE_NOCACHE`; off): the title's streamed files are read past macOS's file cache.
//!
//! What is read from them goes through that cache, and on a 16 GB Mac the title fills the rest: at 100 to 200 MB/s of
//! streaming the cache takes pages that are then made free by compressing others, some of them the title's, which it waits
//! for when it needs them again. Beside a program that keeps 7.2 GB in use, 150 MB/s read this way had it lose 41 ms a
//! second to such waits, not 57, with 15 % less decompressed, and a read took no longer (`tools/metal/nocache.c`; not the
//! title). A part read twice comes from the disk twice.
//!
//! The idea is VIctory-4090's, by way of Silica (525fc92), which has Wine's server do it for files opened unbuffered. Here
//! the flag is set on the open file through the bridge: Wine stays as it is, and it can be turned over while the title runs.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static SIDE: super::letgo::Sided = super::letgo::Sided::new("WINMAC_DSTORAGE_NOCACHE", "nocache", "");
static OPEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static OFF: AtomicBool = AtomicBool::new(false);

fn wanted() -> bool {
    static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(test) || *SET.get_or_init(|| std::env::var("WINMAC_DSTORAGE_NOCACHE").is_ok_and(|v| !matches!(v.trim(), "" | "0")))
}

fn tell(handle: usize, off: bool) {
    let done = super::metal().is_some_and(|m| m.file_cache_off(handle, off));
    static SAID: AtomicBool = AtomicBool::new(false);
    if !done && !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!("WINMAC_DSTORAGE_NOCACHE: a streamed file could not be told; it is read as before");
    }
}

/// The most bytes to read at once from a streamed file: of a longer read macOS 27 lets go only the last MiB again and
/// keeps the rest, flag or not.
#[inline]
pub fn file_read_most() -> usize {
    if OFF.load(Ordering::Relaxed) { 1 << 20 } else { usize::MAX }
}

/// A streamed file was opened. [`file_closes`] has to come before its handle goes.
pub fn file_opened(handle: usize) {
    if wanted() {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        open.push(handle);
        if OFF.load(Ordering::Relaxed) {
            tell(handle, true);
        }
    }
}

pub fn file_closes(handle: usize) {
    if wanted() {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = open.iter().position(|&h| h == handle) {
            open.swap_remove(at);
        }
    }
}

/// Once a present: whose turn it is.
pub(crate) fn frame() {
    if wanted() {
        let off = SIDE.frame();
        if off != OFF.load(Ordering::Relaxed) {
            // Under the lock, so a file opened now is told by one of the two and none is closed while it is told.
            let open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
            OFF.store(off, Ordering::Relaxed);
            open.iter().for_each(|&h| tell(h, off));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::{fs::FileExt, io::AsRawHandle};

    /// `WINMAC_NOCACHE_FILE=<file of 64 MiB or more that nobody has read>`: its first half is read with the flag, the second
    /// without, a file that is opened while the flag is on too; the same bytes come, and `mincore` outside says what stayed: nothing
    /// of the first half.
    #[test]
    fn a_file_is_told_and_reads_the_same() {
        if super::super::metal().is_none() {
            println!("SKIPPED a_file_is_told_and_reads_the_same: no Metal bridge");
            return;
        }
        let made = tempfile::NamedTempFile::new().unwrap();
        let named = std::env::var("WINMAC_NOCACHE_FILE").ok();
        let given = named.is_some();
        if !given {
            std::fs::write(made.path(), (0..4u32 << 20).flat_map(u32::to_le_bytes).collect::<Vec<u8>>()).unwrap();
        }
        let path = named.map_or_else(|| made.path().to_owned(), Into::into);
        let read = |f: &std::fs::File, from: u64, len: usize| {
            let mut b = vec![0u8; len];
            let mut at = 0;
            while at < len {
                let to = len.min(at.saturating_add(file_read_most()));
                at += f.seek_read(&mut b[at..to], from + at as u64).unwrap();
            }
            b
        };
        let f = std::fs::File::open(&path).unwrap();
        let handle = f.as_raw_handle() as usize;
        let half = (f.metadata().unwrap().len() / 2).min(32 << 20) as usize;
        file_opened(handle);
        SIDE.force(true);
        frame();
        assert!(OFF.load(Ordering::Relaxed));
        let m = super::super::metal().unwrap();
        assert!(m.file_cache_off(handle, true), "Wine's file could not be told");
        assert!(!m.file_cache_off(0xdead_0000, true), "no such file");
        let late = std::fs::File::open(&path).unwrap();
        file_opened(late.as_raw_handle() as usize);
        let (a, b) = (read(&f, 0, half / 2), read(&late, half as u64 / 2, half / 2));
        SIDE.force(false);
        frame();
        assert!(!OFF.load(Ordering::Relaxed));
        let c = read(&f, half as u64, half);
        for f in [&f, &late] {
            file_closes(f.as_raw_handle() as usize);
        }
        SIDE.unforce();
        assert!(OPEN.lock().unwrap().iter().all(|&h| h != handle));
        if given {
            return; // looked at from outside: reading it again would have it in the cache
        }
        assert!(std::fs::read(&path).unwrap() == [a, b, c].concat(), "other bytes came");
    }
}
