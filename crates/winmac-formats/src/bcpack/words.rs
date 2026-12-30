//! Blocks rebuilt from their records a word at a time.
//!
//! [`super::Rebuild`]'s functions work an index, a channel and a bit field at
//! a time, with 8 or 16 bits for each value. Here a BC1 to BC5 block is kept
//! as it will be stored but for its indices' order, and referred to as that.
//! For BC7 and BC6H the 16 indices of a set are the 16 nibbles of a `u64`, a BC7 subset's endpoints its 8 bytes and a BC6H
//! endpoint three of its 16-bit lanes, every value with its top bit at the
//! top of its lane whatever its width. A residual is then added to all lanes
//! at once, and since lower bits are zero the sum needs no more than a mask.
//! Plain integer arithmetic: under Rosetta vector code gained nothing here.
//!
//! What is done is fixed by a block's mode, so each mode has its own code
//! ([`bc7_block`], [`bc6_block`]); what the modes' tables say is worked out
//! when it is compiled.
//!
//! The last 256 blocks are a ring that starts out holding the format's
//! dictionary, which stands in for blocks -1 to -255, and the place of the
//! block being made is blank while it is made: "no reference" (0 back) reads
//! that. So a reference is one index into the ring, with no cases.
//!
//! The same bytes as the functions named above, errors included (`parity`).

use super::{
    ANCHOR2, ANCHOR3A, ANCHOR3B, BC6_BITS, BC6_CODE, BC6_LAYOUT, BC7_BITS, BC7_INDEX, Bc6Ep, Bc6Ix, Bc7Ep, Bc7Ix, Error, HISTORY, Plain,
    bc6_index_bits,
};

const fn bytes(v: u8) -> u64 {
    v as u64 * 0x0101_0101_0101_0101
}
const fn nibbles(v: u8) -> u64 {
    v as u64 * 0x1111_1111_1111_1111
}
const fn shorts(v: u16) -> u64 {
    v as u64 * 0x0001_0001_0001_0001
}

/// `a + b` in every lane whose top bit `top` has.
#[inline(always)]
fn add(a: u64, b: u64, top: u64) -> u64 {
    ((a & !top) + (b & !top)) ^ ((a ^ b) & top)
}

#[inline(always)]
fn word(s: &[u8; 32], at: usize) -> u64 {
    u64::from_le_bytes(*s[at..].first_chunk().expect("inside the record"))
}
#[inline(always)]
fn half(s: &[u8; 32], at: usize) -> u64 {
    u16::from_le_bytes(*s[at..].first_chunk().expect("inside the record")).into()
}

/// A block's record of two symbols a lane: `r`, or with `ROWS` the two rows it
/// has there, the lanes' first symbols and their second ones, put together.
#[inline(always)]
fn record<const ROWS: bool, const N: usize>(r: &[u8; N]) -> [u8; N] {
    if ROWS { paired(r) } else { *r }
}

/// Two rows of a symbol a lane as one of each lane's two symbols.
#[inline(always)]
pub(super) fn paired<const N: usize>(r: &[u8; N]) -> [u8; N] {
    std::array::from_fn(|i| r[i % 2 * (N / 2) + i / 2])
}

/// The endpoint and index references ([`super::references`]) of a record of
/// two symbols a lane, which starts with `four`.
#[inline(always)]
fn references(four: &[u8]) -> (usize, usize) {
    // Each symbol's 4 bits on the even bits of its byte.
    let v = u32::from_le_bytes(*four.first_chunk().expect("inside the record")) & 0x0f0f_0f0f;
    let v = (v | v << 2) & 0x3333_3333;
    let v = (v | v << 1) & 0x5555_5555;
    let v = v | v >> 7;
    back(v as u8, (v >> 16) as u8)
}

/// The two references, from the first's zigzag-coded difference and the second.
#[inline(always)]
fn back(d: u8, ix: u8) -> (usize, usize) {
    let delta = (d >> 1) ^ (d & 1).wrapping_neg();
    (ix.wrapping_add(delta).into(), ix.into())
}

/// Eight index symbols as 16 nibbles of signed residuals: each byte's even
/// and odd bits are two zigzag-coded values, the odd one first in the first
/// six ([`super::nibbles`]).
#[inline(always)]
fn index_residuals(raw: u64) -> u64 {
    // The even bits of the first six bytes and the odd ones change places first.
    const SWAP: u64 = 0x0000_5555_5555_5555;
    let d = (raw ^ raw >> 1) & SWAP;
    let v = raw ^ d ^ d << 1;
    // Even bits to the low nibble, odd ones to the high one.
    let d = (v ^ v >> 1) & bytes(0x22);
    let v = v ^ d ^ d << 1;
    let d = (v ^ v >> 2) & bytes(0x0c);
    let v = v ^ d ^ d << 2;
    (v >> 1 & nibbles(7)) ^ ((v & nibbles(1)) * 15)
}

/// The indices of a set of `BITS` bits: the reference's and the residuals.
#[inline(always)]
fn indices<const BITS: u32>(reference: u64, raw: u64) -> u64 {
    add(reference, index_residuals(raw) << (4 - BITS) & nibbles(0xf << (4 - BITS) & 0xf), nibbles(8)) & nibbles(0xf << (4 - BITS) & 0xf)
}

/// `v` without its bit `at`.
#[inline(always)]
fn without(v: u64, at: u32) -> u64 {
    let low = (1u64 << at) - 1;
    v & low | v >> 1 & !low
}

/// `bits` at the bottom of every `lane` of 64.
const fn every(bits: u32, lane: u32) -> u64 {
    let mut all = 0;
    let mut at = 0;
    while at < 64 {
        all |= (u64::MAX >> (64 - bits)) << at;
        at += lane;
    }
    all
}

/// The low `bits` of each `lane` of `v` (zero above them) closed up, for
/// `lanes` lanes; `lane` and `lanes` powers of two.
#[inline(always)]
fn close_up(mut v: u64, mut bits: u32, mut lane: u32, lanes: u32) -> u64 {
    let (mut gap, mut n) = (lane - bits, 1);
    while n < lanes {
        // Of every two neighbours the upper one down to the lower one.
        let lower = every(bits, 2 * lane);
        v = v & lower | v >> gap & lower << bits;
        (bits, lane, gap, n) = (2 * bits, 2 * lane, 2 * gap, 2 * n);
    }
    v
}

/// A set's indices as the block has them: `BITS` bits each, less the top one
/// of each anchor. `anchors`: those beside the first index, the later first.
#[inline(always)]
fn index_field<const BITS: u32, const ANCHORS: usize>(v: u64, anchors: [u8; ANCHORS]) -> u64 {
    let mut v = if BITS == 4 { v } else { close_up(v >> (4 - BITS) & nibbles((1 << BITS) - 1), BITS, 4, 16) };
    for a in anchors {
        v = without(v, u32::from(a) * BITS + BITS - 1);
    }
    without(v, BITS - 1)
}

/// Where the pixels start that the second and third subset's anchors are,
/// the later first.
const ANCHORS3: [[u8; 2]; 64] = {
    let mut t = [[0; 2]; 64];
    let mut p = 0;
    while p < 64 {
        let (a, b) = (ANCHOR3A[p], ANCHOR3B[p]);
        assert!(a != b && a != 0 && b != 0 && ANCHOR2[p] != 0);
        t[p] = if a > b { [a, b] } else { [b, a] };
        p += 1;
    }
    t
};

// BC1, BC3, BC4 and BC5.

/// Their tables as this module reads them.
pub(super) struct Plains {
    /// Per symbol of four pixels' 2-bit residuals, those where a row's first four would be (BC1's, BC3's).
    quads: [[u16; 256]; 2],
    /// Per symbol of two pixels' 3-bit residuals, those (BC3's, BC4's, BC5's).
    pairs: [[u8; 64]; 3],
    /// The rings before the first block.
    one: Box<[u64; HISTORY]>,
    three: Box<[[u64; 2]; HISTORY]>,
    four: Box<[u64; HISTORY]>,
    five: Box<[[u64; 2]; HISTORY]>,
}

/// The lowest bit of every 3-bit index of a BC4 half.
const THREES: u64 = 0x2492_4924_9249 << 16;
/// A BC4 half's endpoints, and the top bit of each of its values.
const ALPHAS: u64 = 0xffff;
const ALPHA_TOPS: u64 = 0x8080 | THREES << 2;
/// A colour half's endpoints, and the top bit of each of its values.
const COLOURS: u64 = 0xffff_ffff;
const COLOUR_TOPS: u64 = 0x8410_8410 | 0xaaaa_aaaa << 32;

/// Zigzag-coded bytes as signed ones.
#[inline(always)]
fn signed(v: u64) -> u64 {
    (v >> 1 & bytes(0x7f)) ^ ((v & bytes(1)) * 0xff)
}

/// A half of a block: its endpoints after `ends`' and its indices after `set`'s.
#[inline(always)]
fn after(ends: u64, set: u64, residual: u64, of_ends: u64, tops: u64) -> u64 {
    add(ends & of_ends | set & !of_ends, residual, tops)
}

/// A BC4 half as it is stored: the line's ends are codes 0 and 1.
#[inline(always)]
fn alpha(v: u64) -> u64 {
    let next = v ^ v >> 1;
    let an_end = !(next | next >> 1) & THREES;
    // One more for each index, modulo 8, and for the line's ends the other way.
    (add(v & !ALPHAS, THREES, ALPHA_TOPS & !ALPHAS) ^ an_end) | (v ^ 0x8080) & ALPHAS
}

/// A colour half as it is stored.
#[inline(always)]
fn colour(v: u64) -> u64 {
    let (high, low) = (v & 0xaaaa_aaaa << 32, v & 0x5555_5555 << 32);
    v & COLOURS | high >> 1 | (high ^ low << 1)
}

impl Plains {
    pub(super) fn new(t: PlainTables) -> Plains {
        let quads = |rank: &[u8; 256]| rank.map(|v| u16::from(v & 15) | u16::from(v & 0xf0) << 4);
        let pairs = |rank: &[u8; 64]| rank.map(|v| v & 7 | (v >> 4 & 7) << 3);
        let three_bits = |ix: &[u8]| ix.iter().enumerate().fold(0, |acc, (p, &v)| acc | u64::from(v & 7) << (16 + 3 * p));
        let alpha = |ep: &[u8], ix: &[u8]| u64::from(ep[0]) | u64::from(ep[1]) << 8 | three_bits(ix);
        let colour = |ep: &[u8], ix: &[u8]| {
            let end = |e: &[u8]| u64::from(e[0] & 31) << 11 | u64::from(e[1] & 63) << 5 | u64::from(e[2] & 31);
            ix.iter().enumerate().fold(end(ep) | end(&ep[3..]) << 16, |acc, (p, &v)| acc | u64::from(v & 3) << (32 + 2 * p))
        };
        // One block back is the ring's last.
        fn ring<T: Copy + Default>(dictionary: &[Plain], of: impl Fn(&Plain) -> T) -> Box<[T; HISTORY]> {
            let mut ring = Box::new([T::default(); HISTORY]);
            ring[1..].iter_mut().rev().zip(dictionary).for_each(|(slot, p)| *slot = of(p));
            ring
        }
        Plains {
            quads: [quads(t.rank1), quads(t.rank3c)],
            pairs: [pairs(t.rank3a), pairs(t.rank4), pairs(t.rank5)],
            one: ring(t.bc1, |p| colour(&p.ep, &p.ix[..16])),
            three: ring(t.bc3, |p| [alpha(&p.ep[6..], &p.ix[..16]), colour(&p.ep, &p.ix[16..])]),
            four: ring(t.bc4, |p| alpha(&p.ep, &p.ix[..16])),
            five: ring(t.bc5, |p| [alpha(&p.ep, &p.ix[..16]), alpha(&p.ep[2..], &p.ix[16..])]),
        }
    }

    /// The residuals of a colour half's indices.
    #[inline(always)]
    fn quads(&self, of: usize, s: &[u8; 4]) -> u64 {
        let [a, b, c, d] = s.map(|v| u64::from(self.quads[of][usize::from(v)]));
        (a | b << 4 | c << 16 | d << 20) << 32
    }

    /// The residuals of a BC4 half's indices.
    #[inline(always)]
    fn pairs(&self, of: usize, s: &[u8; 8]) -> u64 {
        let v = s.map(|v| u64::from(self.pairs[of][usize::from(v & 63)]));
        v[0] << 16 | v[1] << 22 | v[2] << 28 | v[3] << 34 | v[4] << 40 | v[5] << 46 | v[6] << 52 | v[7] << 58
    }
}

/// What [`Plains::new`] takes of [`super::Tables`].
pub(super) struct PlainTables<'t> {
    pub(super) rank1: &'t [u8; 256],
    pub(super) rank3a: &'t [u8; 64],
    pub(super) rank3c: &'t [u8; 256],
    pub(super) rank4: &'t [u8; 64],
    pub(super) rank5: &'t [u8; 64],
    pub(super) bc1: &'t [Plain],
    pub(super) bc3: &'t [Plain],
    pub(super) bc4: &'t [Plain],
    pub(super) bc5: &'t [Plain],
}

/// `N` bytes of a record from `at` on.
#[inline(always)]
fn part<const N: usize>(s: &[u8], at: usize) -> &[u8; N] {
    s[at..].first_chunk().expect("inside the record")
}

/// A BC1 stream's blocks.
fn bc1(t: &Words, records: &[u8], out: &mut [u8]) {
    let t = &t.plain;
    let mut ring = *t.one;
    for (i, (s, block)) in records.as_chunks::<12>().0.iter().zip(out.as_chunks_mut::<8>().0).enumerate() {
        ring[i % HISTORY] = 0;
        let (ends, set) = back(s[0], s[1]);
        // Red, green and blue of each end: the second's 32 bits up.
        let v = signed(u64::from_le_bytes(*part(s, 2)) & 0xffff_ffff_ffff);
        let v = v & 0xff_ffff | v >> 24 << 32;
        let v = v << 11 & 0xf800_0000_f800 | v >> 3 & 0x07e0_0000_07e0 | v >> 16 & 0x001f_0000_001f;
        let residual = v & 0xffff | v >> 16 & 0xffff_0000 | t.quads(0, part(s, 8));
        let v = after(ring[i.wrapping_sub(ends) % HISTORY], ring[i.wrapping_sub(set) % HISTORY], residual, COLOURS, COLOUR_TOPS);
        ring[i % HISTORY] = v;
        *block = colour(v).to_le_bytes();
    }
}

/// A BC3 stream's blocks.
fn bc3<const ROWS: bool>(t: &Words, records: &[u8], out: &mut [u8]) {
    let t = &t.plain;
    let mut ring = *t.three;
    for (i, (s, block)) in records.as_chunks::<24>().0.iter().zip(out.as_chunks_mut::<16>().0).enumerate() {
        let s = &record::<ROWS, 24>(s);
        ring[i % HISTORY] = [0; 2];
        let (ends, set) = references(s);
        let (ends, set) = (ring[i.wrapping_sub(ends) % HISTORY], ring[i.wrapping_sub(set) % HISTORY]);
        let first = signed(u64::from(u16::from_le_bytes(*part(s, 4)))) | t.pairs(0, part(s, 6));
        // Red of both ends, green, blue.
        let v = signed(u64::from_le_bytes(*part(s, 14)) & 0xffff_ffff_ffff);
        let both = |at: u32, bits: u64, to: u32| (v >> at & bits | (v >> (at + 8) & bits) << 16) << to;
        let second = both(0, 31, 11) | both(16, 63, 5) | both(32, 31, 0) | t.quads(1, part(s, 20));
        let v = [after(ends[0], set[0], first, ALPHAS, ALPHA_TOPS), after(ends[1], set[1], second, COLOURS, COLOUR_TOPS)];
        ring[i % HISTORY] = v;
        *block = (u128::from(alpha(v[0])) | u128::from(colour(v[1])) << 64).to_le_bytes();
    }
}

/// A BC4 stream's blocks.
fn bc4(t: &Words, records: &[u8], out: &mut [u8]) {
    let t = &t.plain;
    let mut ring = *t.four;
    for (i, (s, block)) in records.as_chunks::<12>().0.iter().zip(out.as_chunks_mut::<8>().0).enumerate() {
        ring[i % HISTORY] = 0;
        let (ends, set) = back(s[0], s[1]);
        let residual = signed(u64::from(u16::from_le_bytes(*part(s, 2)))) | t.pairs(1, part(s, 4));
        let v = after(ring[i.wrapping_sub(ends) % HISTORY], ring[i.wrapping_sub(set) % HISTORY], residual, ALPHAS, ALPHA_TOPS);
        ring[i % HISTORY] = v;
        *block = alpha(v).to_le_bytes();
    }
}

/// A BC5 stream's blocks.
fn bc5<const ROWS: bool>(t: &Words, records: &[u8], out: &mut [u8]) {
    let t = &t.plain;
    let mut ring = *t.five;
    for (i, (s, block)) in records.as_chunks::<24>().0.iter().zip(out.as_chunks_mut::<16>().0).enumerate() {
        let s = &record::<ROWS, 24>(s);
        ring[i % HISTORY] = [0; 2];
        let (ends, set) = references(s);
        let (ends, set) = (ring[i.wrapping_sub(ends) % HISTORY], ring[i.wrapping_sub(set) % HISTORY]);
        let half = |k: usize| {
            let residual = signed(u64::from(u16::from_le_bytes(*part(s, 4 + 2 * k)))) | t.pairs(2, part(s, 8 + 8 * k));
            after(ends[k], set[k], residual, ALPHAS, ALPHA_TOPS)
        };
        let v = [half(0), half(1)];
        ring[i % HISTORY] = v;
        *block = (u128::from(alpha(v[0])) | u128::from(alpha(v[1])) << 64).to_le_bytes();
    }
}

// BC7.

/// What later blocks may refer to.
#[derive(Clone, Copy, Default)]
struct Seven {
    /// Per subset R0 R1 G0 G1 B0 B1 A0 A1.
    rows: [u64; 3],
    subsets: u64,
    indices: [u64; 2],
}

/// A control code ([`super::Tables`]'s `ctrl7`) taken apart; mode 8: not one.
#[derive(Clone, Copy)]
struct Control {
    mode: u8,
    partition: u8,
    rotation: u8,
    /// Mode 4's index selector.
    selector: u8,
}

/// The tables as this module reads them.
pub(super) struct Words {
    plain: Plains,
    controls: Box<[Control; 512]>,
    /// The ring before the first block.
    seven: Box<[Seven; HISTORY]>,
    six: Box<[Six; HISTORY]>,
}

/// The subsets of a BC7 mode.
const fn subsets(mode: usize) -> usize {
    match mode {
        0 | 2 => 3,
        1 | 3 | 7 => 2,
        _ => 1,
    }
}
const fn has_pbits(mode: usize) -> bool {
    matches!(mode, 0 | 1 | 3 | 6 | 7)
}

impl Words {
    /// `None` for control codes whose subsets are not their mode's, which
    /// the format's own never are: [`super::bc7`] reads those as they say.
    pub(super) fn new(plain: Plains, ctrl7: &[u16; 512], bc7: &[(Bc7Ep, Bc7Ix)], bc6: &[(Bc6Ep, Bc6Ix)]) -> Option<Words> {
        let mut controls = Box::new([Control { mode: 8, partition: 0, rotation: 0, selector: 0 }; 512]);
        for (c, &word) in controls.iter_mut().zip(ctrl7).filter(|(_, w)| **w != 0) {
            let mode = word & 7;
            if usize::from((word & 0xff) >> 6) != subsets(mode.into()) {
                return None;
            }
            // Mode 0 has four bits for its partition.
            let partition = (word >> 8 & 63) as u8;
            if mode == 0 && partition > 15 {
                return None;
            }
            *c = Control { mode: mode as u8, partition, rotation: super::rotation(word) as u8, selector: (word >> 5 & 1) as u8 };
        }
        // The value's top bits, as a reference is added.
        let nibble = |v: i16, bits: u8| if bits == 0 || bits > 16 { 0 } else { u64::from((v as u16) << (16 - bits) >> 12) };
        let set = |ix: &[i16; 16], bits| ix.iter().enumerate().fold(0, |acc, (p, &v)| acc | nibble(v, bits) << (4 * p));
        let mut seven = Box::new([Seven::default(); HISTORY]);
        let mut six = Box::new([Six::default(); HISTORY]);
        for (back, ((ep, ix), (ep6, ix6))) in (1..HISTORY).zip(bc7.iter().zip(bc6)) {
            let row = |r: &[u16; 8]| r.iter().enumerate().fold(0, |acc, (c, &v)| acc | u64::from(v >> 8) << (8 * c));
            seven[HISTORY - back] = Seven {
                rows: [row(&ep.rows[0]), row(&ep.rows[1]), row(&ep.rows[2])],
                subsets: u64::from((ep.ctrl & 0xff) >> 6),
                indices: [set(&ix.ix[0], ix.bits[0]), set(&ix.ix[1], ix.bits[1])],
            };
            let lanes = |e: &[u16; 3]| u64::from(e[0]) | u64::from(e[1]) << 16 | u64::from(e[2]) << 32;
            six[HISTORY - back] = Six {
                ends: [lanes(&ep6.e[0]), lanes(&ep6.e[1]), lanes(&ep6.e[2]), lanes(&ep6.e[3])],
                indices: set(&ix6.ix, bc6_index_bits(ix6.mode)),
            };
        }
        Some(Words { plain, controls, seven, six })
    }
}

/// The top bits kept of each endpoint byte, and how far up a residual goes:
/// for red, and for the other channels, of a mode with one width but for red's
/// p-bit and alpha.
#[inline(always)]
fn bc7_keep(bits: u32, channels: u64) -> u64 {
    bytes((0xff00 >> bits) as u8) & channels
}
const RED: u64 = 0xffff;
const ALPHA: u64 = 0xffff << 48;

/// The fields of a channel group: `n` bits from the top of each byte of `v`.
#[inline(always)]
fn fields(v: u64, n: u32, count: u32) -> u64 {
    close_up(v >> (8 - n) & bytes((0xff >> (8 - n)) as u8) & (u64::MAX >> (64 - 8 * count)), n, 8, count)
}

/// Blocks `i` of mode `M` from its record: what it leaves for later blocks,
/// and the block.
#[inline(always)]
fn bc7_block<const M: usize, const B0: u32, const B1: u32>(ring: &mut [Seven; HISTORY], i: usize, s: &[u8; 32], c: Control) -> u128 {
    const { assert!(BC7_INDEX[M][0] as u32 == B0 && BC7_INDEX[M][1] as u32 == B1) };
    let n = const { subsets(M) };
    let (colour, alpha) = const { (BC7_BITS[M][0] as u32, BC7_BITS[M][3] as u32) };
    let (ends, set) = references(s);
    let (from, shown) = (&ring[i.wrapping_sub(ends) % HISTORY], &ring[i.wrapping_sub(set) % HISTORY]);

    // Endpoints. Two widths at most: red with its p-bit and the rest, or
    // colour and alpha, which a rotation puts in another channel's place.
    let place = if const { M == 4 || M == 5 } { [48, 0, 16, 32][usize::from(c.rotation & 3)] } else { 48 };
    let (wide, wide_bits, rest, rest_bits) = if const { has_pbits(M) } {
        (RED, colour + 1, if alpha == 0 { !RED & !ALPHA } else { !RED }, colour)
    } else if alpha == 0 {
        (0, 8, !ALPHA, colour)
    } else {
        (RED << place, alpha, !(RED << place), colour)
    };
    let (wide_keep, rest_keep) = (bc7_keep(wide_bits, wide), bc7_keep(rest_bits, rest));
    let row = |base: u64, symbols: u64| {
        let z = signed(symbols);
        let residual = z << (8 - rest_bits) & rest_keep | z << (8 - wide_bits) & wide_keep;
        add(base & (rest_keep | wide_keep), residual, bytes(0x80))
    };
    let mut rows = [row(from.rows[0], word(s, 4)), 0, 0];
    // A row the reference lacks builds on its first.
    if n > 1 {
        rows[1] = row(if from.subsets > 1 { from.rows[1] } else { from.rows[0] }, word(s, 12));
    }
    if n > 2 {
        let symbols = half(s, 20) | half(s, 10) << 16 | half(s, 18) << 32;
        rows[2] = row(if from.subsets > 2 { from.rows[2] } else { from.rows[0] }, symbols);
    }

    // Indices.
    let first = indices::<B0>(shown.indices[0], word(s, 22));
    let second = if B1 == 0 {
        0
    } else if B1 == 2 {
        indices::<2>(shown.indices[1], word(s, 12) & 0xffff_ffff_ffff | half(s, 20) << 48)
    } else {
        unreachable!()
    };
    ring[i % HISTORY] = Seven { rows, subsets: n as u64, indices: [first, second] };

    // The block.
    let mut v = 1u128 << M;
    let mut at = M as u32 + 1;
    match M {
        0 => {
            v |= u128::from(c.partition) << at;
            at += 4;
        }
        4 => {
            v |= u128::from(c.rotation | c.selector << 2) << at;
            at += 3;
        }
        5 => {
            v |= u128::from(c.rotation) << at;
            at += 2;
        }
        6 => {}
        _ => {
            v |= u128::from(c.partition) << at;
            at += 6;
        }
    }
    let [r0, r1, r2] = rows;
    if n == 1 {
        let r = if place == 48 {
            r0
        } else {
            let d = (r0 >> place ^ r0 >> 48) & 0xffff;
            r0 ^ d << 48 ^ d << place
        };
        if colour == alpha {
            v |= u128::from(fields(r, colour, 8)) << at;
        } else {
            v |= u128::from(close_up_six(r, colour)) << at;
            v |= u128::from(fields(r >> 48, alpha, 2)) << (at + 6 * colour);
        }
        at += 6 * colour + 2 * alpha;
    } else if n == 2 {
        // Two channels at a time, the subsets' ends side by side.
        let zip = |a: u64, b: u64| {
            let apart = |x: u64| (x | x << 16) & 0x0000_ffff_0000_ffff;
            apart(a & 0xffff_ffff) | apart(b & 0xffff_ffff) << 16
        };
        v |= u128::from(fields(zip(r0, r1), colour, 8)) << at;
        at += 8 * colour;
        let high = zip(r0 >> 32, r1 >> 32);
        if alpha == 0 {
            v |= u128::from(fields(high, colour, 4)) << at;
            at += 4 * colour;
        } else {
            v |= u128::from(fields(high, colour, 8)) << at;
            at += 8 * colour;
        }
    } else {
        for channel in [0, 16, 32] {
            let ends = r0 >> channel & 0xffff | (r1 >> channel & 0xffff) << 16 | (r2 >> channel & 0xffff) << 32;
            v |= u128::from(close_up_six(ends, colour)) << at;
            at += 6 * colour;
        }
    }
    if const { has_pbits(M) } {
        // Red's lowest bit.
        let low = 7 - colour;
        let pair = |r: u64| (r >> low & 1 | r >> (low + 7) & 2) as u128;
        if M == 1 {
            v |= u128::from(r0 >> low & 1 | (r1 >> low & 1) << 1) << at;
            at += 2;
        } else {
            v |= pair(r0) << at;
            at += 2;
            if n > 1 {
                v |= pair(r1) << at;
                at += 2;
            }
            if n > 2 {
                v |= pair(r2) << at;
                at += 2;
            }
        }
    }
    let part = usize::from(c.partition % 64);
    let first = match n {
        1 => index_field::<B0, 0>(first, []),
        2 => index_field::<B0, 1>(first, [ANCHOR2[part]]),
        _ => index_field::<B0, 2>(first, ANCHORS3[part]),
    };
    if B1 == 0 {
        v | u128::from(first) << at
    } else {
        let second = index_field::<2, 0>(second, []);
        // Mode 4 has its set of 2 bits first.
        if M == 4 { v | u128::from(second) << at | u128::from(first) << (at + 31) } else { v | u128::from(first) << at | u128::from(second) << (at + 31) }
    }
}

/// [`fields`] for six bytes.
#[inline(always)]
fn close_up_six(v: u64, n: u32) -> u64 {
    let v = close_up(v >> (8 - n) & bytes((0xff >> (8 - n)) as u8), n, 8, 4);
    v & ((1 << (4 * n)) - 1) | (v >> 32 & ((1 << (2 * n)) - 1)) << (4 * n)
}

/// [`super::bc7`] for a whole stream.
fn bc7<const ROWS: bool>(t: &Words, records: &[u8], out: &mut [u8]) -> Result<(), Error> {
    let mut ring = *t.seven;
    for (i, (s, block)) in records.as_chunks::<32>().0.iter().zip(out.as_chunks_mut::<16>().0).enumerate() {
        let s = &record::<ROWS, 32>(s);
        let c = t.controls[usize::from(s[31] & 15) << 5 | usize::from(s[30] & 31)];
        ring[i % HISTORY] = Seven::default();
        let v = match c.mode {
            0 => bc7_block::<0, 3, 0>(&mut ring, i, s, c),
            1 => bc7_block::<1, 3, 0>(&mut ring, i, s, c),
            2 => bc7_block::<2, 2, 0>(&mut ring, i, s, c),
            3 => bc7_block::<3, 2, 0>(&mut ring, i, s, c),
            4 => bc7_block::<4, 3, 2>(&mut ring, i, s, c),
            5 => bc7_block::<5, 2, 2>(&mut ring, i, s, c),
            6 => bc7_block::<6, 4, 0>(&mut ring, i, s, c),
            7 => bc7_block::<7, 2, 0>(&mut ring, i, s, c),
            _ => return Err(Error("unused BC7 control code")),
        };
        *block = v.to_le_bytes();
    }
    Ok(())
}

// BC6H.

/// What later blocks may refer to: the endpoints' R, G and B, and the indices.
#[derive(Clone, Copy, Default)]
struct Six {
    ends: [u64; 4],
    indices: u64,
}

/// The top `bits` of 16, for a channel each.
const fn bc6_keep(bits: [u8; 3]) -> u64 {
    let mut keep = 0;
    let mut c = 0;
    while c < 3 {
        keep |= (0xffff_0000u64 >> bits[c] & 0xffff) << (16 * c);
        c += 1;
    }
    keep
}

/// The channels of `bits` with the width `of`.
const fn bc6_channels(bits: [u8; 3], of: u8) -> u64 {
    let mut lanes = 0;
    let mut c = 0;
    while c < 3 {
        if bits[c] == of {
            lanes |= 0xffff << (16 * c);
        }
        c += 1;
    }
    lanes
}

const fn least(bits: [u8; 3]) -> u8 {
    let m = if bits[0] < bits[1] { bits[0] } else { bits[1] };
    if m < bits[2] { m } else { bits[2] }
}

/// A run of a mode's header: from which bits of which endpoint, to which of
/// the block's.
struct Placed {
    partition: bool,
    end: usize,
    from: u32,
    mask: u64,
    at: u32,
    len: u32,
}

/// Run `k` of mode `m`; past the last one an empty one.
const fn placed(m: usize, k: usize) -> Placed {
    let mut at = BC6_CODE[m].1;
    let mut i = 0;
    while i < k && i < BC6_LAYOUT[m].len() {
        at += BC6_LAYOUT[m][i].len as u32;
        i += 1;
    }
    if k >= BC6_LAYOUT[m].len() {
        return Placed { partition: false, end: 0, from: 0, mask: 0, at, len: 0 };
    }
    let run = &BC6_LAYOUT[m][k];
    let len = run.len as u32;
    if run.ch == 3 {
        return Placed { partition: true, end: 0, from: 0, mask: 0, at, len };
    }
    let width = BC6_BITS[m][if run.ep == 0 { 0 } else { 1 + run.ch as usize }] as u32;
    Placed { partition: false, end: run.ep as usize, from: 16 * run.ch as u32 + 16 - width + run.first as u32, mask: (1 << len) - 1, at, len }
}

#[inline(always)]
fn bc6_block<const M: usize, const BITS: u32>(ring: &mut [Six; HISTORY], i: usize, s: &[u8; 32]) -> u128 {
    const { assert!(bc6_index_bits(M as u8) as u32 == BITS) };
    let two = const { M < 11 };
    let base = const { BC6_BITS[M][0] as u32 };
    const fn delta(mode: usize) -> [u8; 3] {
        [BC6_BITS[mode][1], BC6_BITS[mode][2], BC6_BITS[mode][3]]
    }
    // The other endpoints' channels are of one width, or one is a bit wider.
    let low = const { least(delta(M)) };
    let (keep, narrow) = const { (bc6_keep(delta(M)), bc6_channels(delta(M), least(delta(M)))) };
    let base_keep = const { bc6_keep([BC6_BITS[M][0]; 3]) };
    let (ends, set) = references(s);
    let (from, shown) = (ring[i.wrapping_sub(ends) % HISTORY].ends, ring[i.wrapping_sub(set) % HISTORY].indices);

    let zigzag = |v: u64| (v >> 1 & shorts(0x7fff)) ^ ((v & shorts(1)) * 0xffff);
    // A 16-bit residual is two symbols, the first on the even bits.
    let wide = |pairs: u64| {
        let d = (pairs ^ pairs >> 4) & shorts(0x00f0);
        let v = pairs ^ d ^ d << 4;
        let d = (v ^ v >> 2) & shorts(0x0c0c);
        let v = v ^ d ^ d << 2;
        let d = (v ^ v >> 1) & shorts(0x2222);
        zigzag(v ^ d ^ d << 1)
    };
    let other = |from: u64, residual: u64| {
        let up = 16 - u32::from(low);
        add(from, residual << up & narrow & keep | residual << (up - 1) & !narrow & keep, shorts(0x8000)) & keep
    };
    let e0 = add(from[0], wide(word(s, 4)) << (16 - base) & base_keep, shorts(0x8000)) & base_keep;
    let e1 = other(from[1], wide(word(s, 10)));
    let (e2, e3) = if two {
        let v = word(s, 16);
        (other(from[2], zigzag(v & shorts(0xff))), other(from[3], zigzag(v >> 8 & shorts(0xff))))
    } else {
        // One region: later blocks of two see the base at the others' width, and the second endpoint again.
        (e0 << (base - u32::from(low)) & keep, e1)
    };
    let indices = indices::<BITS>(shown, word(s, 22));
    ring[i % HISTORY] = Six { ends: [e0, e1, e2, e3], indices };

    let ends = [e0, e1, e2, e3].map(|e| e ^ shorts(0x8000));
    let partition = s[31] & 31;
    let (mut lo, mut hi) = (const { BC6_CODE[M].0 }, 0u64);
    // Every run where the mode has it: as a loop over the table this was half of a block's time.
    macro_rules! runs {
        ($($k:literal)*) => {$(
            if const { $k < BC6_LAYOUT[M].len() } {
                let to = const { placed(M, $k) };
                let bits = if to.partition { partition.into() } else { ends[to.end] >> to.from & to.mask };
                if to.at < 64 {
                    lo |= bits << to.at;
                }
                if to.at >= 64 {
                    hi |= bits << (to.at - 64);
                } else if to.at + to.len > 64 {
                    hi |= bits >> (64 - to.at);
                }
            }
        )*};
    }
    runs!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27);
    const { assert!(BC6_LAYOUT[M].len() <= 28) };
    let at = const { placed(M, usize::MAX).at };
    // An index is kept signed and stored from 0 up.
    let indices = indices ^ nibbles(8);
    let field = if two { index_field::<BITS, 1>(indices, [ANCHOR2[usize::from(partition)]]) } else { index_field::<BITS, 0>(indices, []) };
    u128::from(lo) | u128::from(hi) << 64 | u128::from(field) << at
}

/// [`super::bc6`] for a whole stream.
fn bc6<const ROWS: bool>(t: &Words, records: &[u8], out: &mut [u8]) -> Result<(), Error> {
    let mut ring = *t.six;
    for (i, (s, block)) in records.as_chunks::<32>().0.iter().zip(out.as_chunks_mut::<16>().0).enumerate() {
        let s = &record::<ROWS, 32>(s);
        ring[i % HISTORY] = Six::default();
        let v = match s[30] {
            0 => bc6_block::<1, 3>(&mut ring, i, s),
            1 => bc6_block::<2, 3>(&mut ring, i, s),
            2 => bc6_block::<3, 3>(&mut ring, i, s),
            3 => bc6_block::<4, 3>(&mut ring, i, s),
            4 => bc6_block::<5, 3>(&mut ring, i, s),
            5 => bc6_block::<6, 3>(&mut ring, i, s),
            6 => bc6_block::<7, 3>(&mut ring, i, s),
            7 => bc6_block::<8, 3>(&mut ring, i, s),
            8 => bc6_block::<9, 3>(&mut ring, i, s),
            9 => bc6_block::<10, 3>(&mut ring, i, s),
            10 => bc6_block::<11, 4>(&mut ring, i, s),
            11 => bc6_block::<12, 4>(&mut ring, i, s),
            12 => bc6_block::<13, 4>(&mut ring, i, s),
            13 => bc6_block::<14, 4>(&mut ring, i, s),
            _ => return Err(Error("BC6H mode out of range")),
        };
        *block = v.to_le_bytes();
    }
    Ok(())
}

/// The blocks of BC number `bc`, of 1 and 3 to 7, from `records`. `ROWS`: each
/// lane's two symbols are in two rows ([`record`]); no matter to those of one.
pub(super) fn run<const ROWS: bool>(bc: u8, t: &Words, records: &[u8], out: &mut [u8]) -> Result<(), Error> {
    match bc {
        1 => bc1(t, records, out),
        3 => bc3::<ROWS>(t, records, out),
        4 => bc4(t, records, out),
        5 => bc5::<ROWS>(t, records, out),
        6 => return bc6::<ROWS>(t, records, out),
        _ => return bc7::<ROWS>(t, records, out),
    }
    Ok(())
}
