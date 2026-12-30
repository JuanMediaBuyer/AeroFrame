//! The default BCPack decoder keeps its records: after a thread's first
//! stream of a size, streams up to that size allocate nothing (by
//! `WINMAC_BCPACK_DECODER=burst`, the rebuild's history of 256 blocks alone).
//! `--nocapture` says what each format's first and later streams take.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static TAKEN: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

// SAFETY: the system's allocator, counted.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = TAKEN.try_with(|t| t.set((t.get().0 + 1, t.get().1 + layout.size())));
        // SAFETY: the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: the caller's.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_thread_keeps_its_records() {
    use fast_bcpack::{encode, format::Mode};
    use winmac_formats::bcpack::{Decoder, Tables, decode, decoder};
    let most = match decoder() {
        Decoder::Words | Decoder::Vectors => 0,
        Decoder::Burst => 1,
        _ => usize::MAX,
    };
    let tables = Tables::builtin().unwrap();
    let theirs = fast_bcpack::Tables::parse(include_bytes!("../src/bcpack-tables.bin")).unwrap();
    for (bc, mode) in [(1, Mode::Bc1), (3, Mode::Bc3), (4, Mode::Bc4), (5, Mode::Bc5), (6, Mode::Bc6h), (7, Mode::Bc7)] {
        // The same stream twice: the first makes the model tables and the records.
        let len = 128 << 10;
        let src = encode::synthetic(mode, 11, len / mode.block_bytes(), 1 << 16, &theirs).0;
        let mut out = vec![0; len];
        let cold = TAKEN.get();
        decode(bc, &src, &mut out, &tables).unwrap();
        let before = TAKEN.get();
        decode(bc, &src, &mut out, &tables).unwrap();
        let after = TAKEN.get();
        let (times, bytes) = (after.0 - before.0, after.1 - before.1);
        eprintln!("{:?}, BC{bc}: first stream {} allocations, {} KiB; the next {times}, {} KiB", decoder(), before.0 - cold.0, (before.1 - cold.1) >> 10, bytes >> 10);
        assert!(times <= most && bytes <= most.saturating_mul(32 << 10), "BC{bc}: {times} allocations, {bytes} bytes for {len} out");
    }
}
