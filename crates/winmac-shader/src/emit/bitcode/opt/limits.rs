//! [`LIMITS`](super::LIMITS): comparisons whose answer the operands' largest values give.
//!
//! Every access to group-shared memory is checked against its size, as the console's is: `addr >> 2 < dwords`, a select of
//! the index and one of the result, a branch around a store. Most addresses are a small multiple of the thread's number in
//! its group plus a constant, which cannot reach the end: a group of 16 x 16 threads that keeps 12 bytes for each never
//! passes 3,072. Metal's compiler is not told how large a thread's number can be, so the checks stay in the code it makes.
//!
//! This pass works out, for every 32-bit integer, the largest unsigned value it can have, and gives a comparison with a
//! constant that this settles its answer. The other passes take out what hangs on it. A check that some value could fail
//! stays as it is.
//!
//! The sources: a thread's number (`numthreads`, which the host keeps to), a mask, a shift to the right, a remainder, a
//! narrower integer. Sums, products and shifts to the left are followed as long as they cannot wrap.

use super::super::{Bin, Cast, Module, Op, Term, V, pred};
use super::{map_operands, resolve};

/// Nothing known: every value.
const ALL: u32 = u32::MAX;

/// The host's widest wave (`waveGetLaneIndex` is below).
pub(super) const WIDEST_WAVE: u32 = 128;

impl Module {
    /// Settles what the values' limits settle. Returns whether there was something.
    pub(super) fn settle_limits(&mut self) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let most = self.mosts();
        let mut by: Vec<Option<V>> = vec![None; self.insts.len()];
        let mut any = false;
        for (i, slot) in by.iter_mut().enumerate() {
            let Op::Cmp(p, a, b) = self.insts[i].op else { continue };
            if let Some(holds) = self.settled(p, a, b, &most) {
                *slot = Some(self.bool(holds));
                any = true;
            }
        }
        if !any {
            return false;
        }
        for blk in &mut self.blocks {
            blk.body.retain(|&i| by[i as usize].is_none());
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(&by, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&by, v));
            }
        }
        true
    }

    /// Whether `a p b`, one of them a constant, holds for every value the other can have, or for none.
    fn settled(&self, p: u8, a: V, b: V, most: &[u32]) -> Option<bool> {
        if self.int_bits(self.type_of(a)) != Some(32) {
            return None;
        }
        let k = |v: V| self.int_k(v).map(|(_, k)| k as u32);
        // As `x p k`.
        let (x, k, p) = match (k(a), k(b)) {
            (None, Some(k)) => (a, k, p),
            (Some(k), None) => {
                let p = match p {
                    pred::IULT => pred::IUGT,
                    pred::IULE => pred::IUGE,
                    pred::IUGT => pred::IULT,
                    pred::IUGE => pred::IULE,
                    pred::EQ | pred::NE => p,
                    _ => return None,
                };
                (b, k, p)
            }
            _ => return None,
        };
        let top = self.most(x, most);
        match p {
            pred::IULT if top < k => Some(true),
            pred::IULE if top <= k => Some(true),
            pred::IUGE if top < k => Some(false),
            pred::IUGT if top <= k => Some(false),
            pred::EQ if top < k => Some(false),
            pred::NE if top < k => Some(true),
            _ => None,
        }
    }

    /// The largest value `v` can have, of what is known of the instructions.
    fn most(&self, v: V, most: &[u32]) -> u32 {
        match v {
            V::Inst(i) => most[i as usize],
            _ => self.int_k(v).filter(|k| k.0 <= 32).map_or(ALL, |k| k.1 as u32),
        }
    }

    /// Per instruction: the largest unsigned value it can have ([`ALL`] of what is no integer of up to 32 bits).
    fn mosts(&self) -> Vec<u32> {
        // From nothing up: a value is what was found for it so far, and a loop's join grows until it holds, or to every
        // value where it keeps growing.
        let mut known: Vec<Option<u32>> = vec![None; self.insts.len()];
        let mut grown = vec![0u8; self.insts.len()];
        let order = self.dominator_tree().order;
        loop {
            let mut changed = false;
            for &b in &order {
                let blk = &self.blocks[b];
                for &i in blk.phis.iter().chain(&blk.body) {
                    let Some(mut r) = self.limit(i, &known) else { continue };
                    if let Some(old) = known[i as usize] {
                        if r <= old {
                            continue;
                        }
                        grown[i as usize] += 1;
                        if grown[i as usize] > 3 {
                            r = ALL;
                        }
                    }
                    known[i as usize] = Some(r);
                    changed = true;
                }
            }
            if !changed {
                return known.into_iter().map(|r| r.unwrap_or(ALL)).collect();
            }
        }
    }

    /// The largest value of instruction `i`, of what its operands' are; None while one is not known yet.
    fn limit(&self, i: u32, known: &[Option<u32>]) -> Option<u32> {
        let inst = &self.insts[i as usize];
        let Some(bits) = self.int_bits(inst.ty).filter(|b| *b <= 32) else { return Some(ALL) };
        let whole = if bits == 32 { ALL } else { (1 << bits) - 1 };
        let r = |v: V| -> Option<u32> {
            match v {
                V::Inst(i) => known[i as usize],
                _ => Some(self.int_k(v).filter(|k| k.0 <= 32).map_or(ALL, |k| k.1 as u32)),
            }
        };
        let k = |v: V| self.int_k(v).map(|(_, k)| k as u32);
        let fits = |x: Option<u32>| x.filter(|x| *x <= whole).unwrap_or(whole);
        // Every bit up to the highest one either can have.
        let under = |x: u32| x.checked_add(1).map_or(ALL, |x| x.next_power_of_two() - 1);
        Some(match &inst.op {
            Op::Phi(inc) => inc.iter().filter_map(|(v, _)| r(*v)).max()?,
            Op::Select(_, t, f) => r(*t)?.max(r(*f)?),
            Op::Cast(Cast::ZExt, x) => match self.int_bits(self.type_of(*x)) {
                Some(n) if n < 32 => r(*x)?.min((1 << n) - 1),
                _ => whole,
            },
            Op::Bin(op, a, b) => {
                let (x, y) = (r(*a)?, r(*b)?);
                match op {
                    Bin::And => x.min(y),
                    Bin::Or | Bin::Xor => under(x.max(y)).min(whole),
                    Bin::Add => fits(x.checked_add(y)),
                    Bin::Mul => fits(x.checked_mul(y)),
                    Bin::Shl => fits(k(*b).filter(|s| *s < bits).and_then(|s| x.checked_mul(1 << s))),
                    Bin::LShr => k(*b).filter(|s| *s < bits).map_or(x, |s| x >> s),
                    Bin::AShr if x <= whole >> 1 => k(*b).filter(|s| *s < bits).map_or(x, |s| x >> s),
                    Bin::UDiv => k(*b).filter(|d| *d > 0).map_or(whole, |d| x / d),
                    Bin::URem => k(*b).filter(|d| *d > 0).map_or(whole, |d| x.min(d - 1)),
                    _ => whole,
                }
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.strip_prefix("dx.op.").unwrap_or("");
                match (name, self.threads) {
                    ("threadIdInGroup.i32", Some(t)) => {
                        args.get(1).and_then(|c| k(*c)).and_then(|c| t.get(c as usize)).map_or(whole, |n| n.saturating_sub(1))
                    }
                    ("flattenedThreadIdInGroup.i32", Some(t)) => t.iter().product::<u32>().saturating_sub(1),
                    ("waveGetLaneIndex", _) => WIDEST_WAVE - 1,
                    // UMax, UMin.
                    ("binary.i32", _) if args.len() == 3 => match k(args[0]) {
                        Some(39) => r(args[1])?.max(r(args[2])?),
                        Some(40) => r(args[1])?.min(r(args[2])?),
                        _ => whole,
                    },
                    _ => whole,
                }
            }
            _ => whole,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::Attr;
    use super::super::{ALL as EVERY, LIMITS, NEED, check};
    use super::*;

    /// A program of a 16 x 16 x 1 group: its thread's numbers and what stores a value.
    struct Kit {
        m: Module,
        b: usize,
        id: V,
        flat: V,
        lane: V,
        reads: V,
        writes: V,
    }

    fn kit(threads: Option<[u32; 3]>) -> Kit {
        let mut m = Module::default();
        m.threads = threads;
        let (i32t, void) = (m.int(32), m.void());
        let (one, two) = (m.func_ty(i32t, vec![i32t]), m.func_ty(i32t, vec![i32t, i32t]));
        let id = m.function("dx.op.threadIdInGroup.i32", two, Some(Attr::ReadNone), false);
        let flat = m.function("dx.op.flattenedThreadIdInGroup.i32", one, Some(Attr::ReadNone), false);
        let lane = m.function("dx.op.waveGetLaneIndex", one, Some(Attr::ReadOnly), false);
        let reads = m.function("dx.op.bufferLoad.i32", two, Some(Attr::ReadOnly), false);
        let writes = m.function("dx.op.bufferStore.i32", two, Some(Attr::NoUnwind), false);
        let main = m.func_ty(void, vec![]);
        m.ptr(main);
        m.function("main", main, None, true);
        let b = m.new_block();
        Kit { m, b, id, flat, lane, reads, writes }
    }

    impl Kit {
        fn k(&mut self, n: u32) -> V {
            self.m.i32(n)
        }
        fn id(&mut self, axis: u32) -> V {
            let (op, axis) = (self.k(95), self.k(axis));
            self.m.call(self.b, self.id, vec![op, axis])
        }
        fn flat(&mut self) -> V {
            let op = self.k(96);
            self.m.call(self.b, self.flat, vec![op])
        }
        fn op(&mut self, op: Bin, a: V, k: u32) -> V {
            let k = self.k(k);
            self.m.bin(self.b, op, a, k)
        }
        /// Stores whether `x p k`.
        fn asks(&mut self, p: u8, x: V, k: u32) {
            let k = self.k(k);
            let c = self.m.cmp(self.b, p, x, k);
            self.stores(c);
        }
        fn stores(&mut self, c: V) {
            let i32t = self.m.int(32);
            let (zero, w) = (self.k(0), self.m.cast(self.b, Cast::ZExt, c, i32t));
            self.m.call(self.b, self.writes, vec![zero, w]);
        }
        /// The answers stored after the pass: a constant's, or None where the program still asks.
        fn answers(mut self) -> Vec<Option<u32>> {
            self.m.terminate(self.b, Term::Ret);
            let before: Vec<_> = (0..32).map(|seed| check::run(&self.m, seed, false)).collect();
            self.m.optimise(EVERY | LIMITS);
            for (seed, want) in before.iter().enumerate() {
                assert_eq!(&check::run(&self.m, seed as u64, false), want);
            }
            let Op::Call(..) = self.m.insts[self.m.blocks[0].body[0] as usize].op else { panic!("a call first") };
            (self.m.blocks.iter().flat_map(|b| &b.body))
                .filter_map(|&i| match &self.m.insts[i as usize].op {
                    Op::Call(f, a) if self.m.funcs[*f as usize].name.contains("Store") => Some(self.m.int_k(a[1]).map(|k| k.1 as u32)),
                    _ => None,
                })
                .collect()
        }
    }

    /// 12 bytes for each thread of 256, as the title's luminance reduction keeps them.
    #[test]
    fn an_address_within_the_group_memory_needs_no_check() {
        let mut k = kit(Some([16, 16, 1]));
        let flat = k.flat();
        let at = k.op(Bin::Mul, flat, 12);
        let last = k.op(Bin::Add, at, 8);
        let dword = k.op(Bin::LShr, last, 2);
        k.asks(pred::IULT, dword, 768);
        // One dword less, and the last thread is outside: the check stays.
        k.asks(pred::IULT, dword, 767);
        k.asks(pred::IUGE, dword, 768);
        k.asks(pred::EQ, dword, 768);
        k.asks(pred::NE, dword, 768);
        k.asks(pred::EQ, dword, 767);
        assert_eq!(k.answers(), [Some(1), None, Some(0), Some(0), Some(1), None]);
    }

    #[test]
    fn a_group_of_unknown_size_keeps_its_checks() {
        let mut k = kit(None);
        let flat = k.flat();
        k.asks(pred::IULT, flat, 1024);
        assert_eq!(k.answers(), [None]);
    }

    /// The largest value of each axis, and of the operations followed.
    #[test]
    fn limits_are_the_largest_values() {
        // (the value of an x below 16, its largest)
        type Of = fn(&mut Kit, V) -> V;
        let cases: [(Of, u32); 13] = [
            (|_, x| x, 15),
            (|k, _| k.id(1), 7),
            (|k, _| k.id(2), 0),
            (|k, x| k.op(Bin::And, x, 5), 5),
            (|k, x| k.op(Bin::Or, x, 16), 31),
            (|k, x| k.op(Bin::Xor, x, 3), 15),
            (|k, x| k.op(Bin::Shl, x, 4), 240),
            (|k, x| k.op(Bin::LShr, x, 1), 7),
            (|k, x| k.op(Bin::AShr, x, 1), 7),
            (|k, x| k.op(Bin::UDiv, x, 3), 5),
            (|k, x| k.op(Bin::URem, x, 6), 5),
            (|k, x| k.op(Bin::Mul, x, 7), 105),
            (
                |k, _| {
                    let op = k.k(111);
                    k.m.call(k.b, k.lane, vec![op])
                },
                WIDEST_WAVE - 1,
            ),
        ];
        for (n, (of, most)) in cases.into_iter().enumerate() {
            let mut k = kit(Some([16, 8, 1]));
            let x = k.id(0);
            let y = of(&mut k, x);
            k.asks(pred::IULE, y, most);
            k.asks(pred::IUGT, y, most);
            if most > 0 {
                k.asks(pred::IULT, y, most);
            }
            let want = [Some(1), Some(0), None];
            assert_eq!(k.answers(), want[..if most > 0 { 3 } else { 2 }], "case {n}");
        }
    }

    /// What may wrap, a signed comparison and a value from memory settle nothing.
    #[test]
    fn what_may_wrap_or_is_read_stays_unknown() {
        let mut k = kit(Some([16, 16, 1]));
        let x = k.id(0);
        let less = k.op(Bin::Add, x, u32::MAX);
        k.asks(pred::IULT, less, 0x8000_0000);
        let high = k.op(Bin::Shl, x, 29);
        k.asks(pred::IULT, high, 0xF000_0000);
        let wide = k.op(Bin::Mul, x, 0x2000_0000);
        k.asks(pred::IULT, wide, 0xF000_0000);
        let zero = k.k(0);
        let read = k.m.call(k.b, k.reads, vec![zero, x]);
        k.asks(pred::IULT, read, 1 << 20);
        let signed = k.op(Bin::Sub, x, 8);
        k.asks(pred::SLT, signed, 100);
        assert_eq!(k.answers(), [None; 5]);
    }

    /// A counter that a loop keeps raising is not taken for its first values.
    #[test]
    fn a_loop_that_grows_has_no_limit_and_one_that_wraps_its_index_has() {
        let mut k = kit(Some([16, 16, 1]));
        let i32t = k.m.int(32);
        let start = k.id(0);
        let (head, exit) = (k.m.new_block(), k.m.new_block());
        k.m.terminate(k.b, Term::Br(head));
        let (count, ring) = (k.m.phi(head, i32t), k.m.phi(head, i32t));
        let first = std::mem::replace(&mut k.b, head);
        k.asks(pred::IULT, count, 40);
        k.asks(pred::IULT, ring, 16);
        let next = k.op(Bin::Add, count, 5);
        let turned = k.op(Bin::Add, ring, 3);
        let turned = k.op(Bin::And, turned, 15);
        let end = k.k(60);
        let more = k.m.cmp(head, pred::IULT, next, end);
        k.m.terminate(head, Term::CondBr(more, head, exit));
        k.m.set_phi(count, vec![(start, first), (next, head)]);
        k.m.set_phi(ring, vec![(start, first), (turned, head)]);
        k.b = exit;
        assert_eq!(k.answers(), [None, Some(1)]);
    }

    /// Random programs of the operations followed, asked about at and beside what each value can reach: they store what
    /// they stored. (With an answer one off, a sum taken to stay below its larger operand, or a loop's join left at its
    /// first value, this fails.)
    #[test]
    fn random_programs_give_the_same_answers() {
        let (mut settled, mut kept) = (0, 0);
        for seed in 1..=600u64 {
            let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut pick = move |n: u32| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s >> 24) as u32 % n
            };
            let size = [1 << pick(5), 1 + pick(9), 1 + pick(3)];
            let mut k = kit(Some(size));
            let i32t = k.m.int(32);
            let mut values = vec![k.id(0), k.id(1), k.id(2), k.flat()];
            let steps = |k: &mut Kit, values: &mut Vec<V>, pick: &mut dyn FnMut(u32) -> u32| {
                for _ in 0..2 + pick(6) {
                    let a = values[pick(values.len() as u32) as usize];
                    let other = values[pick(values.len() as u32) as usize];
                    let near = [1, 2, 3, 4, 7, 12, 31, 64, 255][pick(9) as usize];
                    let v = match pick(13) {
                        0 => k.op(Bin::Add, a, near),
                        1 => k.op(Bin::Mul, a, near),
                        2 => k.op(Bin::Shl, a, near % 32),
                        3 => k.op(Bin::LShr, a, near % 32),
                        4 => k.op(Bin::And, a, near),
                        5 => k.op(Bin::Or, a, near),
                        6 => k.op(Bin::URem, a, near),
                        7 => k.op(Bin::UDiv, a, near),
                        8 => k.op(Bin::AShr, a, near % 32),
                        9 => k.m.bin(k.b, [Bin::Add, Bin::Mul, Bin::Or, Bin::Xor, Bin::And, Bin::Sub][pick(6) as usize], a, other),
                        10 => {
                            let c = k.m.cmp(k.b, pred::IULT, a, other);
                            k.m.select(k.b, c, a, other)
                        }
                        11 => k.m.bin(k.b, Bin::Shl, a, other),
                        _ => {
                            let op = k.k(111);
                            k.m.call(k.b, k.lane, vec![op])
                        }
                    };
                    values.push(v);
                    let most = [1, 2, 4, 15, 16, 31, 60, 64, 127, 128, 180, 255, 256, 508, 768, 1020, 1024, 4096][pick(18) as usize];
                    let p = [pred::IULT, pred::IULE, pred::IUGT, pred::IUGE, pred::EQ, pred::NE][pick(6) as usize];
                    k.asks(p, v, most);
                }
            };
            steps(&mut k, &mut values, &mut pick);
            // A loop whose joins carry some of them on.
            let (head, exit) = (k.m.new_block(), k.m.new_block());
            k.m.terminate(k.b, Term::Br(head));
            let entering = [values[pick(values.len() as u32) as usize], values[pick(values.len() as u32) as usize]];
            let (from, zero) = (std::mem::replace(&mut k.b, head), k.k(0));
            let (count, joins) = (k.m.phi(head, i32t), [k.m.phi(head, i32t), k.m.phi(head, i32t)]);
            values.extend(joins);
            steps(&mut k, &mut values, &mut pick);
            let (next, turns) = (k.op(Bin::Add, count, 1), k.k(2 + pick(6)));
            let more = k.m.cmp(head, pred::IULT, next, turns);
            k.m.terminate(head, Term::CondBr(more, head, exit));
            k.m.set_phi(count, vec![(zero, from), (next, head)]);
            for (j, e) in joins.into_iter().zip(entering) {
                let last = values[pick(values.len() as u32) as usize];
                k.m.set_phi(j, vec![(e, from), (last, head)]);
            }
            k.b = exit;
            k.m.terminate(exit, Term::Ret);
            let before: Vec<_> = (0..24).map(|n| check::run(&k.m, n, false)).collect();
            assert!(!before[0].0.iter().any(|e| e.0.starts_with("error")), "seed {seed}: {:?}", before[0]);
            let asked = |m: &Module| {
                (m.blocks.iter().flat_map(|b| &b.body)).filter(|&&i| matches!(m.insts[i as usize].op, Op::Cmp(..))).count()
            };
            let had = asked(&k.m);
            if k.m.settle_limits() {
                settled += had - asked(&k.m);
            }
            kept += asked(&k.m);
            for (n, want) in before.iter().enumerate() {
                assert_eq!(&check::run(&k.m, n as u64, false), want, "seed {seed}, input {n}");
            }
            k.m.optimise(EVERY | NEED | LIMITS);
            for (n, want) in before.iter().enumerate() {
                assert_eq!(&check::run(&k.m, n as u64, false), want, "seed {seed}, input {n}, with the other passes");
            }
            check::ssa(&k.m).unwrap();
        }
        assert!(settled > 1000 && kept > 1000, "{settled} settled, {kept} kept");
    }
}
