// The lane loop is fast-bcpack's (`rans::decode_lanes_fast`), by Sergey Aksenov
// (https://github.com/SergeAx/fast-bcpack), a fork of bcpack-rs by Ahmet Dedeler
// (https://github.com/Ahmet-Dedeler/bcpack-rs). SPDX-License-Identifier: MIT OR Apache-2.0
//! The lanes of a BCPack stream decoded in bursts, into one record a block.
//!
//! `fast-bcpack`'s scalar lane loop, changed in two ways for this process,
//! which is x86-64 code run by Rosetta:
//!
//! - Its AVX2 lanes are slower there than its scalar ones (an M5: BC1 73 MB/s
//!   against 111, BC7 46 against 64 for 16 KiB), so there are none.
//! - Its scalar loop writes each lane's symbols as a run of their own, two
//!   bytes a symbol. For the sizes textures have, all 12 or 16 runs lie on
//!   the same cache sets, and from 64 KiB of output on it loses most of what
//!   it gained. Here a symbol is a byte and goes where the block that needs
//!   it is ([`super::Rebuild`]'s records).
//!
//! The schedule is the format's, as [`super::lanes`] has it: each clock the
//! lanes take at most 8 bytes between them, in order. Most clocks are plain
//! (no lane begins or ends a fragment), and run in a short loop until one
//! that is not.
//!
//! A stream is refused (`None`) where `fast-bcpack` refuses it: one that runs
//! out, or a lane that ends outside the three legal states.

use super::MODELS;
use std::hint::select_unpredictable;
use std::sync::OnceLock;

/// Symbols are decoded while a lane's state is above this.
pub(super) const L: u32 = super::LOW;
pub(super) const FEED: usize = super::ROUND_BYTES;
const MAX_LANES: usize = 16;

/// A model: which symbol a slot (the low 16 bits of a state) stands for.
pub(super) trait Model: Sized {
    /// Whether the plain clocks are [`steady`]'s.
    const STEADY: bool;
    /// Model `m` of `t`, made when a stream first uses it.
    fn get(t: &super::Tables, m: usize) -> &Self;
    /// The symbol that owns `slot`, how many slots it owns, and how far into them this one is.
    fn look(&self, slot: u32) -> (u8, u32, u32);
}

/// By slot the symbol, and by symbol its frequency << 16 | its first slot.
pub(super) struct Table {
    params: [u32; 256],
    symbols: [u8; 1 << 16],
}

impl Model for Table {
    const STEADY: bool = false;

    fn get(t: &super::Tables, m: usize) -> &Self {
        t.burst.large[m].get_or_init(|| {
            let mut table = Box::new(Table { params: [0; 256], symbols: [0; 1 << 16] });
            for (symbol, first, of) in symbols(t, m) {
                table.params[symbol] = of << 16 | first;
                table.symbols[first as usize..(first + of) as usize].fill(symbol as u8);
            }
            table
        })
    }

    #[inline(always)]
    fn look(&self, slot: u32) -> (u8, u32, u32) {
        let symbol = self.symbols[slot as u16 as usize];
        let param = self.params[usize::from(symbol)];
        (symbol, param >> 16, slot.wrapping_sub(param & 0xffff))
    }
}

/// [`Table`] in little: by every 16 slots the symbol of the first, from which
/// the slot's own is seldom more than one away.
///
/// A lane has a model of its own, so a stream reads 12 or 16 tables at random.
/// That is 1 MiB of [`Table`]s, for a texture that is often less than a tenth
/// of it; these are 5 KiB each.
pub(super) struct Small {
    /// As [`Table`]'s.
    params: [u32; 256],
    runs: [u8; 1 << 12],
}

impl Model for Small {
    const STEADY: bool = true;

    fn get(t: &super::Tables, m: usize) -> &Self {
        t.burst.small[m].get_or_init(|| {
            let mut small = Box::new(Small { params: [0xffff_0000; 256], runs: [0; 1 << 12] });
            for (symbol, first, of) in symbols(t, m) {
                small.params[symbol] = of << 16 | first;
                small.runs[first.div_ceil(16) as usize..(first + of).div_ceil(16) as usize].fill(symbol as u8);
            }
            small
        })
    }

    #[inline(always)]
    fn look(&self, slot: u32) -> (u8, u32, u32) {
        let mut symbol = self.runs[(slot >> 4) as usize & 0xfff];
        let param = self.params[usize::from(symbol)];
        let (mut of, mut past) = (param >> 16, slot.wrapping_sub(param & 0xffff));
        // Slot 0, which is never coded, is before symbol 0's first.
        while past >= of && slot != 0 {
            symbol = symbol.wrapping_add(1);
            past -= of;
            of = self.params[usize::from(symbol)] >> 16;
        }
        (symbol, of, past)
    }
}

/// Model `m`'s symbols in order: each one's first slot and how many it owns.
fn symbols(t: &super::Tables, m: usize) -> impl Iterator<Item = (usize, u32, u32)> {
    let (freq, start) = (&t.freq[m], &t.start[m]);
    // Symbol 0 owns slots 1 to f - 1; slot 0 is never coded.
    std::iter::once((0, 1, freq[0] - 1)).chain((1..m / 16 + 2).flat_map(move |b| {
        let f = freq[b];
        (0..1u32 << (b - 1)).map(move |q| ((1 << (b - 1)) + q as usize, start[b] + q * f, f))
    }))
}

/// The models of both kinds, each made when a stream first uses it.
pub(super) struct Models {
    large: [OnceLock<Box<Table>>; MODELS],
    small: [OnceLock<Box<Small>>; MODELS],
}

impl Models {
    pub(super) fn new() -> Self {
        Models { large: [const { OnceLock::new() }; MODELS], small: [const { OnceLock::new() }; MODELS] }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Header,
    Length,
    LengthHigh,
    /// Bytes of the fragment are still to be read.
    Payload,
    /// All are read; symbols still come out of the state.
    Drain,
}

pub(super) struct Lane<'t, M> {
    pub(super) x: u32,
    /// Bytes of the fragment still to read, symbols of the lane still to decode.
    pub(super) bytes: u32,
    pub(super) symbols: u32,
    /// Where the next symbol goes.
    pub(super) out: usize,
    /// Symbols of the block decoded ([`decode`]'s `PER`).
    nth: usize,
    pub(super) table: &'t M,
    pub(super) latch: u8,
    latched: bool,
    at: At,
    width: u8,
    model: u8,
    long: bool,
    reset: bool,
    done: bool,
}

impl<M: Model> Lane<'_, M> {
    /// Whether its next clock is a plain one: it neither reads the last byte
    /// of its fragment nor, with all read, has come down to `L`.
    #[inline(always)]
    fn plain_next(&self, draining: bool) -> bool {
        !((self.bytes < 2 && self.x < L) || (draining && self.x == L))
    }

    fn asks(&self) -> bool {
        !self.latched && (self.at == At::Payload && self.bytes > 0 || matches!(self.at, At::Header | At::Length | At::LengthHigh)) && !self.done
    }

    /// Decodes a symbol from `x`, which is above `L`, to its place in `records`.
    #[inline(always)]
    fn symbol<const PER: usize>(&mut self, x: u32, stride: usize, records: &mut [u8]) {
        let (symbol, of, past) = self.table.look(x & 0xffff);
        records[self.out] = symbol;
        self.nth += 1;
        if self.nth == PER {
            self.nth = 0;
            self.out += stride - (PER - 1);
        } else {
            self.out += 1;
        }
        self.symbols -= 1;
        self.x = of.wrapping_mul(x >> 16).wrapping_add(past);
    }
}

fn legal_end(x: u32) -> bool {
    x == L || x == L >> 8 || x == L >> 16
}

fn bits(mut mask: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        (mask != 0).then(|| {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            i
        })
    })
}

/// Decodes `records.len() / (widths.len() * PER)` blocks of `PER` symbols a
/// lane from `data`: symbol `k` of lane `j` of block `b` goes to
/// `(b * widths.len() + j) * PER + k`.
///
/// With [`Small`] models (and then `PER` 1) the plain clocks are [`steady`]'s,
/// or with `VECTORS`, where the processor has them, `super::vector::steady`'s.
pub(super) fn decode<const PER: usize, const VECTORS: bool, M: Model>(t: &super::Tables, widths: &[u8], data: &[u8], records: &mut [u8]) -> Option<()> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec"))]
    let vectors = VECTORS && super::vector::available();
    let n = widths.len();
    let stride = n * PER;
    if n == 0 || n > MAX_LANES || records.is_empty() || !records.len().is_multiple_of(stride) {
        return None;
    }
    let symbols = u32::try_from(records.len() / n).ok()?;
    let model = |m: u8| M::get(t, m.into());
    let first = model(0);
    let mut lanes: [Lane<M>; MAX_LANES] = std::array::from_fn(|i| Lane {
        x: 0,
        bytes: 0,
        symbols,
        out: i * PER,
        nth: 0,
        table: first,
        latch: 0,
        latched: false,
        at: At::Header,
        width: widths.get(i).copied().unwrap_or(0),
        model: 0,
        long: false,
        reset: false,
        done: false,
    });
    let lanes = &mut lanes[..n];
    let mut pos = 0;
    // By lane: a symbol of this round handed over; a symbol decoded and not
    // handed over; a byte asked for; in `Payload`; in `Drain`; not finished.
    let (mut slots, mut full) = (0u32, 0u32);
    let mut pending = (1u32 << n) - 1;
    let mut needs = pending;
    let (mut payload, mut drain) = (0u32, 0u32);
    let mut idle = 0;
    loop {
        // Plain clocks.
        if (payload | drain) & pending == pending {
            let mut left = u32::MAX;
            for i in bits(pending) {
                let lane = &lanes[i];
                left = left.min(if lane.plain_next(drain >> i & 1 != 0) { lane.symbols } else { 0 });
            }
            let burst = (left.saturating_sub(1) as usize).min((data.len() - pos) / FEED);
            if M::STEADY && burst > 0 {
                const { assert!(PER == 1 || !M::STEADY) };
                let mut masks = Masks { needs, full, slots, pending, drain };
                let ahead = |lanes: &[Lane<M>]| lanes.iter().map(|lane| u64::from(lane.symbols)).sum::<u64>();
                let (data, before) = (&data[pos..], ahead(lanes));
                let fed = match n {
                    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec"))]
                    // SAFETY: the processor has what it is compiled for, as asked at the start.
                    12 if vectors => unsafe { super::vector::steady::<12, _>(lanes.first_chunk_mut().expect("12 lanes"), &mut masks, data, records, burst) },
                    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec"))]
                    // SAFETY: as above.
                    16 if vectors => unsafe { super::vector::steady::<16, _>(lanes.first_chunk_mut().expect("16 lanes"), &mut masks, data, records, burst) },
                    12 => steady::<12, _>(lanes.first_chunk_mut().expect("12 lanes"), &mut masks, data, records, burst),
                    16 => steady::<16, _>(lanes.first_chunk_mut().expect("16 lanes"), &mut masks, data, records, burst),
                    _ => return None,
                };
                pos += fed;
                (needs, full, slots) = (masks.needs, masks.full, masks.slots);
                // A damaged stream can hold a lane at `L` with bytes left, and then the others.
                idle = if fed != 0 || ahead(lanes) != before { 0 } else { idle + 1 };
                if idle > 64 {
                    return None;
                }
                for i in bits(pending & payload) {
                    lanes[i].latched = needs >> i & 1 == 0;
                }
                continue;
            }
            if burst > 0 {
                let mut stop = false;
                for _ in 0..burst {
                    let blocked = full & slots;
                    let mut asking = needs & !blocked;
                    let window = &data[pos..pos + FEED];
                    let mut fed = 0;
                    while asking != 0 && fed < FEED {
                        let i = asking.trailing_zeros() as usize;
                        asking &= asking - 1;
                        lanes[i].latch = window[fed];
                        fed += 1;
                    }
                    pos += fed;
                    let stalled = blocked | asking;
                    let run = pending & !stalled;
                    let handed = full & run;
                    slots |= handed;
                    needs &= stalled;
                    full &= stalled;
                    for i in bits(run) {
                        let lane = &mut lanes[i];
                        let x = if lane.x < L {
                            lane.bytes -= 1;
                            needs |= 1 << i;
                            lane.x << 8 | u32::from(lane.latch)
                        } else {
                            lane.x
                        };
                        if x > L {
                            lane.symbol::<PER>(x, stride, records);
                            full |= 1 << i;
                        } else {
                            lane.x = x;
                        }
                        stop |= !lane.plain_next(drain >> i & 1 != 0);
                    }
                    if slots & pending == pending {
                        slots = 0;
                    }
                    idle = if fed != 0 || handed != 0 { 0 } else { idle + 1 };
                    if idle > 64 {
                        return None;
                    }
                    if stop {
                        break;
                    }
                }
                for i in bits(pending & payload) {
                    lanes[i].latched = needs >> i & 1 == 0;
                }
                continue;
            }
        }

        // Any clock.
        let (from, states) = (pos, (payload, drain, pending));
        let blocked = full & slots;
        let mut asking = needs & !blocked;
        let end = (pos + FEED).min(data.len());
        while asking != 0 && pos < end {
            let i = asking.trailing_zeros() as usize;
            asking &= asking - 1;
            lanes[i].latch = data[pos];
            lanes[i].latched = true;
            pos += 1;
        }
        let stalled = blocked | asking;
        let handed = full & !stalled;
        slots |= handed;
        needs &= stalled;
        full &= stalled;
        let mut headers = false;
        for i in bits(pending & !stalled) {
            let (lane, bit) = (&mut lanes[i], 1u32 << i);
            match lane.at {
                At::Payload | At::Drain => {
                    let take = lane.at == At::Payload && lane.x < L && lane.bytes > 0 && lane.latched;
                    let x = if take {
                        lane.latched = false;
                        lane.bytes -= 1;
                        lane.x << 8 | u32::from(lane.latch)
                    } else {
                        lane.x
                    };
                    lane.x = x;
                    if x > L && lane.symbols != 0 {
                        lane.symbol::<PER>(x, stride, records);
                        full |= bit;
                    }
                    let ends = if lane.at == At::Payload { lane.bytes == 0 } else { x <= L };
                    if ends {
                        if lane.at == At::Drain && lane.reset && !legal_end(x) {
                            return None;
                        }
                        payload &= !bit;
                        drain &= !bit;
                        if lane.symbols == 0 {
                            lane.done = true;
                        } else if lane.at == At::Payload && x != L {
                            lane.at = At::Drain;
                            drain |= bit;
                        } else {
                            lane.at = At::Header;
                            if lane.reset {
                                lane.x = 0;
                            }
                        }
                    }
                }
                _ if lane.latched => {
                    lane.latched = false;
                    headers = true;
                    let b = lane.latch;
                    match lane.at {
                        At::Header => {
                            // The top two bits shrink the alphabet; every width is 3 or more.
                            lane.model = (lane.width - (b >> 6)) * 16 + (b & 15);
                            lane.reset = b & 0x10 != 0;
                            lane.long = b & 0x20 != 0;
                            lane.at = At::Length;
                        }
                        At::Length => {
                            lane.table = model(lane.model);
                            (lane.bytes, lane.at) = if lane.long { (b.into(), At::LengthHigh) } else { (u32::from(b) + 1, At::Payload) };
                        }
                        _ => {
                            lane.bytes = (u32::from(b) << 8 | lane.bytes) + 257;
                            lane.at = At::Payload;
                        }
                    }
                    if lane.at == At::Payload {
                        payload |= bit;
                    }
                }
                _ => {}
            }
            if lane.done && full & bit == 0 {
                pending &= !bit;
            }
            needs |= u32::from(lane.asks()) << i;
        }
        if pending == 0 {
            return lanes.iter().all(|lane| legal_end(lane.x)).then_some(());
        }
        if slots & pending == pending {
            slots = 0;
        }
        let moved = pos != from || handed != 0 || headers || states != (payload, drain, pending);
        idle = if moved { 0 } else { idle + 1 };
        if idle > 64 {
            return None;
        }
    }
}

/// The sets of lanes [`decode`] keeps, for the loops below.
pub(super) struct Masks {
    pub(super) needs: u32,
    pub(super) full: u32,
    pub(super) slots: u32,
    pub(super) pending: u32,
    pub(super) drain: u32,
}

/// Up to `clocks` plain clocks over 12 or 16 lanes, none finished, every one of
/// which has a symbol left after them. The bytes read.
///
/// What the loop in [`decode`] does, with as little as it takes in each lane's
/// step. Whether a lane reads a byte is as good as a coin's toss, so it is a
/// choice of two values and no branch; that a symbol comes of the step is all
/// but certain (99 in 100), so it is one. The symbols left are told at the end
/// by where the next one goes.
#[inline(never)]
fn steady<const N: usize, M: Model>(lanes: &mut [Lane<M>; N], m: &mut Masks, data: &[u8], records: &mut [u8], clocks: usize) -> usize {
    const { assert!(N <= MAX_LANES) };
    let mut x = [0u32; MAX_LANES];
    let mut latch = [0u32; MAX_LANES];
    let mut bytes = [0u32; MAX_LANES];
    let mut floor = [0u32; MAX_LANES];
    let mut out = [0usize; MAX_LANES];
    let mut tables = [lanes[0].table; MAX_LANES];
    for (i, lane) in lanes.iter().enumerate() {
        (x[i], latch[i], bytes[i], out[i], tables[i]) = (lane.x, lane.latch.into(), lane.bytes, lane.out, lane.table);
        // With its last byte to come, or none, a lane's next clock is no plain one once its state is below this.
        floor[i] = L + (m.drain >> i & 1);
    }
    let mut pos = 0;
    let (mut needs, mut full, mut slots) = (m.needs, m.full, m.slots);
    for _ in 0..clocks {
        let blocked = full & slots;
        let mut asking = needs & !blocked;
        let window: &[u8; FEED] = data[pos..].first_chunk().expect("checked by the caller");
        let mut fed = 0;
        while asking != 0 && fed < FEED {
            latch[asking.trailing_zeros() as usize % MAX_LANES] = window[fed].into();
            asking &= asking - 1;
            fed += 1;
        }
        pos += fed;
        let stalled = blocked | asking;
        let mut run = m.pending & !stalled;
        slots |= full & run;
        needs &= stalled;
        full = full & stalled | run;
        let mut stop = false;
        while run != 0 {
            let i = run.trailing_zeros() as usize % MAX_LANES;
            let bit = run & run.wrapping_neg();
            run ^= bit;
            let had = x[i];
            let reads = had < L;
            let state = select_unpredictable(reads, had << 8 | latch[i], had);
            needs |= select_unpredictable(reads, bit, 0);
            bytes[i] -= u32::from(reads);
            if state > L {
                let (symbol, of, past) = tables[i].look(state & 0xffff);
                records[out[i]] = symbol;
                out[i] += N;
                x[i] = of.wrapping_mul(state >> 16).wrapping_add(past);
            } else {
                x[i] = state;
                full ^= bit;
            }
            stop |= (bytes[i] < 2) & (x[i] < floor[i]);
        }
        if slots & m.pending == m.pending {
            slots = 0;
        }
        if stop {
            break;
        }
    }
    (m.needs, m.full, m.slots) = (needs, full, slots);
    for (i, lane) in lanes.iter_mut().enumerate() {
        lane.symbols -= ((out[i] - lane.out) / N) as u32;
        (lane.x, lane.latch, lane.bytes, lane.out) = (x[i], latch[i] as u8, bytes[i], out[i]);
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both loops over a lane that a byte brings to exactly `L` with more of
    /// its fragment left, which no packer makes: from there it neither reads
    /// nor decodes, and the others go on until they wait for it.
    #[test]
    fn a_lane_at_the_bound_stays_there() {
        let t = super::super::Tables::builtin().unwrap();
        let data = [0x5a; 256];
        for (held, clocks) in (0..12).flat_map(|held| [1usize, 2, 3, 20].map(|clocks| (held, clocks))) {
            let run = |vectors: bool| {
                let mut lanes: [Lane<Small>; 12] = std::array::from_fn(|i| Lane {
                    x: if i == held { L >> 8 } else { L + 0x123_4567 * (i as u32 + 1) },
                    bytes: 40,
                    symbols: 64,
                    out: i,
                    nth: 0,
                    table: Small::get(&t, 73),
                    latch: 0,
                    latched: true,
                    at: At::Payload,
                    width: 7,
                    model: 73,
                    long: false,
                    reset: true,
                    done: false,
                });
                let mut records = vec![0xee; 12 * 64];
                let mut masks = Masks { needs: 0, full: 0, slots: 0, pending: 0xfff, drain: 0 };
                #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec"))]
                let fed = if vectors {
                    // SAFETY: the caller asked.
                    unsafe { super::super::vector::steady(&mut lanes, &mut masks, &data, &mut records, clocks) }
                } else {
                    steady(&mut lanes, &mut masks, &data, &mut records, clocks)
                };
                #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec")))]
                let fed = {
                    assert!(!vectors);
                    steady(&mut lanes, &mut masks, &data, &mut records, clocks)
                };
                let lane = &lanes[held];
                assert_eq!((lane.x, lane.bytes, lane.symbols, lane.out), (L, 39, 64, held), "lane {held}, {clocks} clocks, vectors: {vectors}");
                assert_eq!(masks.full >> held & 1, 0);
                // The others: one symbol handed over and one waiting at the most.
                let others: Vec<_> = lanes.iter().map(|l| (l.x, l.bytes, l.symbols, l.out)).collect();
                assert!(others.iter().enumerate().all(|(i, l)| i == held || l.2 == 64 - clocks.min(2) as u32), "{others:?}");
                let written: Vec<_> = lanes.iter().enumerate().map(|(i, l)| (i..l.out).step_by(12).map(|at| records[at]).collect::<Vec<_>>()).collect();
                (fed, others, written, masks.needs, masks.full, masks.slots)
            };
            let plain = run(false);
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec"))]
            assert_eq!(run(true), plain, "lane {held}, {clocks} clocks");
            assert!(plain.0 <= 12 * clocks);
        }
    }
}
