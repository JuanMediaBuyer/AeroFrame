//! mac: hashing for our own tables of descriptions, addresses and slots, which a heap sync asks several times a slot.
//!
//! `HashMap`'s own hasher keeps out keys chosen to collide, at some 20 to 100 ns a key under Rosetta: 7 % of a heap
//! sync's time. These keys are made by the title's engine, not by anyone who chooses them. What a map holds and answers
//! is the same with either; the order it is walked in is of chance with the other and nothing may depend on it.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// Each word is mixed in by a 128-bit multiply whose halves are folded together, so that both ends of the result, of
/// which a map takes its place and its tag, depend on every bit.
#[derive(Default)]
pub(crate) struct Quick(u64);

pub(crate) type QuickMap<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;
pub(crate) type QuickSet<K> = HashSet<K, BuildHasherDefault<Quick>>;

impl Quick {
    #[inline]
    fn word(&mut self, n: u64) {
        let m = u128::from(self.0 ^ n ^ 0xA076_1D64_78BD_642F) * 0x9E37_79B9_7F4A_7C15;
        self.0 = m as u64 ^ (m >> 64) as u64;
    }
}

impl Hasher for Quick {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for w in &mut words {
            self.word(u64::from_le_bytes(w.try_into().unwrap_or_default()));
        }
        let rest = words.remainder();
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.word(u64::from_le_bytes(last));
        }
    }

    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.word(u64::from(n));
    }
    #[inline]
    fn write_u16(&mut self, n: u16) {
        self.word(u64::from(n));
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.word(u64::from(n));
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.word(n);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.word(n as u64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::Hash;

    fn of(key: &impl Hash) -> u64 {
        let mut h = Quick::default();
        key.hash(&mut h);
        h.finish()
    }

    /// Keys as the tables have them, near together and with low bits that are always zero: no two hashes alike, and as
    /// many in a place of the map as chance puts there.
    #[test]
    fn keys_as_the_title_makes_them_spread() {
        fn spread(hashes: Vec<u64>, what: &str) {
            let n = hashes.len();
            assert_eq!(hashes.iter().collect::<HashSet<_>>().len(), n, "{what}: two alike");
            let places = n.next_power_of_two();
            let (mut low, mut top) = (vec![0u32; places], [0u32; 128]);
            for h in hashes {
                low[h as usize & (places - 1)] += 1;
                top[(h >> 57) as usize] += 1;
            }
            assert!(low.iter().all(|&c| c < 14), "{what}: {} in one place", low.iter().max().unwrap());
            let mean = n as u32 / 128;
            assert!(top.iter().all(|&c| c > mean / 2 && c < mean * 2), "{what}: tags of {:?}", top.iter().max());
        }
        spread((0..60_000u32).map(|i| of(&i)).collect(), "slots");
        spread((0..60_000u64).map(|i| of(&(0x1_0000_0000 + i * 0x1_0000))).collect(), "addresses");
        spread((0..60_000u64).map(|i| of(&(0x7000_0000 + (i >> 4) * 0x1_0000, [3, 0, 0, 0, 64 << (i & 3), 0, 64, 1 | ((i >> 2 & 3) as u32) << 16, 28, 1, 0, 0, 0, 0u32]))).collect(), "descriptions");
        spread((0..60_000u64).map(|i| of(&(71u64, 2u64, (i & 15) as u32, (i >> 4 & 15) as u32, (i >> 8) as u32, 1u32, 0u64))).collect(), "views");
    }

    #[test]
    fn a_map_answers_as_the_standard_one() {
        let (mut a, mut b) = (QuickMap::default(), HashMap::new());
        let mut n = 7u64;
        for _ in 0..200_000 {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let key = ((n >> 40 & 0xfff) << 16, [(n >> 60) as u32; 14]);
            match n >> 33 & 3 {
                0 => assert_eq!(a.remove(&key), b.remove(&key)),
                1 => assert_eq!(a.insert(key, n), b.insert(key, n)),
                _ => assert_eq!(a.get(&key), b.get(&key)),
            }
        }
        assert_eq!(a.len(), b.len());
        assert!(b.iter().all(|(k, v)| a.get(k) == Some(v)));
    }
}
