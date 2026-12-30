//! Fixed-size stores of the title's own that fail badly when full, for the supported build only.
//!
//! - **The entry pool** (`atMemoryPool`, its global at `+0x8F237C8`): 20,000 entries of 48 bytes from a lock-free
//!   list. When it runs dry the title writes through the null it gets (`+0x4F3FC13`). PengVIn saw it go from 27 % to
//!   99 % in seven minutes of a busy scene, then the crash. The title works the size out in bytes from its config
//!   (`+0xCC83EC`), adds it to the block it carves the store from (`+0xCC84E8`), and the pool's maker divides it by 48
//!   again (`+0xCC1309`), so [`grow`] sets that one number: 80,000 entries, 2.9 MB more.
//! - **The constant heap** (`+0xF9F00`, 18 MiB of 16-byte units, a bit each): with no room it hands out the 16 bytes
//!   before the heap, and no caller checks. Objects draw wrong, then the title stalls or stops.
//! - **The scene queue** (`+0x940BFF0`, 47,500 entries of 32 bytes): appended to with no bound (`+0x25E6326`); one
//!   more entry lies on its own cursor.
//!
//! [`watch`] only reads: once a minute it logs how full each was at most. The other two have fixes elsewhere (Victory
//! Bogdy, off by default there); whether they are needed here is what the log is to say.
//!
//! From PengVIn (`at_pool.rs`, `constant_heap.rs`, patch `973e0a694e`) by way of VIctory Bogdy v3.0.0, GPL-3.0; every
//! address was checked here against the disassembly of the supported build. `WINMAC_AT_POOL_GROW=0`: the title's own
//! size. `WINMAC_TITLE_POOLS=0`: no log.

/// `mov eax, [rax+18h]; shl eax, 4; lea ebx, [rax+rax*2]`: 48 times a count.
const SIZED: usize = 0xCC_83EC;
const SIZED_OLD: [u8; 9] = [0x8B, 0x40, 0x18, 0xC1, 0xE0, 0x04, 0x8D, 0x1C, 0x40];
/// `mov [rip+..], rsi`: the pool's global, stored as the pool is made.
const STORED: usize = 0xCC_1385;
const STORED_BYTES: [u8; 7] = [0x48, 0x89, 0x35, 0x3C, 0x24, 0x26, 0x08];
const POOL: usize = 0x8F2_37C8;
const ENTRY: u32 = 48;
const GROWN: u32 = 80_000;
// The free list's index has 17 bits, and the maker takes no store above 0x5FFFFF bytes.
const _: () = assert!(GROWN < 0x1_FFFF && GROWN * ENTRY <= 0x5F_FFFF);

/// The constant heap's bitmap (a set bit is free), its words, its units, and the byte set once it is made.
const HEAP_BITMAP: usize = 0x760_E170;
const HEAP_WORDS: usize = 0x760_E178;
const HEAP_UNITS: usize = 0x760_E17C;
const HEAP_MADE: usize = 0x760_E1E0;

const QUEUE: usize = 0x940_BFF0;
const QUEUE_CURSOR: usize = 0x957_F170;
const QUEUE_ENTRY: usize = 0x20;
const QUEUE_ENTRIES: usize = (QUEUE_CURSOR - QUEUE) / QUEUE_ENTRY;

/// `mov ebx, bytes`, then no-ops up to the length of [`SIZED_OLD`].
const fn sized(bytes: u32) -> [u8; 9] {
    let b = bytes.to_le_bytes();
    [0xBB, b[0], b[1], b[2], b[3], 0x90, 0x90, 0x90, 0x90]
}

/// Grows the entry pool; the entries it will have.
///
/// # Safety
/// `base` is the mapped title image; no title thread runs yet.
#[cfg(windows)]
pub(crate) unsafe fn grow(base: usize) -> Result<u32, String> {
    // SAFETY: inside the mapped image.
    let stored = unsafe { std::slice::from_raw_parts((base + STORED) as *const u8, STORED_BYTES.len()) };
    if stored != STORED_BYTES {
        return Err("the title's code is not as expected".to_owned());
    }
    // SAFETY: whole instructions entered only at their first; `patch` compares them before it writes.
    unsafe { winmac_loader::detour::patch(base + SIZED, &SIZED_OLD, &sized(GROWN * ENTRY)) }
        .map(|()| GROWN)
        .map_err(|e| format!("not placed: {e}"))
}

/// The head of the title's pool object.
#[repr(C)]
struct Pool {
    taken: *const u8,
    _owner: u64,
    _store: u64,
    _head: u64,
    _entry: u32,
    count: u32,
}

/// Entries taken and entries in all; `None` while the pool is not made.
///
/// # Safety
/// `pool` is null or the title's pool object, whose `taken` bytes stay mapped.
unsafe fn pool_use(pool: *const Pool) -> Option<(u32, u32)> {
    if pool.is_null() {
        return None;
    }
    // SAFETY: the caller's.
    let (taken, count) = unsafe { ((&raw const (*pool).taken).read_volatile(), (&raw const (*pool).count).read_volatile()) };
    if taken.is_null() || count == 0 || count > 0x1_FFFF {
        return None;
    }
    // Read while the title takes and gives back: off by what is under way.
    // SAFETY: the caller's; the title made `count` bytes there.
    let used = (0..count as usize).filter(|&i| unsafe { taken.add(i).read_volatile() } & 1 != 0).count();
    Some((used as u32, count))
}

/// Free units among the first `units` bits of `bitmap`.
///
/// # Safety
/// `bitmap` points to at least `units.div_ceil(32)` mapped words.
unsafe fn free_units(bitmap: *const u32, units: u32) -> u32 {
    (0..units.div_ceil(32))
        .map(|w| {
            // SAFETY: the caller's.
            let bits = unsafe { bitmap.add(w as usize).read_volatile() };
            let last = units - w * 32;
            (if last < 32 { bits & ((1 << last) - 1) } else { bits }).count_ones()
        })
        .sum()
}

/// The most of each seen since the last line, in hundredths of a per cent, with the counts at that moment.
#[derive(Default)]
struct Most {
    pool: Option<(u32, u32)>,
    heap: Option<(u32, u32)>,
    queue: usize,
}

fn percent((used, all): (u32, u32)) -> f64 {
    f64::from(used) * 100.0 / f64::from(all.max(1))
}

fn line(m: &Most) -> String {
    let of = |x: Option<(u32, u32)>| x.map_or("not made".to_owned(), |x| format!("{} of {} ({:.0} %)", x.0, x.1, percent(x)));
    format!(
        "the title's fixed stores at their fullest in the last minute: entry pool {}; constant heap units {}; scene queue \
         entries {} of {QUEUE_ENTRIES} ({:.0} %)",
        of(m.pool),
        of(m.heap),
        m.queue,
        m.queue as f64 * 100.0 / QUEUE_ENTRIES as f64
    )
}

/// Samples the three four times a second and logs their fullest once a minute (`WINMAC_TITLE_POOLS`).
#[cfg(windows)]
pub(crate) fn watch(base: usize) {
    let _ = std::thread::Builder::new().name("winmac title pools".into()).spawn(move || {
        let mut most = Most::default();
        for n in 1u32.. {
            std::thread::sleep(std::time::Duration::from_millis(250));
            // SAFETY: globals of the mapped title image; the stores they name stay mapped once made.
            unsafe {
                let word = |at: usize| ((base + at) as *const usize).read_volatile();
                let at = word(QUEUE_CURSOR);
                if let Some(bytes) = at.checked_sub(base + QUEUE)
                    && bytes <= 2 * QUEUE_ENTRIES * QUEUE_ENTRY
                {
                    most.queue = most.queue.max(bytes / QUEUE_ENTRY);
                }
                if n.is_multiple_of(4) {
                    if let Some(now) = pool_use(word(POOL) as *const Pool) {
                        most.pool = Some(most.pool.map_or(now, |m| if now.0 > m.0 { now } else { m }));
                    }
                    let (words, units) =
                        (((base + HEAP_WORDS) as *const u32).read_volatile(), ((base + HEAP_UNITS) as *const u32).read_volatile());
                    let bitmap = word(HEAP_BITMAP) as *const u32;
                    let made = ((base + HEAP_MADE) as *const u8).read_volatile() != 0;
                    if made && !bitmap.is_null() && units != 0 && words < 1 << 22 && units.div_ceil(32) <= words {
                        let now = (units - free_units(bitmap, units), units);
                        most.heap = Some(most.heap.map_or(now, |m| if now.0 > m.0 { now } else { m }));
                    }
                }
            }
            if n.is_multiple_of(240) {
                let near = most.pool.is_some_and(|x| percent(x) >= 90.0)
                    || most.heap.is_some_and(|x| percent(x) >= 90.0)
                    || most.queue * 10 >= QUEUE_ENTRIES * 9;
                if near {
                    tracing::warn!("{}: nearly full, and the title does not check", line(&most));
                } else {
                    tracing::info!("{}", line(&most));
                }
                most = Most::default();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_is_one_mov_as_long_as_what_it_replaces() {
        assert_eq!(sized(GROWN * ENTRY), [0xBB, 0x00, 0x98, 0x3A, 0x00, 0x90, 0x90, 0x90, 0x90]);
        assert_eq!(QUEUE_ENTRIES, 47_500);
        // The pool's global from the store that names it: the next instruction's address plus its displacement.
        let d = i32::from_le_bytes([STORED_BYTES[3], STORED_BYTES[4], STORED_BYTES[5], STORED_BYTES[6]]);
        assert_eq!(STORED + STORED_BYTES.len() + d as usize, POOL);
    }

    #[test]
    fn the_pools_use_is_counted_and_an_unmade_one_left_alone() {
        let taken = [1u8, 0, 1, 1, 0, 0];
        let pool = Pool { taken: taken.as_ptr(), _owner: 0, _store: 0, _head: 0, _entry: ENTRY, count: 6 };
        // SAFETY: a pool of our own; null is allowed.
        unsafe {
            assert_eq!(pool_use(&pool), Some((3, 6)));
            assert_eq!(pool_use(std::ptr::null()), None);
            assert_eq!(pool_use(&Pool { taken: std::ptr::null(), ..pool }), None);
        }
    }

    #[test]
    fn free_units_stop_at_the_last_unit() {
        let map = [u32::MAX, 0b1011];
        // SAFETY: two words.
        unsafe {
            assert_eq!(free_units(map.as_ptr(), 32), 32);
            assert_eq!(free_units(map.as_ptr(), 34), 34);
            assert_eq!(free_units(map.as_ptr(), 36), 35);
        }
    }

    #[test]
    fn the_line_names_the_fullest() {
        let l = line(&Most { pool: Some((18_000, 80_000)), heap: None, queue: 4750 });
        assert!(l.contains("18000 of 80000 (22 %)") && l.contains("units not made") && l.contains("4750 of 47500 (10 %)"), "{l}");
    }
}
