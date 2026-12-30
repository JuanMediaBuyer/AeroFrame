//! [`super::sse`]'s clocks for the native ARM64 process (`docs/macos-arm64.md`), in the Mac's own vectors:
//! the same steps in the same order, so the two are read side by side.
//!
//! ARM64EC code has only the first sixteen vector registers (the others are not kept over a switch to x86-64
//! code), which is enough for a clock of 12 or 16 lanes; the tables are read a lane at a time here too.

use super::burst::{FEED, L, Lane, Masks, Model};
use std::arch::aarch64::*;

/// NEON is part of every ARM64 processor.
pub(super) fn available() -> bool {
    true
}

/// By 8 lanes that ask or not: how many ask before each, 0x80 for one that
/// does not ask.
static RANKS: [u64; 256] = {
    let mut t = [0; 256];
    let mut m = 0;
    while m < 256 {
        let (mut lane, mut before) = (0, 0);
        while lane < 8 {
            let rank = if m >> lane & 1 != 0 {
                before += 1;
                before - 1
            } else {
                0x80
            };
            t[m] |= rank << (8 * lane);
            lane += 1;
        }
        m += 1;
    }
    t
};

const EACH: u64 = 0x8040_2010_0804_0201;

#[inline(always)]
fn pair(lower: u64, upper: u64) -> uint8x16_t {
    // SAFETY: NEON is part of every ARM64 processor.
    unsafe { vreinterpretq_u8_u64(vcombine_u64(vcreate_u64(lower), vcreate_u64(upper))) }
}

#[inline(always)]
fn sixteen(v: [u8; 16]) -> uint8x16_t {
    // SAFETY: as above; the load is of the 16 bytes given.
    unsafe { vld1q_u8(v.as_ptr()) }
}

/// A set of lanes as a byte each.
#[inline(always)]
fn mask(lanes: u32) -> uint8x16_t {
    // SAFETY: as above.
    unsafe { vtstq_u8(vcombine_u8(vdup_n_u8(lanes as u8), vdup_n_u8((lanes >> 8) as u8)), pair(EACH, EACH)) }
}

/// The lanes of a mask of whole bytes, a bit each.
#[inline(always)]
fn bits(mask: uint8x16_t) -> u32 {
    // SAFETY: as above.
    unsafe {
        let each = vandq_u8(mask, pair(EACH, EACH));
        let two = vpaddq_u8(each, each);
        let one = vpaddq_u8(two, two);
        u32::from(vgetq_lane_u16::<0>(vreinterpretq_u16_u8(vpaddq_u8(one, one))))
    }
}

/// As `steady` in [`super::burst`], for records of a symbol a lane.
///
/// # Safety
/// None of its own: `unsafe` as [`super::sse`]'s is, whose place it takes.
pub(super) unsafe fn steady<const N: usize, M: Model>(lanes: &mut [Lane<M>; N], m: &mut Masks, data: &[u8], records: &mut [u8], clocks: usize) -> usize {
    const { assert!(N == 12 || N == 16) };
    // SAFETY (this block's intrinsics): NEON is part of every ARM64 processor, and each load and store is of an
    // array or a slice of just that length.
    unsafe {
        let zero = vdupq_n_u8(0);
        let zeros = vdupq_n_u32(0);
        let four = |v: [u32; 4]| vld1q_u32(v.as_ptr());
        let of = |get: &dyn Fn(usize) -> u32| [0, 4, 8, 12].map(|g| four([0, 1, 2, 3].map(|k| if g + k < N { get(g + k) } else { 0 })));

        // The row being filled, from any lane: the symbols it has handed over, less one if this row has one of its.
        let handed = |i: usize, lane: &Lane<M>| (lane.out - i) / N - (m.full >> i & 1) as usize;
        let first = handed(0, &lanes[0]) - (m.slots & 1) as usize;
        let mut at = first * N;
        let (mut had_row, mut had_symbols) = ([0u8; 16], [0u8; 16]);
        for (i, lane) in lanes.iter().enumerate() {
            debug_assert_eq!(handed(i, lane), first + (m.slots >> i & 1) as usize);
            if m.slots >> i & 1 != 0 {
                had_row[i] = records[at + i];
            }
            if m.full >> i & 1 != 0 {
                had_symbols[i] = records[lane.out - N];
            }
        }
        let mut row = sixteen(had_row);
        let mut latch = sixteen(std::array::from_fn(|i| if i < N { lanes[i].latch } else { 0 }));
        let mut x = of(&|i| lanes[i].x);
        // The most a state can be and ask for a byte, or with none left to come end the fragment.
        let last = of(&|i| L - 1 + (m.drain >> i & 1));
        // The fragments' bytes left, as far as a byte tells: where it says one and there are more, the clocks end early.
        const MOST: u32 = 255;
        let left = std::array::from_fn(|i| if i < N && m.pending >> i & 1 != 0 { lanes[i].bytes.min(MOST) as u8 } else { MOST as u8 });
        let mut bytes = sixteen(left);
        let tables: [_; 16] = std::array::from_fn(|i| lanes[if i < N { i } else { 0 }].table);
        let (live, mut needs, mut full, mut slots) = (mask(m.pending), mask(m.needs), mask(m.full), mask(m.slots));
        let dead = vmvnq_u8(live);
        let narrow = |v: [uint32x4_t; 4]| vuzp1q_u8(vreinterpretq_u8_u16(vuzp1q_u16(vreinterpretq_u16_u32(v[0]), vreinterpretq_u16_u32(v[1]))), vreinterpretq_u8_u16(vuzp1q_u16(vreinterpretq_u16_u32(v[2]), vreinterpretq_u16_u32(v[3]))));
        // The symbols decoded last, in memory until the clock after, and whose of them are new.
        let mut came = had_symbols;
        let mut symbols = sixteen(had_symbols);
        let mut new = zero;

        let mut pos = 0;
        for _ in 0..clocks {
            let under = [0, 1, 2, 3].map(|g| if 4 * g < N { vcleq_u32(x[g], last[g]) } else { zeros });
            let reads = narrow(under);
            // Not a plain clock: a lane has its last byte to read, or none.
            if vmaxvq_u8(vandq_u8(reads, vcleq_u8(bytes, vdupq_n_u8(1)))) != 0 {
                break;
            }
            symbols = vbslq_u8(new, sixteen(came), symbols);

            // The first eight lanes that ask get a byte each.
            let blocked = vandq_u8(full, slots);
            let asks = vbicq_u8(needs, blocked);
            let asking = bits(asks);
            let below = asking & 0xff;
            let ranks = pair(
                RANKS[below as usize],
                RANKS[(asking >> 8) as usize & 0xff].wrapping_add(u64::from(below.count_ones()) * 0x0101_0101_0101_0101),
            );
            let given = vcleq_u8(ranks, vdupq_n_u8(7));
            let window: [u8; FEED] = *data[pos..].first_chunk().expect("checked by the caller");
            latch = vbslq_u8(given, vqtbl1q_u8(pair(u64::from_le_bytes(window), 0), ranks), latch);
            pos += asking.count_ones().min(FEED as u32) as usize;

            // Symbols handed over, and the row stored once it is whole.
            let stalled = vorrq_u8(blocked, vbicq_u8(asks, given));
            let run = vbicq_u8(live, stalled);
            let hand = vandq_u8(full, run);
            row = vbslq_u8(hand, symbols, row);
            slots = vorrq_u8(slots, hand);
            let place: &mut [u8; 16] = records[at..].first_chunk_mut().expect("a row is left after this one");
            vst1q_u8(place.as_mut_ptr(), row);
            let whole = vminvq_u8(vorrq_u8(slots, dead)) == 0xff;
            at += if whole { N } else { 0 };
            slots = vbicq_u8(slots, vdupq_n_u8(if whole { 0xff } else { 0 }));
            let reads = vandq_u8(reads, run);
            bytes = vaddq_u8(bytes, reads);
            needs = vorrq_u8(reads, vandq_u8(needs, stalled));

            // A step of every lane that moves.
            let mut come = [zeros; 4];
            macro_rules! group {
                ($g:literal, $half:ident, $quarter:ident, $signed:ident) => {
                    let moves = vreinterpretq_u32_s32(vmovl_s16($signed(vmovl_s8(vreinterpret_s8_u8($half(run))))));
                    let byte = vmovl_u16($quarter(vmovl_u8($half(latch))));
                    let read = vorrq_u32(vshlq_n_u32::<8>(x[$g]), byte);
                    let state = vbslq_u32(vandq_u32(under[$g], moves), read, x[$g]);
                    let comes = vandq_u32(vcgtq_u32(state, vdupq_n_u32(L)), moves);
                    let halves = vreinterpretq_u64_u32(state);
                    let (lower, upper) = (vgetq_lane_u64::<0>(halves), vgetq_lane_u64::<1>(halves));
                    let mut look = |lane: usize, slot: u16| {
                        let (symbol, of, past) = tables[lane].look(slot.into());
                        came[lane] = symbol;
                        (of, past)
                    };
                    let p0 = look(4 * $g, lower as u16);
                    let p1 = look(4 * $g + 1, (lower >> 32) as u16);
                    let p2 = look(4 * $g + 2, upper as u16);
                    let p3 = look(4 * $g + 3, (upper >> 32) as u16);
                    let next = vmlaq_u32(four([p0.1, p1.1, p2.1, p3.1]), four([p0.0, p1.0, p2.0, p3.0]), vshrq_n_u32::<16>(state));
                    x[$g] = vbslq_u32(comes, next, state);
                    come[$g] = comes;
                };
            }
            group!(0, vget_low_u8, vget_low_u16, vget_low_s16);
            group!(1, vget_low_u8, vget_high_u16, vget_high_s16);
            group!(2, vget_high_u8, vget_low_u16, vget_low_s16);
            if N == 16 {
                group!(3, vget_high_u8, vget_high_u16, vget_high_s16);
            }
            new = narrow(come);
            full = vorrq_u8(new, vandq_u8(full, stalled));
        }
        symbols = vbslq_u8(new, sixteen(came), symbols);

        (m.needs, m.full, m.slots) = (bits(needs) & m.pending, bits(full) & m.pending, bits(slots) & m.pending);
        let apart = |v: uint8x16_t| {
            let mut out = [0u8; 16];
            vst1q_u8(out.as_mut_ptr(), v);
            out
        };
        let (symbols, latch, bytes) = (apart(symbols), apart(latch), apart(bytes));
        let x = x.map(|v| u128::from_le_bytes(apart(vreinterpretq_u8_u32(v))));
        for (i, lane) in lanes.iter_mut().enumerate() {
            let (full, slot) = ((m.full >> i & 1) as usize, (m.slots >> i & 1) as usize);
            // The row is stored; a symbol not handed over goes where the lane would have put it.
            let out = at + (slot + full) * N + i;
            if full != 0 {
                records[out - N] = symbols[i];
            }
            lane.symbols -= ((out - lane.out) / N) as u32;
            lane.bytes -= u32::from(left[i] - bytes[i]);
            (lane.out, lane.latch, lane.x) = (out, latch[i], (x[i / 4] >> (32 * (i % 4))) as u32);
        }
        pos
    }
}
