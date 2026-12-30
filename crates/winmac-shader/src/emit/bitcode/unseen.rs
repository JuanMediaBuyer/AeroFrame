//! [`super::opt::UNSEEN`]: leaves out what the lowering does for the sign of
//! a zero and for denormals, where nothing the shader does can tell.
//!
//! The console orders -0 below +0 in a minimum, reads and writes denormals as
//! zeros, and multiplies by zero to +0 whatever the other factor is. The
//! lowering puts each of these right behind the host's operation: a
//! comparison and a select, several instructions for one of the console's.
//! Most results go into sums, products and comparisons, where the two zeros
//! (and a denormal) give the same.
//!
//! *Seen*: walking from the instructions with an effect to what they read, a
//! value's zero sign is seen ([`SIGN`]) or not, and whether a denormal stands
//! for a zero ([`TINY`]). Stores, outputs and integer arithmetic see both; a
//! quotient sees its divisor's sign; a comparison sees neither; a sum passes
//! on what is seen of it. A fix-up whose only work is not seen is taken as
//! the value it fixes, in the same walk: what it alone would have seen stays
//! unseen. (Optimistic; what is seen only grows, so a fix-up needed after all
//! is put back before the walk ends.)
//!
//! *Ranges*: what a value can be at most and at least, whether it can be a
//! NaN and whether it can be -0: `0 x` of a finite `x` is a zero without
//! help, and of two values that are never -0 there are no zeros to order.
//!
//! This rests on what an Apple GPU does, measured on an M5 for every operation
//! named in [`Seen::operand`] (`tools/metal/msc-probes/tiny.m`): arithmetic,
//! comparisons, conversions and sampling read a denormal as the zero of its
//! sign and give none; minimum, maximum, select, negation and magnitude hand
//! one on. Metal does not promise it, so the pass is not in
//! [`super::opt::ALL`]. The shader stores, samples and branches on the same bits with it.

use super::*;

/// Something reads the value at all.
const LIVE: u8 = 1;
/// The sign of a zero (or of a denormal, which is read as one) shows.
const SIGN: u8 = 2;
/// Whether it is a denormal or the zero of its sign shows.
const TINY: u8 = 4;
const BITS: u8 = SIGN | TINY;

const MINUS: u32 = 0x8000_0000;
const EXP: u32 = 0x7F80_0000;
/// The smallest normal number.
const NORMAL: u32 = 0x0080_0000;

/// What a float can be. Denormals count as zeros of their sign.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Range {
    lo: f32,
    hi: f32,
    nan: bool,
    /// Can be -0 (or a negative denormal).
    minus: bool,
}

const ANY: Range = Range { lo: f32::NEG_INFINITY, hi: f32::INFINITY, nan: true, minus: true };

impl Range {
    /// `lo..=hi` worked out in f64, made wide enough for the f32 rounding.
    fn new(lo: f64, hi: f64, nan: bool, minus: bool) -> Range {
        if lo.is_nan() || hi.is_nan() {
            return ANY;
        }
        let wide = |x: f64, up: bool| {
            let mut r = x as f32;
            if x.abs() < f64::from(f32::from_bits(NORMAL)) {
                return if up { if x > 0.0 { f32::from_bits(NORMAL) } else { 0.0 } } else if x < 0.0 { -f32::from_bits(NORMAL) } else { 0.0 };
            }
            // Past the largest number it may still round to that.
            if r.is_infinite() && x.is_finite() && (r > 0.0) != up {
                return if up { f32::MIN } else { f32::MAX };
            }
            // One step outward, exact or not: the host's product and sum may be a step off the nearest.
            if r.is_finite() && x != 0.0 {
                let bits = r.to_bits();
                let away = (r > 0.0) == up;
                r = f32::from_bits(if away { bits + 1 } else { bits - 1 });
            }
            r
        };
        Range { lo: wide(lo, false), hi: wide(hi, true), nan, minus }
    }

    fn constant(bits: u32) -> Range {
        let x = f32::from_bits(bits);
        if x.is_nan() {
            return ANY;
        }
        if bits & EXP == 0 {
            return Range { lo: 0.0, hi: 0.0, nan: false, minus: bits & MINUS != 0 };
        }
        Range { lo: x, hi: x, nan: false, minus: false }
    }

    fn join(self, b: Range) -> Range {
        Range { lo: self.lo.min(b.lo), hi: self.hi.max(b.hi), nan: self.nan | b.nan, minus: self.minus | b.minus }
    }

    fn zero(self) -> bool {
        self.lo <= 0.0 && self.hi >= 0.0
    }

    fn finite(self) -> bool {
        !self.nan && !self.infinite()
    }

    fn infinite(self) -> bool {
        self.lo == f32::NEG_INFINITY || self.hi == f32::INFINITY
    }

    /// Never a negative number nor -0 (a NaN perhaps).
    fn plus(self) -> bool {
        self.lo >= 0.0 && !self.minus
    }

    fn mul(self, b: Range) -> Range {
        let at = |x: f32, y: f32| if x == 0.0 || y == 0.0 { 0.0 } else { f64::from(x) * f64::from(y) };
        let c = [at(self.lo, b.lo), at(self.lo, b.hi), at(self.hi, b.lo), at(self.hi, b.hi)];
        let nan = self.nan || b.nan || (self.zero() && b.infinite()) || (b.zero() && self.infinite());
        let (lo, hi) = (c.iter().copied().fold(f64::INFINITY, f64::min), c.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        Range::new(lo, hi, nan, !(self.plus() && b.plus()))
    }

    fn add(self, b: Range) -> Range {
        let nan = self.nan
            || b.nan
            || (self.hi == f32::INFINITY && b.lo == f32::NEG_INFINITY)
            || (self.lo == f32::NEG_INFINITY && b.hi == f32::INFINITY);
        let end = |x: f32, y: f32, d: f64| if x.is_infinite() && y.is_infinite() && x != y { d } else { f64::from(x) + f64::from(y) };
        // Of two numbers never negative the sum is -0 only of two -0; else it may be a negative denormal flushed.
        let minus = if self.lo >= 0.0 && b.lo >= 0.0 { self.minus && b.minus } else { true };
        Range::new(end(self.lo, b.lo, f64::NEG_INFINITY), end(self.hi, b.hi, f64::INFINITY), nan, minus)
    }

    fn neg(self) -> Range {
        Range { lo: -self.hi, hi: -self.lo, nan: self.nan, minus: true }
    }

    fn abs(self) -> Range {
        let hi = self.hi.max(-self.lo);
        let lo = if self.zero() { 0.0 } else { self.lo.abs().min(self.hi.abs()) };
        Range { lo, hi, nan: self.nan, minus: false }
    }

    /// The host's minimum (`max`: maximum): of a NaN and a number, the number.
    fn least(self, b: Range, max: bool) -> Range {
        let (mut lo, mut hi) = if max { (self.lo.max(b.lo), self.hi.max(b.hi)) } else { (self.lo.min(b.lo), self.hi.min(b.hi)) };
        for (x, y) in [(self, b), (b, self)] {
            if x.nan {
                lo = lo.min(y.lo);
                hi = hi.max(y.hi);
            }
        }
        Range { lo, hi, nan: self.nan && b.nan, minus: self.minus || b.minus }
    }
}

/// A select that only puts a zero's sign or a denormal right.
#[derive(Debug, Clone, Copy)]
enum FixUp {
    /// `x` with a denormal as the zero of its sign.
    Flush { x: V },
    /// The host's minimum or maximum `m` of `a` and `b`, two zeros ordered.
    Zeros { m: V, a: V, b: V },
    /// `m = a * b`, or +0 where a factor tested is a zero: `a`'s test, `b`'s.
    Product { m: V, a: V, b: V, test_a: Option<V>, test_b: Option<V> },
    /// `x` where it is at least the smallest normal number, else +0.
    Above { x: V },
    /// `x` where it is a zero, else `m`, which is one there too.
    Same { x: V, m: V },
}

/// What stands for a fix-up at the end.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Taken {
    Kept,
    /// The value it fixes.
    Plain(V),
    /// A product with only this test left.
    OneTest(V),
}

struct Seen<'a> {
    m: &'a Module,
    ranges: Vec<Range>,
    fix: Map<u32, FixUp>,
}

impl Module {
    fn def(&self, v: V) -> Option<&Op> {
        match v {
            V::Inst(i) => Some(&self.insts[i as usize].op),
            _ => None,
        }
    }

    fn is_f32(&self, v: V) -> bool {
        matches!(self.types[self.type_of(v).0 as usize], TypeDef::Float)
    }

    fn i32_k(&self, v: V) -> Option<u32> {
        self.int_k(v).filter(|k| k.0 == 32).map(|k| k.1 as u32)
    }

    /// A `dx.op` arithmetic call: its opcode and its operands.
    fn dx(&self, op: &'_ Op) -> Option<(&str, u32, Vec<V>)> {
        let Op::Call(f, args) = op else { return None };
        let name = self.funcs[*f as usize].name.strip_prefix("dx.op.")?;
        Some((name, self.i32_k(*args.first()?)?, args[1..].to_vec()))
    }

    /// `v` without the bit casts between i32 and f32 around it.
    fn bits_of(&self, mut v: V) -> V {
        while let Some(Op::Cast(Cast::Bitcast, x)) = self.def(v) {
            v = *x;
        }
        v
    }

    /// The bits of an f32 or i32 constant.
    fn word(&self, v: V) -> Option<u32> {
        self.i32_k(v).or_else(|| if self.is_f32(v) { self.float_k(v) } else { None })
    }

    /// `x & k`'s `x` and `k`.
    fn masked(&self, v: V) -> Option<(V, u32)> {
        let Some(Op::Bin(Bin::And, a, b)) = self.def(self.bits_of(v)) else { return None };
        match (self.i32_k(*a), self.i32_k(*b)) {
            (_, Some(k)) => Some((self.bits_of(*a), k)),
            (Some(k), _) => Some((self.bits_of(*b), k)),
            _ => None,
        }
    }

    /// `|x|`'s `x`.
    fn magnitude(&self, v: V) -> Option<V> {
        match self.dx(self.def(v)?)? {
            ("unary.f32", 6, a) => Some(self.bits_of(a[0])),
            _ => None,
        }
    }

    /// The value whose being a zero or a denormal `c` tests.
    fn tests_tiny(&self, c: V) -> Option<V> {
        match self.def(c)? {
            Op::Cmp(pred::EQ, x, k) if self.i32_k(*k) == Some(0) => match self.masked(*x)? {
                (x, EXP) => Some(x),
                _ => None,
            },
            Op::Cmp(pred::OLT, x, k) if self.word(*k) == Some(NORMAL) => self.magnitude(*x),
            _ => None,
        }
    }

    /// Whether a handle's texture is a cube, or not known to be none.
    pub(super) fn of_cube(&self, handle: V) -> bool {
        let kind = || {
            let Op::Call(f, args) = self.def(handle)? else { return None };
            let V::Const(k) = *args.get(2)? else { return None };
            let Const::Aggregate(parts) = &self.consts[k as usize].1 else { return None };
            let named = self.funcs[*f as usize].name.starts_with("dx.op.annotateHandle");
            self.i32_k(V::Const(*parts.first()?)).filter(|_| named).map(|k| k & 0xFF)
        };
        // DXIL's `ResourceKind`: 1 to 4 and 6 to 8 are the flat ones, the volume and their arrays.
        !matches!(kind(), Some(1..=4 | 6..=8))
    }

    /// The host's f32 minimum or maximum.
    fn min_max(&self, v: V) -> Option<(V, V)> {
        match self.dx(self.def(self.bits_of(v))?)? {
            ("binary.f32", 35 | 36, a) => Some((a[0], a[1])),
            _ => None,
        }
    }

    /// Whether the `x` of `v` is a zero (of a sign that says nothing) or a
    /// denormal wherever `x` is a zero.
    fn vanishes(&self, v: V, x: V, depth: u32) -> bool {
        let v = self.bits_of(v);
        if v == x || self.word(v).is_some_and(|k| k & EXP == 0) {
            return true;
        }
        if depth == 0 {
            return false;
        }
        let Some(op) = self.def(v) else { return false };
        match op {
            Op::Select(_, t, f) => self.vanishes(*t, x, depth - 1) && self.vanishes(*f, x, depth - 1),
            Op::Bin(Bin::Sub | Bin::Add, a, b) if self.is_f32(v) => self.vanishes(*a, x, depth - 1) && self.vanishes(*b, x, depth - 1),
            Op::Bin(Bin::Mul, a, b) if self.is_f32(v) => {
                let finite = |k: V| self.float_k(k).is_some_and(|k| k & EXP != EXP);
                (finite(*b) && self.vanishes(*a, x, depth - 1)) || (finite(*a) && self.vanishes(*b, x, depth - 1))
            }
            // Magnitude, sine, roundings.
            _ => matches!(self.dx(op), Some(("unary.f32", 6 | 13 | 26..=29, a)) if self.vanishes(a[0], x, depth - 1)),
        }
    }

    fn fix_up(&self, op: &Op) -> Option<FixUp> {
        let Op::Select(c, t, f) = op else { return None };
        // The kinds below are of 32-bit values, as floats or as their bits.
        if !(self.is_f32(*f) || self.int_bits(self.type_of(*f)) == Some(32)) {
            return None;
        }
        let (alt, main) = (self.bits_of(*t), self.bits_of(*f));
        if let Some(x) = self.tests_tiny(*c)
            && x == main
            && self.masked(alt) == Some((x, MINUS))
        {
            return Some(FixUp::Flush { x: *f });
        }
        if let Some((a, b)) = self.min_max(*f)
            && let Some(Op::Bin(Bin::And | Bin::Or, p, q)) = self.def(alt)
            && self.pair(*p, *q, a, b)
            && self.tests_zeros(*c, a, b)
        {
            return Some(FixUp::Zeros { m: *f, a, b });
        }
        if self.word(alt) == Some(0)
            && let Some(Op::Bin(Bin::Mul, a, b)) = self.def(main)
            && self.is_f32(main)
        {
            let (xa, xb) = (self.bits_of(*a), self.bits_of(*b));
            let tests: Vec<(V, V)> = match self.def(*c) {
                Some(Op::Bin(Bin::Or, p, q)) => [*p, *q].iter().filter_map(|&p| Some((p, self.tests_tiny(p)?))).collect(),
                _ => self.tests_tiny(*c).map(|x| (*c, x)).into_iter().collect(),
            };
            let of = |x: V| tests.iter().find(|t| t.1 == x).map(|t| t.0);
            // Every test must be of a factor.
            if !tests.is_empty() && tests.iter().all(|t| t.1 == xa || t.1 == xb) && matches!(self.def(*c), Some(Op::Bin(..))) == (tests.len() == 2) {
                return Some(FixUp::Product { m: *f, a: *a, b: *b, test_a: of(xa), test_b: of(xb) });
            }
        }
        if let Some(Op::Cmp(pred::OGE, x, k)) = self.def(*c)
            && self.word(*k) == Some(NORMAL)
            && self.word(main) == Some(0)
            && self.bits_of(*x) == alt
        {
            return Some(FixUp::Above { x: *t });
        }
        // `x == 0 ? x : m`, by a float compare or on the bits without the sign.
        let zero_of = match self.def(*c) {
            Some(Op::Cmp(pred::OEQ, x, k)) if self.word(*k).is_some_and(|k| k << 1 == 0) => Some(self.bits_of(*x)),
            Some(Op::Cmp(pred::EQ, x, k)) if self.i32_k(*k) == Some(0) => self.masked(*x).filter(|m| m.1 == !MINUS).map(|m| m.0),
            _ => None,
        };
        if let Some(x) = zero_of
            && alt == x
            && self.vanishes(main, x, 8)
        {
            return Some(FixUp::Same { x: *t, m: *f });
        }
        None
    }

    /// Whether `p` and `q` are the bits of `a` and `b`, either way round.
    fn pair(&self, p: V, q: V, a: V, b: V) -> bool {
        let same = |x: V, y: V| self.bits_of(x) == self.bits_of(y) || (self.word(x).is_some() && self.word(x) == self.word(y));
        (same(p, a) && same(q, b)) || (same(p, b) && same(q, a))
    }

    /// Whether `c` holds only where both `a` and `b` are zeros or denormals.
    fn tests_zeros(&self, c: V, a: V, b: V) -> bool {
        match self.def(c) {
            Some(Op::Cmp(pred::OLT, x, k)) if self.word(*k) == Some(NORMAL) => match self.def(*x) {
                Some(Op::Bin(Bin::Add, p, q)) => matches!((self.magnitude(*p), self.magnitude(*q)), (Some(p), Some(q)) if self.pair(p, q, a, b)),
                _ => false,
            },
            Some(Op::Cmp(pred::EQ, x, k)) if self.i32_k(*k) == Some(0) => match self.def(*x) {
                Some(Op::Bin(Bin::And, p, k)) if self.i32_k(*k) == Some(!MINUS) => {
                    matches!(self.def(*p), Some(Op::Bin(Bin::Or, p, q)) if self.pair(*p, *q, a, b))
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// The pass. Returns whether a fix-up was left out.
    pub(super) fn drop_unseen(&mut self) -> bool {
        let reached = self.reached();
        let mut fix: Map<u32, FixUp> = Map::default();
        for (_, blk) in self.blocks.iter().enumerate().filter(|b| reached[b.0]) {
            for &i in &blk.body {
                if let Some(f) = self.fix_up(&self.insts[i as usize].op) {
                    fix.insert(i, f);
                }
            }
        }
        if fix.is_empty() {
            return false;
        }
        let ranges = self.ranges(&reached, &fix);
        let seen = Seen { m: self, ranges, fix };
        let taken = seen.walk(&reached);
        if taken.is_empty() {
            return false;
        }
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        for &(i, t) in &taken {
            match t {
                Taken::Plain(v) => repl[i as usize] = Some(v),
                Taken::OneTest(c) => {
                    if let Op::Select(cond, ..) = &mut self.insts[i as usize].op {
                        *cond = c;
                    }
                }
                Taken::Kept => {}
            }
        }
        let (blocks, insts) = (&mut self.blocks, &mut self.insts);
        for blk in blocks {
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(opt::resolve(&repl, c), t, f));
            }
            for &i in blk.phis.iter().chain(&blk.body) {
                opt::map_operands(&mut insts[i as usize].op, |v| opt::resolve(&repl, v));
            }
            blk.body.retain(|&i| repl[i as usize].is_none());
        }
        true
    }

    /// Per instruction, what its value can be as an f32 (an i32's bits taken
    /// as one).
    fn ranges(&self, reached: &[bool], fix: &Map<u32, FixUp>) -> Vec<Range> {
        let mut known: Vec<Option<Range>> = vec![None; self.insts.len()];
        let mut grown = vec![0u8; self.insts.len()];
        let order = self.dominator_tree().order;
        loop {
            let mut changed = false;
            for &b in order.iter().filter(|b| reached[**b]) {
                let blk = &self.blocks[b];
                for &i in blk.phis.iter().chain(&blk.body) {
                    let Some(mut r) = self.range(i, &known, fix) else { continue };
                    if let Some(old) = known[i as usize] {
                        let all = old.join(r);
                        if all == old {
                            continue;
                        }
                        // A value that keeps growing (a loop's) grows without end.
                        grown[i as usize] += 1;
                        r = if grown[i as usize] > 3 { ANY } else { all };
                    }
                    known[i as usize] = Some(r);
                    changed = true;
                }
            }
            if !changed {
                return known.into_iter().map(|r| r.unwrap_or(ANY)).collect();
            }
        }
    }

    /// What instruction `i` can be, of what its operands can; None while an
    /// operand is not known yet (behind a loop's join).
    fn range(&self, i: u32, known: &[Option<Range>], fix: &Map<u32, FixUp>) -> Option<Range> {
        let r = |v: V| -> Option<Range> {
            match v {
                V::Inst(i) => known[i as usize],
                _ => Some(self.word(v).map_or(ANY, Range::constant)),
            }
        };
        let inst = &self.insts[i as usize];
        let float = matches!(self.types[inst.ty.0 as usize], TypeDef::Float);
        if !float && self.int_bits(inst.ty) != Some(32) {
            return Some(ANY);
        }
        match fix.get(&i) {
            Some(FixUp::Product { a, b, .. }) => {
                let (a, b) = (r(*a)?, r(*b)?);
                let mut p = a.mul(b);
                // The product of a zero is +0: no NaN of it, and no -0 but of a small negative product.
                p.nan = a.nan || b.nan;
                p.lo = p.lo.min(0.0);
                p.hi = p.hi.max(0.0);
                p.minus = p.lo < 0.0;
                return Some(p);
            }
            Some(FixUp::Above { x }) => {
                let x = r(*x)?;
                return Some(Range { lo: 0.0, hi: x.hi.max(0.0), nan: false, minus: false });
            }
            _ => {}
        }
        Some(match &inst.op {
            Op::Phi(inc) => {
                let mut all: Option<Range> = None;
                for (v, _) in inc {
                    if let Some(x) = r(*v) {
                        all = Some(all.map_or(x, |a| a.join(x)));
                    }
                }
                all?
            }
            Op::Select(_, t, f) => r(*t)?.join(r(*f)?),
            Op::Cast(Cast::Bitcast, x) => r(*x)?,
            Op::Cast(Cast::UiToFp, x) => {
                let bits = self.int_bits(self.type_of(*x)).unwrap_or(64);
                Range::new(0.0, 2f64.powi(bits as i32), false, false)
            }
            Op::Cast(Cast::SiToFp, x) => {
                let end = 2f64.powi(self.int_bits(self.type_of(*x)).unwrap_or(64) as i32 - 1);
                Range::new(-end, end, false, false)
            }
            Op::Bin(Bin::And, ..) if !float => match self.masked(V::Inst(i)) {
                Some((x, k)) if k == !MINUS => r(x)?.abs(),
                Some((_, MINUS)) => Range { lo: 0.0, hi: 0.0, nan: false, minus: true },
                _ => ANY,
            },
            Op::Bin(op, a, b) if float => {
                let (x, y) = (r(*a)?, r(*b)?);
                match op {
                    Bin::Add => x.add(y),
                    Bin::Sub if self.float_k(*a) == Some(MINUS) => y.neg(),
                    Bin::Sub => x.add(y.neg()),
                    Bin::Mul if a == b => {
                        let mut s = x.abs().mul(x.abs());
                        s.nan = x.nan;
                        s
                    }
                    Bin::Mul => x.mul(y),
                    _ => ANY,
                }
            }
            op => match self.dx(op) {
                Some(("binary.f32", o @ (35 | 36), a)) => r(a[0])?.least(r(a[1])?, o == 35),
                Some(("tertiary.f32", 46, a)) => r(a[0])?.mul(r(a[1])?).add(r(a[2])?),
                Some(("unary.f32", o, a)) => {
                    let x = r(a[0])?;
                    match o {
                        6 => x.abs(),
                        7 => Range {
                            lo: if x.nan { 0.0 } else { x.lo.clamp(0.0, 1.0) },
                            hi: x.hi.clamp(0.0, 1.0),
                            nan: false,
                            minus: false,
                        },
                        12 | 13 => Range { lo: -1.001, hi: 1.001, nan: x.nan || x.infinite(), minus: true },
                        21 => Range { lo: 0.0, hi: f32::INFINITY, nan: x.nan, minus: false },
                        24 => {
                            let top = f64::from(x.hi.max(0.0)).sqrt();
                            Range { nan: x.nan || x.lo < 0.0, minus: x.minus || x.lo < 0.0, ..Range::new(0.0, top * 1.000001, false, false) }
                        }
                        26..=29 => Range {
                            lo: x.lo.floor(),
                            hi: x.hi.ceil(),
                            nan: x.nan,
                            minus: !x.plus(),
                        },
                        _ => ANY,
                    }
                }
                _ => ANY,
            },
        })
    }
}

impl Seen<'_> {
    fn range(&self, v: V) -> Range {
        match v {
            V::Inst(i) => self.ranges[i as usize],
            _ => self.m.word(v).map_or(ANY, Range::constant),
        }
    }

    /// What stands for the fix-up `f` where `seen` of its result shows.
    fn taken(&self, f: FixUp, seen: u8) -> Taken {
        let (sign, tiny) = (seen & SIGN != 0, seen & TINY != 0);
        match f {
            FixUp::Flush { x } if !tiny => Taken::Plain(x),
            FixUp::Zeros { m, a, b } if !tiny && (!sign || !(self.range(a).minus || self.range(b).minus)) => Taken::Plain(m),
            FixUp::Above { x } if !tiny => {
                let r = self.range(x);
                if r.lo >= 0.0 && !r.nan && (!sign || !r.minus) { Taken::Plain(x) } else { Taken::Kept }
            }
            FixUp::Same { m, .. } if !tiny && !sign => Taken::Plain(m),
            // The host's product flushes, but the driver may take `x * 1` as `x`.
            FixUp::Product { m, a, b, test_a, test_b } if !tiny => {
                let (ra, rb) = (self.range(a), self.range(b));
                if sign && !(ra.plus() && rb.plus()) {
                    return Taken::Kept;
                }
                // A zero times the other, a number: a zero without help.
                let (need_a, need_b) = (ra.zero() && !rb.finite(), rb.zero() && !ra.finite());
                match (test_a.filter(|_| need_a), test_b.filter(|_| need_b)) {
                    (None, None) => Taken::Plain(m),
                    (Some(c), None) if test_b.is_some() && test_a != test_b => Taken::OneTest(c),
                    (None, Some(c)) if test_a.is_some() && test_a != test_b => Taken::OneTest(c),
                    _ => Taken::Kept,
                }
            }
            _ => Taken::Kept,
        }
    }

    fn walk(&self, reached: &[bool]) -> Vec<(u32, Taken)> {
        let m = self.m;
        let effects = m.effects();
        let mut seen = vec![0u8; m.insts.len()];
        let mut work: Vec<u32> = Vec::new();
        for (_, blk) in m.blocks.iter().enumerate().filter(|b| reached[b.0]) {
            for &i in &blk.body {
                if m.has_effect(&effects, i) {
                    seen[i as usize] = LIVE | BITS;
                    work.push(i);
                }
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = blk.term
                && seen[c as usize] == 0
            {
                seen[c as usize] = LIVE | BITS;
                work.push(c);
            }
        }
        while let Some(i) = work.pop() {
            let s = seen[i as usize];
            self.operands(i, s, &mut |v, s| {
                if let V::Inst(v) = v {
                    let new = seen[v as usize] | s | LIVE;
                    if new != seen[v as usize] {
                        seen[v as usize] = new;
                        work.push(v);
                    }
                }
            });
        }
        let mut out: Vec<(u32, Taken)> = self
            .fix
            .iter()
            .filter(|(i, _)| seen[**i as usize] != 0)
            .map(|(i, f)| (*i, self.taken(*f, seen[*i as usize])))
            .filter(|x| x.1 != Taken::Kept)
            .collect();
        out.sort_by_key(|x| x.0);
        out
    }

    /// Tells `f` every value instruction `i` reads and what shows of it,
    /// where `s` of `i`'s result shows.
    fn operands(&self, i: u32, s: u8, f: &mut impl FnMut(V, u8)) {
        let m = self.m;
        let sign = s & SIGN;
        let inst = &m.insts[i as usize];
        if let Some(&fix) = self.fix.get(&i) {
            match (self.taken(fix, s), fix) {
                (Taken::Plain(v), _) => return f(v, s & BITS),
                (Taken::OneTest(c), FixUp::Product { m, .. }) => {
                    f(c, 0);
                    return f(m, s & BITS);
                }
                // Kept: the result does not hang on what it puts right. What it is made of is live.
                (_, FixUp::Flush { x }) => {
                    for_each_operand(&inst.op, |v| f(v, 0));
                    return f(x, sign);
                }
                (_, FixUp::Zeros { a, b, .. }) => {
                    for_each_operand(&inst.op, |v| f(v, 0));
                    f(a, s & BITS);
                    return f(b, s & BITS);
                }
                (_, FixUp::Product { a, b, test_a, test_b, .. }) => {
                    for_each_operand(&inst.op, |v| f(v, 0));
                    // A factor not tested gives its zero's sign to the product.
                    f(a, if test_a.is_some() { 0 } else { sign });
                    return f(b, if test_b.is_some() { 0 } else { sign });
                }
                (_, FixUp::Above { .. }) => return for_each_operand(&inst.op, |v| f(v, 0)),
                (_, FixUp::Same { x, m }) => {
                    for_each_operand(&inst.op, |v| f(v, 0));
                    f(x, s & BITS);
                    return f(m, s & BITS);
                }
            }
        }
        let ty = &m.types[inst.ty.0 as usize];
        let float = matches!(ty, TypeDef::Float);
        match &inst.op {
            Op::Select(c, t, e) => {
                f(*c, BITS);
                f(*t, s & BITS);
                f(*e, s & BITS);
            }
            Op::Phi(inc) => inc.iter().for_each(|x| f(x.0, s & BITS)),
            Op::Cast(Cast::Bitcast, x) => f(*x, s & BITS),
            Op::Cast(Cast::FpToUi | Cast::FpToSi, x) if m.is_f32(*x) => f(*x, 0),
            Op::Cmp(0..=15, a, b) if m.is_f32(*a) => {
                f(*a, 0);
                f(*b, 0);
            }
            Op::Bin(op, a, b) if float => {
                // The driver takes `x * 1` and `x + 0` as `x`, which hands a denormal on; whether an operand is such a
                // constant may only come out later.
                let through = s & TINY;
                match op {
                    Bin::Add | Bin::Sub | Bin::Mul => {
                        // Beside a number that is no zero a zero's sign does not show in a sum.
                        let part = |k: V| if *op != Bin::Mul && !self.range(k).zero() { 0 } else { sign };
                        f(*a, part(*b) | through);
                        f(*b, part(*a) | through);
                    }
                    _ => {
                        f(*a, sign | through);
                        f(*b, SIGN);
                    }
                }
            }
            Op::Bin(Bin::And, a, b) if m.int_bits(inst.ty) == Some(32) => match (m.i32_k(*a), m.i32_k(*b)) {
                (None, Some(k)) | (Some(k), None) => {
                    let mut p = if k & MINUS != 0 { sign } else { 0 };
                    if k & (NORMAL - 1) != 0 {
                        p |= s & TINY;
                    }
                    f(*a, p);
                    f(*b, p);
                }
                _ => {
                    f(*a, BITS);
                    f(*b, BITS);
                }
            },
            Op::Bin(Bin::Xor, a, b) if m.i32_k(*b) == Some(MINUS) || m.i32_k(*a) == Some(MINUS) => {
                f(*a, s & BITS);
                f(*b, s & BITS);
            }
            Op::Bin(Bin::Or, a, b) if m.i32_k(*b) == Some(MINUS) || m.i32_k(*a) == Some(MINUS) => {
                f(*a, s & TINY);
                f(*b, s & TINY);
            }
            op => match m.dx(op) {
                Some((name, o, a)) => {
                    let opcode = |f: &mut dyn FnMut(V, u8)| {
                        if let Op::Call(_, args) = op {
                            f(args[0], 0);
                        }
                    };
                    opcode(f);
                    let shows = Self::shown(m, name, o, &a, s);
                    for (k, v) in a.iter().enumerate() {
                        f(*v, if m.is_f32(*v) { shows.as_ref().map_or(BITS, |x| x[k]) } else { BITS });
                    }
                }
                None => for_each_operand(op, |v| f(v, BITS)),
            },
        }
    }

    /// What shows of each f32 operand of a `dx.op` call of which `s` shows;
    /// None: everything.
    fn shown(m: &Module, name: &str, op: u32, a: &[V], s: u8) -> Option<Vec<u8>> {
        let sign = s & SIGN;
        let all = |x: u8| Some(vec![x; a.len()]);
        match (name, op) {
            // Magnitude.
            ("unary.f32", 6) => all(s & TINY),
            // Saturate (+0 for all that is not above it), cosine, exponential, logarithm.
            ("unary.f32", 7 | 12 | 21 | 23) => all(0),
            // Square root, roundings.
            ("unary.f32", 24 | 26..=29) => all(sign),
            ("unary.f32", 25) => all(SIGN),
            ("unary.f32", 13 | 22) => all(s & BITS),
            // Is it a NaN, an infinity, a number?
            ("isSpecialFloat.f32", 8..=10) => all(0),
            ("binary.f32", 35 | 36) => all(s & BITS),
            ("tertiary.f32", 46) => all(s & BITS),
            ("dot2.f32" | "dot3.f32" | "dot4.f32", _) => all(s & BITS),
            _ if name.starts_with("sample") || name.starts_with("textureGather") || name == "calculateLOD.f32" => {
                // Of a cube the major axis is chosen by the coordinates' signs.
                all(if m.of_cube(a[0]) { BITS } else { 0 })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::opt::{ALL, UNSEEN};
    use super::super::*;

    /// One block: `x` and `y` with the denormals they may be put right, and `made` of them stored.
    fn stored(made: impl Fn(&mut Module, usize, V, V) -> V, passes: u32) -> usize {
        let mut m = Module::default();
        let (f32t, i32t, void) = (m.float(), m.int(32), m.void());
        let load_ty = m.func_ty(f32t, vec![i32t]);
        m.ptr(load_ty);
        let load = m.function("dx.op.loadInput.f32", load_ty, Some(Attr::ReadNone), false);
        let store_ty = m.func_ty(void, vec![f32t]);
        m.ptr(store_ty);
        let store = m.function("dx.op.bufferStore.f32", store_ty, Some(Attr::NoUnwind), false);
        let main_ty = m.func_ty(void, vec![]);
        m.ptr(main_ty);
        m.function("main", main_ty, None, true);
        let b = m.new_block();
        let (one, two) = (m.i32(1), m.i32(2));
        let x = m.call(b, load, vec![one]);
        let y = m.call(b, load, vec![two]);
        let (x, y) = (flushed(&mut m, b, x), flushed(&mut m, b, y));
        let r = made(&mut m, b, x, y);
        m.call(b, store, vec![r]);
        m.terminate(b, Term::Ret);
        m.optimise(passes);
        m.write();
        m.blocks[b].body.len()
    }

    /// `x`, a denormal as the zero of its sign: five instructions and two casts.
    fn flushed(m: &mut Module, b: usize, x: V) -> V {
        let (i32t, f32t) = (m.int(32), m.float());
        let bits = m.cast(b, Cast::Bitcast, x, i32t);
        let (exponent, sign, zero) = (m.i32(0x7f80_0000), m.i32(0x8000_0000), m.i32(0));
        let e = m.bin(b, Bin::And, bits, exponent);
        let tiny = m.cmp(b, pred::EQ, e, zero);
        let s = m.bin(b, Bin::And, bits, sign);
        let r = m.select(b, tiny, s, bits);
        m.cast(b, Cast::Bitcast, r, f32t)
    }

    /// The instructions with and without the pass.
    fn lengths(made: impl Fn(&mut Module, usize, V, V) -> V) -> (usize, usize) {
        (stored(&made, ALL), stored(&made, ALL | UNSEEN))
    }

    /// 1 or 2 as `x < y`.
    fn less(m: &mut Module, b: usize, x: V, y: V) -> V {
        let c = m.cmp(b, pred::OLT, x, y);
        let (one, two) = (m.f32(1.0f32.to_bits()), m.f32(2.0f32.to_bits()));
        m.select(b, c, one, two)
    }

    #[test]
    fn a_flush_only_comparisons_read_is_left_out() {
        // Two loads, the comparison, the choice and the store are left of it.
        let (before, after) = lengths(less);
        assert!(before > 12, "{before}");
        assert_eq!(after, 5);
        // Through a sum and a product too.
        let (_, after) = lengths(|m, b, x, y| {
            let sum = m.bin(b, Bin::Add, x, y);
            let product = m.bin(b, Bin::Mul, sum, y);
            less(m, b, product, x)
        });
        assert_eq!(after, 7);
    }

    #[test]
    fn a_flush_that_shows_stays() {
        // The value itself is stored.
        let (before, after) = lengths(|_, _, x, _| x);
        assert_eq!(before, after);
        // One of them, chosen by a comparison: both may be what is stored.
        let (before, after) = lengths(|m, b, x, y| {
            let c = m.cmp(b, pred::OLT, x, y);
            m.select(b, c, x, y)
        });
        assert_eq!(before, after);
        // A driver takes `x * y` as `x` where it finds `y` to be 1, and that hands a denormal on to the store.
        let (before, after) = lengths(|m, b, x, y| m.bin(b, Bin::Mul, x, y));
        assert_eq!(before, after);
    }

    #[test]
    fn nothing_is_left_out_unless_it_is_named() {
        assert_eq!(ALL & UNSEEN, 0);
        let sum = |m: &mut Module, b: usize, x: V, y: V| m.bin(b, Bin::Add, x, y);
        assert_eq!(stored(sum, ALL), stored(sum, 0));
    }
}
