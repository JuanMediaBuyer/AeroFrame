//! `WINMAC_EVENT_POOL_FIX=1` (off unless set): the title's pools of 40 events and of 16 locks hand out each slot once.
//!
//! A batch job takes its event from a pool kept as a 64-bit mask of free slots. The title clears the slot it takes
//! with a 32-bit rotation widened to 64 bits:
//!
//! - taking slot 31 also clears slots 32 to 39: eight events are lost for the rest of the run;
//! - taking slot 32 or above clears nothing: the next job is given the same event;
//! - with no slot free it returns the 65th, past the end of the table: the wait on it fails at once, the job's
//!   memory is let go while workers still use it, and a worker calls through zero.
//!
//! It takes more than thirty jobs at once to get there, which a Mac with ten cores has not been seen to do. The fix is
//! thirteen bytes in place: the lowest set bit is cleared in 64 bits, and with none set the mask is read again until a
//! slot comes back. For slots 0 to 30, all that is used in the ordinary case, the result is the title's own.
//!
//! The fault was found by PengVIn (`event_pool.rs`, GPL-3.0; see NOTICE); this repair of it is ours.

/// The two allocators; the companion's 16 slots can only meet the third fault.
#[cfg(any(windows, test))]
const ALLOCATORS: [usize; 2] = [0x55D_43A0, 0x0AD_5DB0];
/// What both hold from their thirteenth byte: `mov edx, -2; rol edx, cl; movsxd rdx, edx; and rdx, rax`.
#[cfg(any(windows, test))]
const CLEAR_AT: usize = 12;
#[cfg(any(windows, test))]
const CLEAR_OLD: [u8; 13] = [0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48, 0x63, 0xD2, 0x48, 0x21, 0xC2];
/// `test rax, rax; jz <start>; lea rdx, [rax-1]; and rdx, rax; nop`
#[cfg(any(windows, test))]
const CLEAR_NEW: [u8; 13] = [0x48, 0x85, 0xC0, 0x74, 0xEF, 0x48, 0x8D, 0x50, 0xFF, 0x48, 0x21, 0xC2, 0x90];
/// Around it, but for the displacements: `mov rax, [mask]; tzcnt rcx, rax` and `lock cmpxchg [mask], rdx; jne <tzcnt>`.
#[cfg(any(windows, test))]
const BEFORE: ([u8; 3], [u8; 5]) = ([0x48, 0x8B, 0x05], [0xF3, 0x48, 0x0F, 0xBC, 0xC8]);
#[cfg(any(windows, test))]
const AFTER: ([u8; 5], [u8; 2]) = ([0xF0, 0x48, 0x0F, 0xB1, 0x15], [0x75, 0xE3]);
/// Bytes compared: through the `jne`.
#[cfg(any(windows, test))]
const LEN: usize = 36;

/// Whether `code` is such an allocator, both displacements naming one mask.
#[cfg(any(windows, test))]
fn is_allocator(code: &[u8]) -> bool {
    let mask = |at: usize| (at + 4) as i64 + i64::from(i32::from_le_bytes(code[at..at + 4].try_into().expect("four bytes")));
    code.len() == LEN
        && code[..3] == BEFORE.0
        && code[7..12] == BEFORE.1
        && code[CLEAR_AT..25] == CLEAR_OLD
        && code[25..30] == AFTER.0
        && code[34..36] == AFTER.1
        && mask(3) == mask(30)
}

/// Places the fix where `WINMAC_EVENT_POOL_FIX=1` asks for it: both allocators or neither.
///
/// # Safety
/// `base` is the mapped title image of `size` bytes; no title thread runs yet.
#[cfg(windows)]
pub(crate) unsafe fn install(base: usize, size: usize) {
    if !matches!(std::env::var("WINMAC_EVENT_POOL_FIX").ok().as_deref().map(str::trim), Some("1" | "on")) {
        return;
    }
    // SAFETY: inside the mapped image, by the test before it.
    let known = |&at: &usize| at + LEN <= size && is_allocator(unsafe { std::slice::from_raw_parts((base + at) as *const u8, LEN) });
    if !ALLOCATORS.iter().all(known) {
        println!("event pool     left out: the title's code is not as expected");
        return;
    }
    for at in ALLOCATORS {
        // SAFETY: whole instructions, compared above; the one branch into the function (`jne`) enters before them; no
        // title thread runs.
        if let Err(e) = unsafe { winmac_loader::detour::patch(base + at + CLEAR_AT, &CLEAR_OLD, &CLEAR_NEW) } {
            println!("event pool     not placed: {e}");
            return;
        }
    }
    println!("event pool     on (each of the 40 events and 16 locks handed out once)");
}

#[cfg(not(windows))]
pub(crate) unsafe fn install(_base: usize, _size: usize) {}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *const core::ffi::c_void, size: usize, kind: u32, protect: u32) -> *mut core::ffi::c_void;
    }

    /// The allocator as machine code of its own; returns the slot's number. Its mask is [`MASK`] behind it, in another
    /// page of the Mac's (16 KB): Rosetta gives up where threads keep writing to the page whose code they run.
    struct Pool(usize);
    const MASK: usize = 0x8000;
    impl Pool {
        fn new(clear: &[u8; 13]) -> Self {
            // SAFETY: pages of our own, never freed.
            let page = unsafe { VirtualAlloc(std::ptr::null(), MASK + 0x1000, 0x3000, 0x40) } as usize;
            assert_ne!(page, 0);
            let mask = |at: usize| (MASK as i32 - at as i32 - 4).to_le_bytes();
            let mut code = Vec::new();
            for part in [&BEFORE.0[..], &mask(3), &BEFORE.1, clear, &AFTER.0, &mask(30), &AFTER.1] {
                code.extend_from_slice(part);
            }
            if clear == &CLEAR_OLD {
                assert!(is_allocator(&code), "the test's code is the title's");
            }
            code.extend_from_slice(&[0x48, 0x89, 0xC8, 0xC3]); // mov rax, rcx; ret
            // SAFETY: the pages above.
            unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len()) };
            Self(page)
        }
        fn mask(&self) -> &AtomicU64 {
            // SAFETY: aligned, in those pages.
            unsafe { &*((self.0 + MASK) as *const AtomicU64) }
        }
        fn take(&self) -> u64 {
            // SAFETY: the code above: no arguments, changes only volatile registers.
            unsafe { std::mem::transmute::<usize, extern "system" fn() -> u64>(self.0)() }
        }
        fn from(&self, mask: u64) -> (u64, u64) {
            self.mask().store(mask, Ordering::SeqCst);
            (self.take(), self.mask().load(Ordering::SeqCst))
        }
    }

    #[test]
    fn each_slot_is_taken_alone_and_low_ones_as_the_title_does() {
        let (old, new) = (Pool::new(&CLEAR_OLD), Pool::new(&CLEAR_NEW));
        // The three faults, in the title's own code.
        let all = (1u64 << 40) - 1;
        assert_eq!(old.from(all & !((1 << 31) - 1)), (31, 0), "slot 31 takes eight more with it");
        assert_eq!(old.from(0xFF << 32), (32, 0xFF << 32), "slot 32 stays free");
        assert_eq!(old.from(0).0, 64, "no slot free: one past the table");
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for i in 0..200_000u64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let mask = (seed << (i % 40)) & all;
            if mask == 0 {
                continue;
            }
            let slot = u64::from(mask.trailing_zeros());
            assert_eq!(new.from(mask), (slot, mask & !(1 << slot)), "{mask:#x}");
            if slot < 31 {
                assert_eq!(old.from(mask), new.from(mask), "{mask:#x}");
            }
        }
    }

    /// Twelve threads over ten slots, so that it runs dry all the time: a slot has one owner, and none is lost.
    #[test]
    fn a_pool_run_dry_waits_and_no_slot_has_two_owners() {
        let pool = Pool::new(&CLEAR_NEW);
        let all = 0x3FFu64 << 28; // on both sides of slot 31
        pool.mask().store(all, Ordering::SeqCst);
        let owners: [AtomicU32; 64] = std::array::from_fn(|_| AtomicU32::new(0));
        std::thread::scope(|s| {
            for _ in 0..12 {
                s.spawn(|| {
                    for i in 0..4_000 {
                        let slot = pool.take() as usize;
                        assert!((28..38).contains(&slot), "{slot}");
                        assert_eq!(owners[slot].fetch_add(1, Ordering::SeqCst), 0, "slot {slot} has two owners");
                        if i % 8 == 0 {
                            std::thread::yield_now();
                        }
                        owners[slot].fetch_sub(1, Ordering::SeqCst);
                        pool.mask().fetch_or(1 << slot, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(pool.mask().load(Ordering::SeqCst), all);
    }
}
