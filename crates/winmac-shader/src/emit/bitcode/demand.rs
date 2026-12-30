//! [`DEMAND`](super::opt::DEMAND): a lane's choice between two values is left out where the lanes that would take the
//! other one never look at the result.
//!
//! The lowering writes a vector instruction as `select(exec, new, old)`, since a lane that is off keeps its register.
//! Of a chain of such instructions only the last value is stored, mostly under the same `exec`: what the lanes that are
//! off keep in between is computed and carried along for nothing. Going backwards from the uses, each value gets the
//! condition under which any lane reads it; a select whose condition follows from that is its taken value.
//!
//! Exact: a value may differ only in lanes where nothing with an effect, no join, no branch, no memory address and no
//! operation that looks at other lanes depends on it. Those operations read their operands in every lane as far as this
//! pass knows. Among them are the derivatives, which DXIL files under the plain `unary` functions: the neighbour a
//! derivative reads may be one that is off. A division is another, since by zero it has no result.
//!
//! The idea and the first form of it are Florida Driving Sim's (`elim_guarded_selects`,
//! `crates/fds-shader/src/emit/bitcode/opt/vgpr.rs`, GPL-3.0-or-later,
//! https://codeberg.org/RobinWithoutBatman/florida-driving-sim). There the derivatives are told apart where a call's
//! effect is asked for; here [`Effect::Pure`] holds them, so this pass does it.

use super::opt::{Effect, map_operands, resolve};
use super::{Bin, Const, Module, Op, Term, V, for_each_operand};

/// In which lanes a value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Read {
    Never,
    /// Where this condition is this.
    When(V, bool),
    Always,
}

/// How many `and`s deep a condition is followed.
const DEEP: u32 = 4;

impl Module {
    /// Whether `strong` can only be true where `weak` is.
    fn follows(&self, strong: V, weak: V, deep: u32) -> bool {
        if strong == weak {
            return true;
        }
        let V::Inst(i) = strong else { return false };
        match self.insts[i as usize].op {
            Op::Bin(Bin::And, a, b) if deep > 0 => self.follows(a, weak, deep - 1) || self.follows(b, weak, deep - 1),
            _ => false,
        }
    }

    /// Read in the lanes of either.
    fn either(&self, a: Read, b: Read) -> Read {
        match (a, b) {
            (Read::Never, x) | (x, Read::Never) => x,
            (Read::When(c, p), Read::When(d, q)) if c == d && p == q => a,
            (Read::When(c, true), Read::When(d, true)) if self.follows(c, d, DEEP) => b,
            (Read::When(c, true), Read::When(d, true)) if self.follows(d, c, DEEP) => a,
            _ => Read::Always,
        }
    }

    /// Read in the lanes of `read` where also `c` is `p`: the narrower of the two where one follows from the other,
    /// else the new one (more lanes than there are, never fewer).
    fn within(&self, read: Read, c: V, p: bool) -> Read {
        match read {
            Read::Never => Read::Never,
            Read::When(d, q) if d == c && q != p => Read::Never,
            Read::When(d, true) if p && self.follows(d, c, DEEP) => read,
            _ => Read::When(c, p),
        }
    }

    /// Whether `op` gives each lane a result made of that lane's operands alone, whatever they are.
    fn lane_by_lane(&self, effects: &[Effect], op: &Op) -> bool {
        match op {
            Op::Bin(bin, ..) => !matches!(bin, Bin::UDiv | Bin::SDiv | Bin::URem),
            Op::Cast(..) | Op::Extract(..) | Op::Cmp(..) | Op::Gep(..) => true,
            Op::Call(f, args) if effects[*f as usize] == Effect::Pure => {
                let name = &self.funcs[*f as usize].name;
                let Some(kind) = name.strip_prefix("dx.op.").and_then(|n| n.split('.').next()) else { return false };
                match kind {
                    // Derivatives, coarse and fine, are 83 to 86; a number that cannot be read is taken for one.
                    "unary" => matches!(args.first(), Some(&V::Const(c))
                        if matches!(self.consts[c as usize].1, Const::Int(n) if !(83..=86).contains(&n))),
                    "unaryBits" | "binary" | "tertiary" | "quaternary" | "dot2" | "dot3" | "dot4" | "isSpecialFloat"
                    | "legacyF16ToF32" | "legacyF32ToF16" | "makeDouble" | "splitDouble" => true,
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Takes the selects that no reading lane needs out. True if there were any.
    pub(super) fn drop_unread_choices(&mut self) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let effects = self.effects();
        let order = self.dominator_tree().order;
        let mut read = vec![Read::Never; self.insts.len()];
        let always = |read: &mut [Read], v: V| {
            if let V::Inst(k) = v {
                read[k as usize] = Read::Always;
            }
        };
        // A join may hand its value to an earlier block: those first.
        for &b in &order {
            for &p in &self.blocks[b].phis {
                for_each_operand(&self.insts[p as usize].op, |v| always(&mut read, v));
            }
        }
        for &b in order.iter().rev() {
            if let Some(Term::CondBr(c, ..)) = self.blocks[b].term {
                always(&mut read, c);
            }
            for &i in self.blocks[b].body.iter().rev() {
                let mine = read[i as usize];
                let op = &self.insts[i as usize].op;
                let division = matches!(op, Op::Bin(Bin::UDiv | Bin::SDiv | Bin::URem, ..));
                if mine == Read::Never && !division && !self.has_effect(&effects, i) {
                    continue;
                }
                let add = |read: &mut [Read], v: V, r: Read| {
                    if let V::Inst(k) = v {
                        read[k as usize] = self.either(read[k as usize], r);
                    }
                };
                match *op {
                    Op::Select(c, t, f) => {
                        add(&mut read, c, mine);
                        add(&mut read, t, self.within(mine, c, true));
                        add(&mut read, f, self.within(mine, c, false));
                    }
                    _ if self.lane_by_lane(&effects, op) => for_each_operand(op, |v| add(&mut read, v, mine)),
                    // An effect, memory, other lanes, a division.
                    _ => for_each_operand(op, |v| always(&mut read, v)),
                }
            }
        }

        let mut instead: Vec<Option<V>> = vec![None; self.insts.len()];
        let mut found = false;
        for &b in &order {
            for &i in &self.blocks[b].body {
                let Op::Select(g, t, f) = self.insts[i as usize].op else { continue };
                instead[i as usize] = match read[i as usize] {
                    Read::When(c, true) if self.follows(c, g, DEEP) => Some(t),
                    Read::When(c, false) if c == g => Some(f),
                    _ => continue,
                };
                found = true;
            }
        }
        if !found {
            return false;
        }
        for blk in &mut self.blocks {
            blk.body.retain(|&i| instead[i as usize].is_none());
            if let Some(Term::CondBr(c, ..)) = &mut blk.term {
                *c = resolve(&instead, *c);
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&instead, v));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Attr, Cast, Ty, pred};
    use super::*;

    struct Made {
        m: Module,
        b: usize,
        exec: V,
        /// Two values of the lane.
        x: V,
        y: V,
        store: V,
        unary: V,
        wave: V,
        float: Ty,
        int: Ty,
    }

    fn made() -> Made {
        let mut m = Module::default();
        let (int, float, void) = (m.int(32), m.float(), m.void());
        let two = m.func_ty(int, vec![int, int]);
        let one = m.func_ty(float, vec![int, float]);
        let input = m.function("dx.op.loadInput.i32", two, Some(Attr::ReadNone), false);
        let store = m.function("dx.op.bufferStore.i32", two, Some(Attr::NoUnwind), false);
        let wave = m.function("dx.op.waveReadLaneFirst.i32", two, Some(Attr::NoUnwind), false);
        let unary = m.function("dx.op.unary.f32", one, Some(Attr::ReadNone), false);
        let main = m.func_ty(void, vec![]);
        m.function("main", main, None, true);
        let b = m.new_block();
        let n: Vec<V> = (0..3).map(|i| m.i32(i)).collect();
        let [x, y, z] = [0, 1, 2].map(|i| m.call(b, input, vec![n[0], n[i]]));
        let exec = m.cmp(b, pred::IUGT, z, n[1]);
        Made { m, b, exec, x, y, store, unary, wave, float, int }
    }

    impl Made {
        fn keep(&mut self, new: V, old: V) -> V {
            self.m.select(self.b, self.exec, new, old)
        }
        fn put(&mut self, v: V) {
            let at = self.m.i32(9);
            self.m.call(self.b, self.store, vec![at, v]);
            self.m.terminate(self.b, Term::Ret);
        }
        fn selects(&self) -> usize {
            self.m.blocks[self.b].body.iter().filter(|&&i| matches!(self.m.insts[i as usize].op, Op::Select(..))).count()
        }
        /// The selects left when the last of `f`'s chain is kept under the same condition and stored.
        fn left(mut self, f: impl Fn(&mut Made, V) -> V) -> usize {
            let first = self.keep(self.y, self.x);
            let last = f(&mut self, first);
            let last = self.keep(last, self.x);
            self.put(last);
            self.m.drop_unread_choices();
            self.selects()
        }
    }

    #[test]
    fn a_register_kept_only_for_a_later_one_under_the_same_condition_is_not_kept() {
        assert_eq!(made().left(|k, v| k.m.bin(k.b, Bin::Add, v, k.y)), 1);
        // Through a float, a narrower condition's select and a plain unary (a square root, 24).
        assert_eq!(
            made().left(|k, v| {
                let f = k.m.cast(k.b, Cast::Bitcast, v, k.float);
                let op = k.m.i32(24);
                let r = k.m.call(k.b, k.unary, vec![op, f]);
                k.m.cast(k.b, Cast::Bitcast, r, k.int)
            }),
            1
        );
        // The value the lanes that are off keep, wanted only where they are off.
        let mut k = made();
        let kept = k.keep(k.y, k.x);
        let out = k.m.select(k.b, k.exec, k.x, kept);
        k.put(out);
        assert!(k.m.drop_unread_choices());
        let V::Inst(out) = out else { unreachable!() };
        assert!(matches!(k.m.insts[out as usize].op, Op::Select(c, t, f) if (c, t, f) == (k.exec, k.x, k.x)));
    }

    #[test]
    fn a_narrower_condition_follows_and_a_wider_one_does_not() {
        for (inner_narrow, left) in [(false, 1), (true, 2)] {
            let mut k = made();
            let other = k.m.cmp(k.b, pred::EQ, k.x, k.y);
            let narrow = k.m.bin(k.b, Bin::And, other, k.exec);
            let (inner, outer) = if inner_narrow { (narrow, k.exec) } else { (k.exec, narrow) };
            let a = k.m.select(k.b, inner, k.y, k.x);
            let z = k.m.select(k.b, outer, a, k.y);
            k.put(z);
            k.m.drop_unread_choices();
            assert_eq!(k.selects(), left);
        }
    }

    #[test]
    fn what_looks_at_other_lanes_reads_them_all() {
        // Derivatives are `unary` functions by name: 83 to 86, and one whose number is not a constant.
        for op in 83..=86 {
            assert_eq!(
                made().left(|k, v| {
                    let f = k.m.cast(k.b, Cast::Bitcast, v, k.float);
                    let op = k.m.i32(op);
                    let d = k.m.call(k.b, k.unary, vec![op, f]);
                    k.m.cast(k.b, Cast::Bitcast, d, k.int)
                }),
                2,
                "derivative {op}"
            );
        }
        assert_eq!(made().left(|k, v| k.m.call(k.b, k.wave, vec![k.y, v])), 2);
    }

    #[test]
    fn a_division_a_store_and_a_branch_read_every_lane() {
        assert_eq!(made().left(|k, v| k.m.bin(k.b, Bin::UDiv, k.x, v)), 2);
        // A division nothing reads still divides.
        let mut k = made();
        let one = k.m.i32(1);
        let v = k.keep(k.y, one);
        k.m.bin(k.b, Bin::UDiv, k.x, v);
        let last = k.keep(v, k.x);
        k.put(last);
        k.m.drop_unread_choices();
        assert_eq!(k.selects(), 2);
        // Stored as it is besides.
        assert_eq!(
            made().left(|k, v| {
                let at = k.m.i32(3);
                k.m.call(k.b, k.store, vec![at, v]);
                v
            }),
            2
        );
    }
}
