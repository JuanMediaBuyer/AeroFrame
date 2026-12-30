//! Inflating a deflate stream (RFC 1951) that lies whole in memory into a buffer that holds all of it, which is how
//! DirectStorage has it. `WINMAC_DSTORAGE_ZLIB=whole` ([`super::dstorage_zlib`]).
//!
//! `zlib-rs` can stop anywhere and go on with the next piece; it pays for that at every symbol and block. Here nothing
//! is resumed: 64 bits are taken at once, up to three literals and a length are read from them, a table entry holds
//! what a symbol means with its extra bits, and a match is copied in words. The layout of the tables and the order of the
//! work follow what Eric Biggers describes for libdeflate; the code is this project's.
//!
//! It answers only for streams it is sure of. Whatever is odd (a code that is not complete, a stream that ends early, a
//! match from before the start) is `None`, and the caller has `zlib-rs` say what it is. The caller checks the Adler-32 too.

const LIT_BITS: u32 = 11;
const DIST_BITS: u32 = 8;
const PRE_BITS: u32 = 7;
/// The most entries a code of 288 symbols, or 32, of up to 15 bits needs with that many bits in its first table (zlib's
/// `enough`).
const LIT_SIZE: usize = 2342;
const DIST_SIZE: usize = 402;

// An entry: bits 0 to 7 how many bits the symbol takes with its extra ones; 8 to 11 how many without; 12 to 15 what it is;
// 16 up the literal, the base of the length or distance, or where a second table begins (then 8 to 11: its bits).
const LITERAL: u32 = 1 << 15;
const END: u32 = 1 << 14;
const SECOND: u32 = 1 << 13;
const BAD: u32 = 1 << 12;
/// An entry that is neither a literal nor a plain length or distance.
const ODD: u32 = END | SECOND | BAD;

/// The most a pass of the fast loop reads and writes: four refills of 8 bytes; three literals, a match and the 32 bytes a
/// copy may write past it.
const IN_ROOM: usize = 40;
const OUT_ROOM: usize = 3 + 258 + 32;

pub(super) struct Tables {
    lit: [u32; LIT_SIZE],
    dist: [u32; DIST_SIZE],
    pre: [u32; 1 << PRE_BITS],
}

impl Tables {
    pub(super) const fn new() -> Self {
        Self { lit: [0; LIT_SIZE], dist: [0; DIST_SIZE], pre: [0; 1 << PRE_BITS] }
    }
}

const fn lit_symbols() -> [u32; 288] {
    let (mut out, mut i) = ([BAD; 288], 0);
    while i < 256 {
        out[i] = LITERAL | (i as u32) << 16;
        i += 1;
    }
    out[256] = END;
    // Lengths 3 to 10 singly, then four codes for each number of extra bits; 258 has a code of its own.
    let (mut base, mut sym) = (3u32, 257usize);
    while sym < 285 {
        let extra = if sym < 265 { 0 } else { (sym as u32 - 261) / 4 };
        out[sym] = base << 16 | extra;
        base += 1 << extra;
        sym += 1;
    }
    out[285] = 258 << 16;
    out
}

const fn dist_symbols() -> [u32; 32] {
    let (mut out, mut base, mut sym) = ([BAD; 32], 1u32, 0usize);
    while sym < 30 {
        let extra = if sym < 4 { 0 } else { sym as u32 / 2 - 1 };
        out[sym] = base << 16 | extra;
        base += 1 << extra;
        sym += 1;
    }
    out
}

const fn pre_symbols() -> [u32; 19] {
    let (mut out, mut i) = ([0; 19], 0);
    while i < 19 {
        out[i] = (i as u32) << 16;
        i += 1;
    }
    out
}

static LIT_SYMBOLS: [u32; 288] = lit_symbols();
static DIST_SYMBOLS: [u32; 32] = dist_symbols();
static PRE_SYMBOLS: [u32; 19] = pre_symbols();

/// Fills `table` (its first `1 << bits` entries, second tables behind them) for the code with these lengths. `None` for a
/// code that is not complete, but for a distance code of one symbol of one bit, which deflate allows (`one`).
fn build(table: &mut [u32], bits: u32, lens: &[u8], symbols: &[u32], one: bool) -> Option<()> {
    let mut count = [0u32; 16];
    for &l in lens {
        count[usize::from(l)] += 1;
    }
    let used = lens.len() as u32 - count[0];
    count[0] = 0;
    let (mut space, mut at) = (0u32, [0u32; 17]);
    for l in 1..16 {
        space += count[l] << (15 - l);
        at[l + 1] = at[l] + count[l];
    }
    if space != 1 << 15 {
        // No symbol at all (only literals), or the one of one bit.
        if !one || used > 1 || used != count[1] {
            return None;
        }
        table[..1 << bits].fill(BAD | 1);
        if let Some(sym) = lens.iter().position(|&l| l == 1) {
            for e in table[..1 << bits].iter_mut().step_by(2) {
                *e = entry(symbols[sym], 1);
            }
        }
        return Some(());
    }
    let mut sorted = [0u16; 288];
    for (sym, &l) in lens.iter().enumerate() {
        if l != 0 {
            let to = &mut at[usize::from(l)];
            sorted[*to as usize] = sym as u16;
            *to += 1;
        }
    }
    let mut next = sorted[..used as usize].iter();
    // The codes in order, bits reversed. The table is filled at the size of the length at hand and doubled for the next.
    let (mut code, mut size) = (0u32, 1usize);
    for len in 1..=bits {
        table.copy_within(..size, size);
        size *= 2;
        for _ in 0..count[len as usize] {
            table[code as usize] = entry(symbols[usize::from(*next.next()?)], len);
            code = after(code, len);
        }
    }
    let (mut from, mut second, mut prefix) = (size, 0u32, u32::MAX);
    for len in bits + 1..16 {
        while count[len as usize] != 0 {
            if code & (size as u32 - 1) != prefix {
                prefix = code & (size as u32 - 1);
                from += if second == 0 { 0 } else { 1 << second };
                // As many bits as the codes left with this beginning need.
                second = len - bits;
                let mut room = count[len as usize];
                while room < 1 << second {
                    second += 1;
                    room = (room << 1) + count[(bits + second) as usize];
                }
                table[prefix as usize] = (from as u32) << 16 | SECOND | second << 8 | bits;
            }
            let e = entry(symbols[usize::from(*next.next()?)], len - bits);
            let mut i = (code >> bits) as usize;
            while i < 1 << second {
                *table.get_mut(from + i)? = e;
                i += 1 << (len - bits);
            }
            count[len as usize] -= 1;
            code = after(code, len);
        }
    }
    Some(())
}

/// `symbol`'s entry (its extra bits in the low byte) for a code of `len` bits.
fn entry(symbol: u32, len: u32) -> u32 {
    symbol + (len << 8 | len)
}

/// The code of `len` bits after `code`, both with their bits reversed; 0 after the last.
fn after(code: u32, len: u32) -> u32 {
    let free = code ^ ((1 << len) - 1);
    if free == 0 {
        return 0;
    }
    let bit = 1 << (31 - free.leading_zeros());
    code & (bit - 1) | bit
}

struct Bits<'a> {
    src: &'a [u8],
    at: usize,
    /// The next bits, lowest first. Above `left` there may be some of what comes next already.
    buf: u64,
    left: u32,
    /// Bytes of zeros put in after the stream's end.
    beyond: usize,
}

impl Bits<'_> {
    /// At least 56 bits.
    #[inline(always)]
    fn refill(&mut self) {
        if let Some(word) = self.src.get(self.at..self.at + 8) {
            self.buf |= u64::from_le_bytes(word.try_into().unwrap()) << self.left;
            self.at += (63 - self.left as usize) >> 3;
            self.left |= 56;
        } else {
            while self.left < 56 {
                match self.src.get(self.at) {
                    Some(&b) => {
                        self.buf |= u64::from(b) << self.left;
                        self.at += 1;
                    }
                    None => self.beyond += 1,
                }
                self.left += 8;
            }
        }
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> u32 {
        let v = self.buf & ((1 << n) - 1);
        self.buf >>= n;
        self.left -= n;
        v as u32
    }

    /// Where the bytes not used yet begin; `None` when some were used that are not there.
    fn unused(&self) -> Option<usize> {
        Some(self.at - (self.left as usize / 8).checked_sub(self.beyond)?)
    }
}

/// Inflates `src` into `out`: the bytes read and written, or `None` for whatever is not a plain whole stream.
pub(super) fn inflate(src: &[u8], out: &mut [u8], t: &mut Tables) -> Option<(usize, usize)> {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("bmi1") && std::is_x86_feature_detected!("bmi2") {
        // SAFETY: the processor has them.
        return unsafe { inflate_bmi(src, out, t) };
    }
    inflate_with(src, out, t)
}

/// Shifts by a register that leave the flags alone (`shrx`) and masks (`bzhi`): one instruction each for Rosetta as well.
///
/// # Safety
/// The processor has BMI1 and BMI2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "bmi1,bmi2")]
unsafe fn inflate_bmi(src: &[u8], out: &mut [u8], t: &mut Tables) -> Option<(usize, usize)> {
    inflate_with(src, out, t)
}

#[inline(always)]
fn inflate_with(src: &[u8], out: &mut [u8], t: &mut Tables) -> Option<(usize, usize)> {
    let mut b = Bits { src, at: 0, buf: 0, left: 0, beyond: 0 };
    let mut to = 0;
    loop {
        b.refill();
        let last = b.take(1);
        match b.take(2) {
            0 => {
                let from = b.unused()?;
                let head = src.get(from..from + 4)?;
                let len = u16::from_le_bytes([head[0], head[1]]);
                if len != !u16::from_le_bytes([head[2], head[3]]) {
                    return None;
                }
                let len = usize::from(len);
                out.get_mut(to..to + len)?.copy_from_slice(src.get(from + 4..from + 4 + len)?);
                to += len;
                b = Bits { src, at: from + 4 + len, buf: 0, left: 0, beyond: 0 };
            }
            1 => {
                let mut lens = [8u8; 288];
                lens[144..256].fill(9);
                lens[256..280].fill(7);
                build(&mut t.lit, LIT_BITS, &lens, &LIT_SYMBOLS, false)?;
                build(&mut t.dist, DIST_BITS, &[5; 32], &DIST_SYMBOLS, false)?;
                to = block(&mut b, out, to, t)?;
            }
            2 => {
                lengths(&mut b, t)?;
                to = block(&mut b, out, to, t)?;
            }
            _ => return None,
        }
        if last == 1 {
            return Some((b.unused()?, to));
        }
    }
}

/// Reads a block's two codes into the tables.
fn lengths(b: &mut Bits<'_>, t: &mut Tables) -> Option<()> {
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
    let (lits, dists, pres) = (b.take(5) as usize + 257, b.take(5) as usize + 1, b.take(4) as usize + 4);
    if lits > 286 || dists > 30 {
        return None;
    }
    let mut pre = [0u8; 19];
    b.refill();
    for (i, &at) in ORDER[..pres].iter().enumerate() {
        if i == 16 {
            b.refill();
        }
        pre[at] = b.take(3) as u8;
    }
    build(&mut t.pre, PRE_BITS, &pre, &PRE_SYMBOLS, false)?;
    let (mut lens, mut n) = ([0u8; 286 + 30], 0);
    while n < lits + dists {
        b.refill();
        let e = t.pre[(b.buf & ((1 << PRE_BITS) - 1)) as usize];
        b.take(e & 0xff);
        let (value, times) = match e >> 16 {
            v @ 0..16 => (v as u8, 1),
            16 => (*lens.get(n.checked_sub(1)?)?, 3 + b.take(2) as usize),
            17 => (0, 3 + b.take(3) as usize),
            _ => (0, 11 + b.take(7) as usize),
        };
        lens[..lits + dists].get_mut(n..n + times)?.fill(value);
        n += times;
    }
    if lens[256] == 0 {
        return None;
    }
    build(&mut t.lit, LIT_BITS, &lens[..lits], &LIT_SYMBOLS, false)?;
    build(&mut t.dist, DIST_BITS, &lens[lits..lits + dists], &DIST_SYMBOLS, true)
}

/// A length's or distance's value: its base and the extra bits, which stand above the code in `bits`.
#[inline(always)]
fn value(e: u32, bits: u64) -> usize {
    (e >> 16) as usize + ((bits & ((1 << (e & 0xff)) - 1)) >> (e >> 8 & 15)) as usize
}

/// The symbols of a block, from `out[to]` on; where they end.
#[inline(always)]
fn block(b: &mut Bits<'_>, out: &mut [u8], mut to: usize, t: &Tables) -> Option<usize> {
    const LIT_MASK: u64 = (1 << LIT_BITS) - 1;
    const DIST_MASK: u64 = (1 << DIST_BITS) - 1;
    // Every index into the tables is a masked one of their first part, or a second table's start and as many bits as `build`
    // made room for, which it checked.
    macro_rules! at {
        ($table:expr, $i:expr) => {{
            let i = $i as usize;
            debug_assert!(i < $table.len());
            // SAFETY: as said above: below `1 << bits`, or inside a second table that `build` filled.
            unsafe { *$table.get_unchecked(i) }
        }};
    }
    let base = out.as_mut_ptr();
    // The loop's own copies: in `b`, which others hold by reference, each step would go through memory.
    let (src, mut at, mut buf, mut left) = (b.src, b.at, b.buf, b.left);
    macro_rules! refill {
        () => {
            // SAFETY: `IN_ROOM` bytes were left at the start of the pass, and its refills take 8 each at most.
            buf |= u64::from_le(unsafe { src.as_ptr().add(at).cast::<u64>().read_unaligned() }) << left;
            at += (63 - left as usize) >> 3;
            left |= 56;
        };
    }
    macro_rules! used {
        ($n:expr) => {
            buf >>= $n & 0xff;
            left -= $n & 0xff;
        };
    }
    let mut done = false;
    if src.len() - at >= IN_ROOM && out.len() - to >= OUT_ROOM {
        refill!();
        let mut e = at!(t.lit, buf & LIT_MASK);
        // At the start of a pass: a refill, and `e` the entry of the bits as they stand.
        while src.len() - at >= IN_ROOM && out.len() - to >= OUT_ROOM {
            // Three literals of up to 11 bits leave 23 of 56, enough for any length with its extra bits (20).
            if e & LITERAL != 0 {
                used!(e);
                // SAFETY: `OUT_ROOM` bytes were left, of which this is the first.
                unsafe { base.add(to).write((e >> 16) as u8) };
                to += 1;
                e = at!(t.lit, buf & LIT_MASK);
                if e & LITERAL != 0 {
                    used!(e);
                    // SAFETY: the second.
                    unsafe { base.add(to).write((e >> 16) as u8) };
                    to += 1;
                    e = at!(t.lit, buf & LIT_MASK);
                    if e & LITERAL != 0 {
                        used!(e);
                        // SAFETY: the third.
                        unsafe { base.add(to).write((e >> 16) as u8) };
                        to += 1;
                        refill!();
                        e = at!(t.lit, buf & LIT_MASK);
                        continue;
                    }
                }
            }
            if e & ODD != 0 {
                if e & SECOND != 0 {
                    used!(LIT_BITS);
                    e = at!(t.lit, u64::from(e >> 16) + (buf & ((1 << (e >> 8 & 15)) - 1)));
                }
                if e & (LITERAL | END | BAD) != 0 {
                    used!(e);
                    if e & LITERAL != 0 {
                        // SAFETY: the third at most.
                        unsafe { base.add(to).write((e >> 16) as u8) };
                        to += 1;
                        refill!();
                        e = at!(t.lit, buf & LIT_MASK);
                        continue;
                    }
                    if e & END == 0 {
                        return None;
                    }
                    done = true;
                    break;
                }
            }
            let len = value(e, buf);
            used!(e);
            // A distance takes up to 28.
            if left < 28 {
                refill!();
            }
            e = at!(t.dist, buf & DIST_MASK);
            if e & ODD != 0 {
                if e & SECOND == 0 {
                    return None;
                }
                used!(DIST_BITS);
                e = at!(t.dist, u64::from(e >> 16) + (buf & ((1 << (e >> 8 & 15)) - 1)));
                if e & ODD != 0 {
                    return None;
                }
            }
            let back = value(e, buf);
            used!(e);
            if back > to {
                return None;
            }
            // The next entry is on its way while this one's bytes are copied.
            refill!();
            e = at!(t.lit, buf & LIT_MASK);
            // SAFETY: `back` bytes and more lie before `to`; the match and 32 bytes more lie in `out` (`OUT_ROOM`).
            unsafe { copy(base.add(to), back, len) };
            to += len;
        }
    }
    (b.at, b.buf, b.left) = (at, buf, left);
    if done {
        return Some(to);
    }
    // The last bytes, one symbol at a time, each looked at.
    loop {
        b.refill();
        let mut e = t.lit[(b.buf & LIT_MASK) as usize];
        if e & SECOND != 0 {
            b.take(LIT_BITS);
            e = t.lit[(e >> 16) as usize + (b.buf & ((1 << (e >> 8 & 15)) - 1)) as usize];
        }
        let bits = b.buf;
        b.take(e & 0xff);
        if b.beyond * 8 > b.left as usize {
            return None;
        }
        if e & LITERAL != 0 {
            *out.get_mut(to)? = (e >> 16) as u8;
            to += 1;
            continue;
        }
        if e & (END | BAD) != 0 {
            return (e & END != 0).then_some(to);
        }
        let len = value(e, bits);
        b.refill();
        let mut e = t.dist[(b.buf & DIST_MASK) as usize];
        if e & SECOND != 0 {
            b.take(DIST_BITS);
            e = t.dist[(e >> 16) as usize + (b.buf & ((1 << (e >> 8 & 15)) - 1)) as usize];
        }
        if e & ODD != 0 {
            return None;
        }
        let back = value(e, b.buf);
        b.take(e & 0xff);
        if back > to || len > out.len() - to {
            return None;
        }
        for i in to..to + len {
            out[i] = out[i - back];
        }
        to += len;
    }
}

/// Copies `len` bytes to `to` from `back` before it, each once those before it are there.
///
/// # Safety
/// `back` bytes before `to` and `len + 32` from it on are one buffer's.
#[inline(always)]
unsafe fn copy(to: *mut u8, back: usize, len: usize) {
    // SAFETY: the caller's; every step reads what is there already and writes up to 32 bytes past `len` at most.
    unsafe {
        let (mut to, end) = (to, to.add(len));
        let mut from = to.cast_const().sub(back);
        if back >= 16 {
            // Most matches end within these two: one branch, mostly the same way, instead of one by the length.
            to.cast::<[u8; 16]>().write_unaligned(from.cast::<[u8; 16]>().read_unaligned());
            to.add(16).cast::<[u8; 16]>().write_unaligned(from.add(16).cast::<[u8; 16]>().read_unaligned());
            if len <= 32 {
                return;
            }
            (to, from) = (to.add(32), from.add(32));
            loop {
                to.cast::<[u8; 16]>().write_unaligned(from.cast::<[u8; 16]>().read_unaligned());
                (to, from) = (to.add(16), from.add(16));
                if to >= end {
                    return;
                }
            }
        }
        if back == 1 {
            std::ptr::write_bytes(to, *from, len);
            return;
        }
        // Of each 8 bytes the first `back` are right.
        let step = back.min(8);
        loop {
            to.cast::<u64>().write_unaligned(from.cast::<u64>().read_unaligned());
            (to, from) = (to.add(step), from.add(step));
            if to >= end {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(seed: u32) -> impl FnMut() -> u32 {
        let mut x = seed | 1;
        move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        }
    }

    /// Data of many kinds: text-like, repeats at every short distance, noise, zeros, long matches.
    fn plain(kind: u32, len: usize) -> Vec<u8> {
        let mut r = random(kind * 7919 + len as u32);
        let mut v: Vec<u8> = Vec::with_capacity(len + 300);
        while v.len() < len {
            let n = r();
            match if kind < 6 { kind } else { n >> 28 & 7 } {
                0 => v.push((n % 7) as u8),
                1 => v.extend_from_slice(&n.to_le_bytes()),
                2 => v.push(b"etaoin shrdlu"[((n & 0xffff) * (n >> 16) >> 16) as usize % 13]),
                3 => v.push(0),
                4 => v.push((n.leading_zeros() * 9) as u8),
                _ => {
                    let back = (1 + n as usize % 40_000).min(v.len());
                    let back = if n & 1 << 30 != 0 { back.min(1 + (n as usize >> 8) % 20) } else { back };
                    if back == 0 {
                        v.push(n as u8);
                    }
                    for _ in 0..if back == 0 { 0 } else { 3 + (n as usize >> 16) % 400 } {
                        v.push(v[v.len() - back]);
                    }
                }
            }
        }
        v.truncate(len);
        v
    }

    #[test]
    fn the_same_bytes_as_were_packed() {
        let mut t = Box::new(Tables::new());
        for kind in 0..9 {
            for len in [0, 1, 2, 3, 7, 258, 292, 293, 294, 330, 1000, 40_000, 300_001] {
                let plain = plain(kind, len);
                for level in [0, 1, 6, 9] {
                    let packed = miniz_oxide::deflate::compress_to_vec(&plain, level);
                    // Room to spare, and none.
                    for more in [0, 1, 500] {
                        let mut out = vec![0xaa; len + more];
                        let got = inflate(&packed, &mut out, &mut t);
                        assert_eq!(got, Some((packed.len(), len)), "kind {kind}, {len} bytes, level {level}, {more} more");
                        assert!(out[..len] == plain[..]);
                    }
                    // What follows the stream is not its own.
                    let mut longer = packed.clone();
                    longer.extend_from_slice(&[0xff; 64]);
                    let mut out = vec![0; len];
                    assert_eq!(inflate(&longer, &mut out, &mut t), Some((packed.len(), len)));
                    if len > 0 {
                        assert_eq!(inflate(&packed, &mut out[..len - 1], &mut t), None, "no room");
                    }
                    for cut in [1, 2, packed.len() / 2, packed.len()] {
                        assert_eq!(inflate(&packed[..packed.len() - cut.min(packed.len())], &mut vec![0; len + 400], &mut t), None, "cut {cut}");
                    }
                }
            }
        }
    }

    /// Damaged streams: never a read or write outside, and wherever it answers, `zlib-rs` gives the same.
    #[test]
    fn a_damaged_stream_is_answered_as_zlib_does_or_not_at_all() {
        let mut t = Box::new(Tables::new());
        let mut zlib = zlib_rs::Inflate::new(false, 15);
        let mut r = random(99);
        let (mut answered, rounds) = (0, if cfg!(debug_assertions) { 3_000 } else { 60_000 });
        for n in 0..rounds {
            let len = 1 + r() as usize % 3000;
            let mut packed = miniz_oxide::deflate::compress_to_vec(&plain(n % 9, len), [1, 6, 9][n as usize % 3]);
            for _ in 0..1 + r() % 3 {
                // Mostly the codes' lengths, at the front.
                let at = if r() & 1 == 0 { r() as usize % packed.len().min(60) } else { r() as usize % packed.len() };
                packed[at] ^= 1 << (r() % 8);
            }
            // A guard on both sides of the output.
            let mut out = vec![0x5a; 64 + 4000 + 64];
            let got = inflate(&packed, &mut out[64..4064], &mut t);
            assert!(out[..64].iter().chain(&out[4064..]).all(|&b| b == 0x5a));
            if let Some((read, wrote)) = got {
                answered += 1;
                let mut other = vec![0; 4000];
                zlib.reset(false);
                assert_eq!(zlib.decompress(&packed, &mut other, zlib_rs::InflateFlush::Finish), Ok(zlib_rs::Status::StreamEnd), "round {n}");
                assert_eq!((zlib.total_in() as usize, zlib.total_out() as usize), (read, wrote), "round {n}");
                assert!(other[..wrote] == out[64..64 + wrote], "round {n}");
            }
        }
        assert!(answered > rounds / 50, "{answered} of {rounds}");
    }

    /// Codes of up to 15 bits, and the distance code of one symbol.
    #[test]
    fn long_codes_and_a_single_distance() {
        let mut t = Box::new(Tables::new());
        // Each byte half as often as the one before: codes as long as they may be.
        let mut skewed: Vec<u8> = (0..18u32).flat_map(|n| std::iter::repeat_n(n as u8, 1 << (17 - n))).collect();
        let mut r = random(5);
        for i in (1..skewed.len()).rev() {
            skewed.swap(i, r() as usize % (i + 1));
        }
        for plain in [skewed, vec![7; 100_000], [vec![1, 2, 3], vec![1; 5000]].concat()] {
            for level in [1, 9] {
                let packed = miniz_oxide::deflate::compress_to_vec(&plain, level);
                let mut out = vec![0; plain.len()];
                assert_eq!(inflate(&packed, &mut out, &mut t), Some((packed.len(), plain.len())));
                assert!(out == plain);
            }
        }
        let mut lens = [0u8; 32];
        assert_eq!(build(&mut t.dist, DIST_BITS, &lens, &DIST_SYMBOLS, true), Some(()));
        lens[4] = 1;
        assert_eq!(build(&mut t.dist, DIST_BITS, &lens, &DIST_SYMBOLS, true), Some(()));
        assert_eq!((t.dist[0] >> 16, t.dist[1] & BAD), (5, BAD));
        lens[4] = 2;
        assert_eq!(build(&mut t.dist, DIST_BITS, &lens, &DIST_SYMBOLS, true), None);
        lens[5..8].fill(1);
        assert_eq!(build(&mut t.dist, DIST_BITS, &lens, &DIST_SYMBOLS, true), None);
    }
}
