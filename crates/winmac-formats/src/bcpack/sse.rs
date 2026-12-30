//! The plain clocks of [`super::burst::decode`] for all lanes of a stream at
//! once, in 128-bit vectors.
//!
//! A clock's work on 12 or 16 lanes has two loops of as many turns as lanes
//! ask for a byte or can move, and each lane's reading a byte or not is as
//! good as a coin's toss: what the processor guesses wrong there costs more
//! than the arithmetic. Here every lane takes every step, and what it must not
//! do is masked out; the tables alone are read a lane at a time.
//!
//! 128 bits and no more: Rosetta, which runs this process on a Mac, has one
//! instruction of the Mac's for nearly each of these. The same with AVX2, two
//! for each and more to put halves together, is slower than no vectors at all
//! (`fast-bcpack`'s; [`super::burst`]).
//!
//! A symbol waits in `symbols` until its lane hands it over, then in `row`
//! until every lane has handed over one for it, and the row is stored whole.

use super::burst::{FEED, L, Lane, Masks, Model};
use std::arch::x86_64::*;

/// Whether [`steady`] can run.
pub(super) fn available() -> bool {
    is_x86_feature_detected!("sse4.1") && is_x86_feature_detected!("ssse3") && is_x86_feature_detected!("popcnt")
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

/// A set of lanes as a byte each.
#[inline]
#[target_feature(enable = "sse4.1,ssse3,popcnt")]
fn mask(lanes: u32) -> __m128i {
    let each = _mm_set1_epi64x(0x8040_2010_0804_0201u64 as i64);
    let spread = _mm_shuffle_epi8(_mm_cvtsi32_si128(lanes as i32), _mm_set_epi64x(0x0101_0101_0101_0101, 0));
    _mm_cmpeq_epi8(_mm_and_si128(spread, each), each)
}

#[inline]
#[target_feature(enable = "sse4.1,ssse3,popcnt")]
fn bits(mask: __m128i) -> u32 {
    _mm_movemask_epi8(mask) as u32
}

/// As `steady` in [`super::burst`], for records of a symbol a lane.
#[target_feature(enable = "sse4.1,ssse3,popcnt")]
pub(super) fn steady<const N: usize, M: Model>(lanes: &mut [Lane<M>; N], m: &mut Masks, data: &[u8], records: &mut [u8], clocks: usize) -> usize {
    const { assert!(N == 12 || N == 16) };
    let zero = _mm_setzero_si128();
    let four = |v: [u32; 4]| _mm_set_epi32(v[3] as i32, v[2] as i32, v[1] as i32, v[0] as i32);
    let of = |get: &dyn Fn(usize) -> u32| [0, 4, 8, 12].map(|g| four([0, 1, 2, 3].map(|k| if g + k < N { get(g + k) } else { 0 })));
    let sixteen = |v: [u8; 16]| _mm_set_epi64x(i64::from_le_bytes(*v.last_chunk().expect("16")), i64::from_le_bytes(*v.first_chunk().expect("16")));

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
    let dead = _mm_cmpeq_epi8(live, zero);
    let narrow = |v: [__m128i; 4]| _mm_packs_epi16(_mm_packs_epi32(v[0], v[1]), _mm_packs_epi32(v[2], v[3]));
    // The symbols decoded last, in memory until the clock after, and whose of them are new.
    let mut came = had_symbols;
    let mut symbols = sixteen(had_symbols);
    let mut new = zero;

    let mut pos = 0;
    for _ in 0..clocks {
        let under = [0, 1, 2, 3].map(|g| if 4 * g < N { _mm_cmpeq_epi32(_mm_min_epu32(x[g], last[g]), x[g]) } else { zero });
        let reads = narrow(under);
        // Not a plain clock: a lane has its last byte to read, or none.
        if bits(_mm_and_si128(reads, _mm_cmpeq_epi8(_mm_min_epu8(bytes, _mm_set1_epi8(1)), bytes))) != 0 {
            break;
        }
        symbols = _mm_blendv_epi8(symbols, sixteen(came), new);

        // The first eight lanes that ask get a byte each.
        let blocked = _mm_and_si128(full, slots);
        let asks = _mm_andnot_si128(blocked, needs);
        let asking = bits(asks);
        let below = asking & 0xff;
        let ranks = _mm_set_epi64x(
            (RANKS[(asking >> 8) as usize & 0xff] + u64::from(below.count_ones()) * 0x0101_0101_0101_0101) as i64,
            RANKS[below as usize] as i64,
        );
        let given = _mm_cmpeq_epi8(_mm_min_epu8(ranks, _mm_set1_epi8(7)), ranks);
        let window: [u8; FEED] = *data[pos..].first_chunk().expect("checked by the caller");
        latch = _mm_blendv_epi8(latch, _mm_shuffle_epi8(_mm_cvtsi64_si128(i64::from_le_bytes(window)), ranks), given);
        pos += asking.count_ones().min(FEED as u32) as usize;

        // Symbols handed over, and the row stored once it is whole.
        let stalled = _mm_or_si128(blocked, _mm_andnot_si128(given, asks));
        let run = _mm_andnot_si128(stalled, live);
        let hand = _mm_and_si128(full, run);
        row = _mm_blendv_epi8(row, symbols, hand);
        slots = _mm_or_si128(slots, hand);
        let place: &mut [u8; 16] = records[at..].first_chunk_mut().expect("a row is left after this one");
        // SAFETY: 16 bytes of ours, with no alignment asked for.
        unsafe { _mm_storeu_si128(place.as_mut_ptr().cast(), row) };
        let whole = bits(_mm_or_si128(slots, dead)) == 0xffff;
        at += if whole { N } else { 0 };
        slots = _mm_andnot_si128(_mm_set1_epi8(-i8::from(whole)), slots);
        let reads = _mm_and_si128(reads, run);
        bytes = _mm_add_epi8(bytes, reads);
        needs = _mm_or_si128(reads, _mm_and_si128(needs, stalled));

        // A step of every lane that moves.
        let mut come = [zero; 4];
        macro_rules! group {
            ($g:literal, $shift:literal) => {
                let moves = _mm_cvtepi8_epi32(_mm_srli_si128::<$shift>(run));
                let byte = _mm_cvtepu8_epi32(_mm_srli_si128::<$shift>(latch));
                let read = _mm_or_si128(_mm_slli_epi32::<8>(x[$g]), byte);
                let state = _mm_blendv_epi8(x[$g], read, _mm_and_si128(under[$g], moves));
                let comes = _mm_and_si128(_mm_cmpeq_epi32(_mm_max_epu32(state, _mm_set1_epi32(L as i32 + 1)), state), moves);
                let (lower, upper) = (_mm_cvtsi128_si64(state) as u64, _mm_extract_epi64::<1>(state) as u64);
                let mut look = |lane: usize, slot: u16| {
                    let (symbol, of, past) = tables[lane].look(slot.into());
                    came[lane] = symbol;
                    (of, past)
                };
                let p0 = look(4 * $g, lower as u16);
                let p1 = look(4 * $g + 1, (lower >> 32) as u16);
                let p2 = look(4 * $g + 2, upper as u16);
                let p3 = look(4 * $g + 3, (upper >> 32) as u16);
                let next = _mm_add_epi32(
                    _mm_mullo_epi32(four([p0.0, p1.0, p2.0, p3.0]), _mm_srli_epi32::<16>(state)),
                    four([p0.1, p1.1, p2.1, p3.1]),
                );
                x[$g] = _mm_blendv_epi8(state, next, comes);
                come[$g] = comes;
            };
        }
        group!(0, 0);
        group!(1, 4);
        group!(2, 8);
        if N == 16 {
            group!(3, 12);
        }
        new = narrow(come);
        full = _mm_or_si128(new, _mm_and_si128(full, stalled));
    }
    symbols = _mm_blendv_epi8(symbols, sixteen(came), new);

    (m.needs, m.full, m.slots) = (bits(needs) & m.pending, bits(full) & m.pending, bits(slots) & m.pending);
    let apart = |v: __m128i| (_mm_cvtsi128_si64(v) as u64 as u128 | (_mm_extract_epi64::<1>(v) as u64 as u128) << 64).to_le_bytes();
    let (symbols, latch, bytes) = (apart(symbols), apart(latch), apart(bytes));
    let x = x.map(|v| u128::from_le_bytes(apart(v)));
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
