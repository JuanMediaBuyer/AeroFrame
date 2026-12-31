//! mac (`WINMAC_METAL_STAGING_FIT`; off unless set, on in the 16 GB Air's profile): staging memory of about the size used.
//!
//! Each part of a refresh took a chunk of 8 MiB for itself, of which it wrote a few hundred KiB, and each streamed level
//! above 64 KiB a new buffer, cleared before it was written and released after. A chunk lies in a heap that is resident as
//! a whole, so on a 16 GB Mac the unused rest is memory macOS packs something else away for: 0.3 GiB of buffers beside
//! the title's own in the city of 30 December.
//!
//! With the switch a part's first two chunks have 2 MiB, what outgrows them the 8 MiB as before, and a streamed level
//! takes a used buffer of the next power of two. What reads them is the same: every byte the GPU copies is written first,
//! as it had to be for the chunks used again all along.

use super::*;

pub(super) static ON: AtomicU8 = AtomicU8::new(2);

pub(super) fn on() -> bool {
    match ON.load(Ordering::Relaxed) {
        2 => {
            let on = crate::switch::on("WINMAC_METAL_STAGING_FIT");
            ON.store(on as u8, Ordering::Relaxed);
            on
        }
        v => v == 1,
    }
}

/// A part's first chunks.
pub(super) const PART: usize = 2 << 20;
/// So many of them, then chunks of [`CHUNK_BYTES`].
const PARTS: usize = 2;

/// The sizes kept, 128 KiB to 2 MiB, and how many of each may lie idle: 46 MiB in all.
const LEAST: usize = 128 << 10;
const CLASSES: usize = 5;
const IDLE: [usize; CLASSES] = [16, 8, 8, 4, 16];
static FREE: [Mutex<VecDeque<(RawChunk, u64)>>; CLASSES] = [const { Mutex::new(VecDeque::new()) }; CLASSES];

/// The pool of a chunk of `len` bytes.
pub(super) fn pool(len: usize) -> Option<(&'static Mutex<VecDeque<(RawChunk, u64)>>, usize)> {
    if !len.is_power_of_two() || !(LEAST..=PART).contains(&len) || !on() {
        return None;
    }
    let class = (len / LEAST).trailing_zeros() as usize;
    Some((&FREE[class], IDLE[class]))
}

/// The size of a part's next chunk, for `bytes`, with `had` chunks full; `None`: as without the switch.
pub(super) fn next(bytes: usize, had: usize) -> Option<usize> {
    (had < PARTS && bytes <= PART && on()).then_some(PART)
}

/// What a request for `bytes` takes; `None`: as without the switch.
pub(super) fn whole(bytes: usize) -> Option<usize> {
    (bytes > SMALL_CHUNK_BYTES && bytes <= PART && on()).then(|| bytes.next_power_of_two().max(LEAST))
}

/// Idle chunks nobody wanted for a while go back to their heap, under memory pressure or not: a burst's are not kept for
/// the next one, minutes away.
pub(super) fn trim(frame: u64) {
    if !on() {
        return;
    }
    const IDLE_FRAMES: u64 = 90;
    let mut gone = Vec::new();
    for free in &FREE {
        gone.append(&mut drain_idle_front(&mut free.lock().unwrap_or_else(|e| e.into_inner()), frame, 1, IDLE_FRAMES, 2));
    }
    gone.append(&mut drain_idle_front(&mut FREE_CHUNKS.lock().unwrap_or_else(|e| e.into_inner()), frame, 2, IDLE_FRAMES, 2));
    gone.into_iter().for_each(release_raw_chunk);
}

/// Bytes of staging chunks that exist, and the most at a time since the last [`line`].
static STANDING: AtomicU64 = AtomicU64::new(0);
static MOST: AtomicU64 = AtomicU64::new(0);
/// Chunks made since then.
static MADE: AtomicU64 = AtomicU64::new(0);

pub(super) fn made(bytes: usize) {
    let now = STANDING.fetch_add(bytes as u64, Ordering::Relaxed) + bytes as u64;
    MOST.fetch_max(now, Ordering::Relaxed);
    MADE.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn released(bytes: usize) {
    STANDING.fetch_sub(bytes as u64, Ordering::Relaxed);
}

pub(crate) fn line(frames: f64) -> String {
    let idle = |q: &Mutex<VecDeque<(RawChunk, u64)>>| q.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(c, _)| c.len as u64).sum::<u64>();
    let standing = STANDING.load(Ordering::Relaxed);
    format!(
        "metal staging memory (WINMAC_METAL_STAGING_FIT={}): {} MiB stand, {} of them idle, {} at the most since the last line; {:.2} buffers made a frame",
        on() as u8,
        standing >> 20,
        (idle(&FREE_CHUNKS) + idle(&FREE_SMALL) + FREE.iter().map(idle).sum::<u64>()) >> 20,
        MOST.swap(standing, Ordering::Relaxed) >> 20,
        MADE.swap(0, Ordering::Relaxed) as f64 / frames.max(1.0),
    )
}

#[cfg(test)]
mod tests;
