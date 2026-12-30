//! mac: a refreshed texture's bytes read from title memory once and hashed
//! once (`crate::metal::texture`, `detile_dirty_inner`). Plain std, so its
//! tests run everywhere.
//!
//! A texture written since its last upload has its dirty 64 KiB pages copied
//! out of title memory and hashed, so that pages whose bytes are the same are
//! not uploaded. The bytes the planned uploads need were then all copied out
//! again, those pages included, and a level uploaded whole was hashed as a
//! whole too, to skip it where its bytes were the same as at its last upload.
//! Both passes over the bytes are left out where they can tell nothing new:
//!
//! - **The second copy** ([`Read`]): the pages were taken from the write
//!   watch before the first copy, so what the title writes after it makes
//!   them dirty again and is uploaded by the next refresh. Only what the
//!   plan needs and was not copied yet is read.
//! - **The whole level's hash** ([`page_tells`], [`owns_pages`]): a page that
//!   lies inside the level and whose bytes are known to have changed says the
//!   level changed. At a first upload of a level on pages of its own, the
//!   page hashes taken then answer for it from there on. [`mark`] then keeps
//!   only whether the level is all zeros. Leaving the hash out can only
//!   upload a level's present bytes, never leave a changed one out.
//!
//! `WINMAC_METAL_SINGLE_READ=0` reads and hashes as before.
//!
//! # Pages taken away, and levels not viewed
//!
//! The two kinds of hash say what the GPU's copy holds: [`State::levels`] of
//! a whole level, [`State::pages`] of a page (0: not known). Three cases left
//! the copy wrong (upstream WinMac's findings, github.com/sahib453/WinMac,
//! commit d89a219, GPL-3.0-or-later):
//!
//! - **A page unmapped under a texture** was uploaded as zeros, in row bands
//!   over a picture that was whole: a title takes the memory of a level away
//!   while frames that show it are still to run. It is left as it is now, and
//!   its hash not known ([`unmapped`]): whatever is mapped there next
//!   is uploaded, zeros included. (Upstream notes the hash of zeros, and
//!   zeros mapped there next would count as no change over the old picture.)
//!   Rows uploaded for another page's sake still read zeros there.
//! - **Writes to a level finer than any view** were taken from the watch and
//!   not uploaded, and the level then shown as it was before them
//!   ([`State::missed`]).
//! - **A texture first seen with nothing mapped** counted its levels not
//!   viewed yet as zeros too ([`State::nothing_mapped`]).
//!
//! `WINMAC_METAL_UNMAP_KEEP=0` goes by the old rules.

/// `WINMAC_METAL_SINGLE_READ` and `WINMAC_METAL_UNMAP_KEEP`: on unless `0`.
pub(crate) fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

/// The mark of a level that is all zeros.
pub(crate) const ZEROS: u64 = 1;
/// The mark of a level uploaded with no hash kept: the next upload planned
/// for the whole of it is not left out.
pub(crate) const NO_HASH: u64 = 2;

/// The bytes of a texture's memory copied so far in one refresh, as sorted
/// runs `[from, to)` that neither overlap nor touch.
#[derive(Default)]
pub(crate) struct Read {
    runs: Vec<(usize, usize)>,
}

impl Read {
    /// `[a, b)` was copied.
    pub(crate) fn add(&mut self, a: usize, b: usize) {
        if a >= b {
            return;
        }
        // The runs that overlap or touch it become one with it.
        let from = self.runs.partition_point(|r| r.1 < a);
        let to = self.runs.partition_point(|r| r.0 <= b);
        let (mut lo, mut hi) = (a, b);
        if from < to {
            lo = lo.min(self.runs[from].0);
            hi = hi.max(self.runs[to - 1].1);
        }
        self.runs.splice(from..to, [(lo, hi)]);
    }

    /// Calls `read` for each run of `[a, b)` not copied yet, in order, and
    /// notes them copied.
    pub(crate) fn fill(&mut self, a: usize, b: usize, mut read: impl FnMut(usize, usize)) {
        let mut at = a;
        for &(from, to) in &self.runs[self.runs.partition_point(|r| r.1 <= a)..] {
            if from >= b {
                break;
            }
            if at < from {
                read(at, from);
            }
            at = at.max(to);
        }
        if at < b {
            read(at, b);
        }
        self.add(a, b);
    }
}

/// What the GPU's copy of a texture holds, by the hashes of its levels
/// (`mips` for each slice) and of its pages, and where those lie.
pub(crate) struct State<'a, S: Fn(usize) -> (usize, usize)> {
    /// The hash or mark of each level: 0 never uploaded.
    pub(crate) levels: &'a mut [u64],
    /// The hash of each page, 0 not known. Page 0 is the one `memory` lies in.
    pub(crate) pages: &'a mut [u64],
    pub(crate) mips: usize,
    /// The first level a view names.
    pub(crate) first: usize,
    pub(crate) memory: usize,
    pub(crate) page: usize,
    /// A level's bytes `[from, to)` in the texture.
    pub(crate) span: S,
}

impl<S: Fn(usize) -> (usize, usize)> State<'_, S> {
    /// Sets the hash of the pages that lie wholly in `[a, b)` of the texture,
    /// whose first and last page count as whole where the texture ends.
    fn set_pages(&mut self, a: usize, b: usize, len: usize, hash: u64) {
        let first = self.memory / self.page;
        for p in (self.memory + a) / self.page..(self.memory + b).div_ceil(self.page) {
            let from = (p * self.page).max(self.memory) - self.memory;
            let to = ((p + 1) * self.page).min(self.memory + len) - self.memory;
            if from >= a
                && to <= b
                && let Some(h) = self.pages.get_mut(p - first)
            {
                *h = hash;
            }
        }
    }

    /// A first look at a texture of `len` bytes found nothing mapped: the
    /// levels viewed are the zeros a new texture has, the others not looked
    /// at.
    pub(crate) fn nothing_mapped(&mut self, len: usize) {
        for level in 0..self.levels.len() {
            if level % self.mips < self.first {
                continue;
            }
            self.levels[level] = ZEROS;
            let (a, b) = (self.span)(level);
            self.set_pages(a, b, len, ZEROS);
        }
    }

    /// `taken` (addresses) were taken from the watch: the levels among them
    /// that no view names are not uploaded now, and count as never uploaded.
    /// (Their page hashes may go by the memory meanwhile: the level's first
    /// upload sets them again.)
    pub(crate) fn missed<'r>(&mut self, taken: impl Iterator<Item = &'r (usize, usize)> + Clone) {
        for level in 0..self.levels.len() {
            if level % self.mips >= self.first {
                continue;
            }
            let (a, b) = (self.span)(level);
            if taken.clone().any(|&(from, to)| from < self.memory + b && self.memory + a < to) {
                self.levels[level] = 0;
            }
        }
    }
}

/// The hash kept of a page nothing is mapped at any more, from `hash`, the
/// one it had: not known, but for zeros, which it stays.
pub(crate) fn unmapped(hash: u64) -> u64 {
    if hash == ZEROS { ZEROS } else { 0 }
}

/// Whether one of `changed` (a page's index, its bytes `[from, to)` in the
/// texture, its new hash) lies wholly in `[a, b)` with a hash known from
/// before (`hashes`, 0: none): the bytes of `[a, b)` are then not those of
/// when that hash was taken.
pub(crate) fn page_tells(changed: &[(usize, usize, usize, u64)], hashes: &[u64], a: usize, b: usize) -> bool {
    changed.iter().any(|&(page, from, to, _)| from >= a && to <= b && hashes.get(page).is_some_and(|&h| h != 0))
}

/// Whether `[a, b)` of the memory at `memory` is whole pages of `page` bytes.
pub(crate) fn owns_pages(memory: usize, a: usize, b: usize, page: usize) -> bool {
    a < b && (memory + a).is_multiple_of(page) && (memory + b).is_multiple_of(page)
}

/// What is kept of a level's bytes: their hash, or with `no_hash` only
/// whether they are all zeros.
pub(crate) fn mark(bytes: &[u8], no_hash: bool) -> u64 {
    if !no_hash {
        hash_bytes(bytes)
    } else if is_all_zero(bytes) {
        ZEROS
    } else {
        NO_HASH
    }
}

/// Scan 256 bytes at a time without reading a second, zero-filled page.
/// Adapted from fds-flash 9c6b31e (metal/texture.rs, is_all_zero). Of 64
/// bytes at a time the test of each block took a third of the time under
/// Rosetta: 1.40 ms for 64 MiB, 0.93 like this.
#[inline]
pub(crate) fn is_all_zero(bytes: &[u8]) -> bool {
    let (blocks, rest) = bytes.as_chunks::<256>();
    for block in blocks {
        let mut bits = [0u64; 2];
        for pair in block.as_chunks::<8>().0.as_chunks::<2>().0 {
            bits[0] |= u64::from_ne_bytes(pair[0]);
            bits[1] |= u64::from_ne_bytes(pair[1]);
        }
        if bits[0] | bits[1] != 0 {
            return false;
        }
    }
    rest.iter().all(|&b| b == 0)
}

/// Fast content hash of a subresource's tiled bytes: `1` if every byte is 0,
/// else `(hash | 4)` (never 0, 1 or 2, the hashes' markers).
///
/// Eight lanes, a word each per 64 bytes: a lane's step is a multiply that
/// must finish before its next, so eight lanes keep twice as many going as
/// four did, which hashed 64 KiB pages about 1.6 times slower under Wine.
pub(crate) fn hash_bytes(bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut lanes = [
        0xcbf2_9ce4_8422_2325u64,
        0xaf63_dc4c_8601_ec8c,
        0x9e37_79b9_7f4a_7c15,
        0x517c_c1b7_2722_0a95,
        0x2545_f491_4f6c_dd1d,
        0x6a09_e667_f3bc_c908,
        0xbb67_ae85_84ca_a73b,
        0x3c6e_f372_fe94_f82b,
    ];
    let mut nz = 0u64;
    let (blocks, rest) = bytes.as_chunks::<64>();
    for b in blocks {
        for (i, lane) in lanes.iter_mut().enumerate() {
            let w = u64::from_le_bytes(b[i * 8..][..8].try_into().unwrap());
            nz |= w;
            *lane = (*lane ^ w).wrapping_mul(PRIME);
        }
    }
    let mut h = lanes[0];
    for (i, &lane) in lanes.iter().enumerate().skip(1) {
        h = (h ^ lane.rotate_left(7 * i as u32)).wrapping_mul(PRIME);
    }
    let (words, bytes) = rest.as_chunks::<8>();
    for &c in words {
        let w = u64::from_le_bytes(c);
        nz |= w;
        h = (h ^ w).wrapping_mul(PRIME);
    }
    for &b in bytes {
        nz |= u64::from(b);
        h = (h ^ u64::from(b)).wrapping_mul(PRIME);
    }
    if nz == 0 { 1 } else { h | 4 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use winmac_formats::texture::{Desc, Dimension, Layout, Swizzle};

    const PAGE: usize = 64 << 10;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    #[test]
    fn the_switch() {
        assert!([None, Some(""), Some("1")].into_iter().all(enabled));
        assert!(!enabled(Some("0")) && !enabled(Some(" 0 ")));
    }

    /// Against a byte map: each byte asked for is read exactly once, in
    /// order, and none that was there already.
    #[test]
    fn what_was_read_is_not_read_again() {
        let mut rng = Rng(0x1234_5678_9abc_def1);
        for _ in 0..4000 {
            let (mut set, mut there) = (Read::default(), [false; 64]);
            for _ in 0..12 {
                let (x, y) = (rng.below(65), rng.below(65));
                let (a, b) = (x.min(y), x.max(y));
                if rng.below(2) == 0 {
                    set.add(a, b);
                } else {
                    let mut last = a;
                    set.fill(a, b, |from, to| {
                        assert!(last <= from && from < to && to <= b);
                        assert!(there[from..to].iter().all(|t| !t));
                        there[from..to].fill(true);
                        last = to;
                    });
                }
                there[a..b].fill(true);
                assert!(set.runs.windows(2).all(|w| w[0].1 < w[1].0) && set.runs.iter().all(|r| r.0 < r.1));
                let covered: usize = set.runs.iter().map(|r| r.1 - r.0).sum();
                assert_eq!(covered, there.iter().filter(|t| **t).count());
            }
        }
    }

    #[test]
    fn marks_keep_their_meaning() {
        for n in [1, 63, 64, 65, 4096, 70_001] {
            let mut bytes = vec![0u8; n];
            assert_eq!((mark(&bytes, true), mark(&bytes, false)), (ZEROS, ZEROS));
            bytes[n - 1] = 1;
            assert_eq!(mark(&bytes, true), NO_HASH);
            assert!(mark(&bytes, false) > 2);
        }
    }

    #[test]
    fn a_page_tells_only_for_a_level_it_lies_in() {
        let changed = [(1, 100, 200, 9)];
        assert!(page_tells(&changed, &[0, 5], 100, 200));
        assert!(page_tells(&changed, &[0, 5], 0, 400));
        assert!(!page_tells(&changed, &[0, 5], 101, 400), "shared with the level before");
        assert!(!page_tells(&changed, &[0, 5], 0, 199), "shared with the level after");
        assert!(!page_tells(&changed, &[5, 0], 0, 400), "no hash from before");
        assert!(owns_pages(PAGE, 0, PAGE, PAGE) && owns_pages(PAGE + 256, PAGE - 256, 3 * PAGE - 256, PAGE));
        assert!(!owns_pages(PAGE, 0, PAGE + 1, PAGE) && !owns_pages(PAGE + 1, 0, PAGE, PAGE) && !owns_pages(0, 0, 0, PAGE));
    }

    /// A texture as `MetalTexture` keeps it, and what the GPU holds of it:
    /// the steps of `detile_dirty_inner` over a title memory of ours, with
    /// this module's calls where it has them (`single`), or as before.
    struct Model {
        layout: Layout,
        spans: Vec<(usize, usize)>,
        memory: usize,
        single: bool,
        /// `WINMAC_METAL_UNMAP_KEEP`.
        keep: bool,
        tried: bool,
        hashes: Vec<u64>,
        page_hashes: Vec<u64>,
        scratch: Vec<u8>,
        gpu: Vec<Vec<u8>>,
        read: usize,
        hashed: usize,
        uploads: usize,
    }

    fn spans(l: &Layout, slices: u32) -> Vec<(usize, usize)> {
        let (mips, block) = (l.mips.len() as u32, l.alignment.max(256));
        (0..slices * mips)
            .map(|i| {
                let m = &l.mips[(i % mips) as usize];
                let (z0, z1) = if l.desc.dimension == Dimension::Tex3d { (0, m.depth.max(1) - 1) } else { (i / mips, i / mips) };
                let first = l.offset(i % mips, 0, 0, z0).unwrap();
                let last = l.offset(i % mips, m.width - 1, m.height - 1, z1).unwrap() + u64::from(l.desc.element_bytes);
                ((first / block * block) as usize, (last.div_ceil(block) * block).min(l.size) as usize)
            })
            .collect()
    }

    impl Model {
        fn new(desc: Desc, slices: u32, memory: usize, single: bool, keep: bool) -> Self {
            let layout = Layout::new(&desc).unwrap();
            let spans = spans(&layout, slices);
            let gpu = (0..spans.len())
                .map(|i| {
                    let mip = (i % layout.mips.len()) as u32;
                    let m = &layout.mips[mip as usize];
                    vec![0; (m.width * desc.element_bytes * m.height * layout.subresource_depth(mip)) as usize]
                })
                .collect();
            let len = layout.size as usize;
            let pages = (memory + len).div_ceil(PAGE) - memory / PAGE;
            Self {
                scratch: vec![0; len],
                hashes: vec![0; spans.len()],
                page_hashes: vec![0; pages],
                layout,
                spans,
                memory,
                single,
                keep,
                tried: false,
                gpu,
                read: 0,
                hashed: 0,
                uploads: 0,
            }
        }

        fn page(&self, pi: usize) -> (usize, usize) {
            let p = self.memory / PAGE + pi;
            ((p * PAGE).max(self.memory) - self.memory, ((p + 1) * PAGE).min(self.memory + self.layout.size as usize) - self.memory)
        }

        /// `title`: the memory's bytes, zeros where `unmapped`. `levels`: the first level viewed.
        fn refresh(&mut self, title: &[u8], dirty: &BTreeSet<usize>, unmapped: &BTreeSet<usize>, level: u32) {
            let mips = self.layout.mips.len() as u32;
            let mut scratch = std::mem::take(&mut self.scratch);
            let (mut have, mut changed, mut read_bytes) = (Read::default(), Vec::new(), 0);
            if self.keep {
                let (len, spans) = (self.layout.size as usize, self.spans.clone());
                let mut state = State {
                    levels: &mut self.hashes,
                    pages: &mut self.page_hashes,
                    mips: mips as usize,
                    first: level as usize,
                    memory: self.memory,
                    page: PAGE,
                    span: |l| spans[l],
                };
                let taken: Vec<_> = dirty.iter().map(|pi| (self.memory / PAGE + pi) * PAGE).map(|at| (at, at + PAGE)).collect();
                if self.tried {
                    state.missed(taken.iter());
                } else if dirty.is_subset(unmapped) {
                    state.nothing_mapped(len);
                }
            }
            if !self.tried && dirty.is_subset(unmapped) {
                if !self.keep {
                    self.hashes.fill(1);
                    self.page_hashes.fill(1);
                }
                self.tried = true;
                self.scratch = scratch;
                return;
            }
            if self.tried {
                for &pi in dirty {
                    let (a, b) = self.page(pi);
                    let hash = if unmapped.contains(&pi) {
                        if self.keep {
                            self.page_hashes[pi] = super::unmapped(self.page_hashes[pi]);
                            continue;
                        }
                        1
                    } else {
                        scratch[a..b].copy_from_slice(&title[a..b]);
                        read_bytes += b - a;
                        if self.single {
                            have.add(a, b);
                        }
                        self.hashed += b - a;
                        hash_bytes(&scratch[a..b])
                    };
                    if hash != self.page_hashes[pi] {
                        changed.push((pi, a, b, hash));
                    }
                }
            }
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for &(_, a, b, _) in &changed {
                match runs.last_mut() {
                    Some((_, end)) if *end >= a => *end = b,
                    _ => runs.push((a, b)),
                }
            }
            let (mut plan, mut firsts) = (Vec::new(), Vec::new());
            for sub in 0..self.spans.len() {
                let (slice, mip) = (sub as u32 / mips, sub as u32 % mips);
                let (a, b) = self.spans[sub];
                if mip < level {
                    continue;
                }
                let gone = (0..self.page_hashes.len()).all(|pi| {
                    let (from, to) = self.page(pi);
                    from >= b || to <= a || unmapped.contains(&pi)
                });
                if (!self.tried || self.hashes[sub] == 0) && gone {
                    self.hashes[sub] = 1;
                    for pi in 0..self.page_hashes.len() {
                        let (from, to) = self.page(pi);
                        if from >= a && to <= b {
                            self.page_hashes[pi] = 1;
                        }
                    }
                } else if !self.tried || self.hashes[sub] == 0 {
                    firsts.push(sub);
                    plan.push((sub, None));
                } else if runs.iter().any(|&(f, e)| f < b && a < e) && !(self.hashes[sub] == 1 && gone) {
                    let rows = self.layout.mips[mip as usize].height;
                    match self.layout.touched_row_bands(mip, slice, &runs, 16) {
                        Some(bands)
                            if self.layout.subresource_depth(mip) == 1
                                && bands.iter().map(|(r, _)| r.len()).sum::<usize>() < rows as usize =>
                        {
                            plan.extend(bands.into_iter().map(|band| (sub, Some(band))));
                        }
                        _ => plan.push((sub, None)),
                    }
                }
            }
            let mut done: Vec<(usize, usize)> = Vec::new();
            for (sub, band) in &plan {
                let (a, b) = band.as_ref().map_or(self.spans[*sub], |(_, t)| (t.start, t.end));
                let mut read = |from: usize, to: usize| {
                    scratch[from..to].copy_from_slice(&title[from..to]);
                    read_bytes += to - from;
                };
                if self.single {
                    have.fill(a, b, &mut read);
                } else if a < b && !done.contains(&(a, b)) {
                    read(a, b);
                    done.push((a, b));
                }
            }
            for (sub, band) in plan {
                let (slice, mip) = (sub as u32 / mips, sub as u32 % mips);
                let m = &self.layout.mips[mip as usize];
                let row = (m.width * self.layout.desc.element_bytes) as usize;
                if let Some((rows, _)) = band {
                    let mut linear = vec![0xee; rows.len() * row];
                    self.layout.detile_rows_band(&scratch, mip, slice, &mut linear, row, rows.clone()).unwrap();
                    self.gpu[sub][rows.start as usize * row..rows.end as usize * row].copy_from_slice(&linear);
                    self.hashes[sub] = 2;
                    self.uploads += 1;
                    continue;
                }
                let (a, b) = self.spans[sub];
                let no_hash = self.single
                    && if !self.tried || self.hashes[sub] == 0 {
                        owns_pages(self.memory, a, b, PAGE)
                    } else {
                        page_tells(&changed, &self.page_hashes, a, b)
                    };
                self.hashed += if no_hash { 0 } else { b - a };
                let hash = mark(&scratch[a..b], no_hash);
                if self.tried && self.hashes[sub] != 2 && self.hashes[sub] == hash {
                    continue;
                }
                if !self.tried && hash == 1 {
                    self.hashes[sub] = 1;
                    continue;
                }
                let image = row * m.height as usize;
                self.layout.detile(&scratch, mip, slice, &mut self.gpu[sub], row, image).unwrap();
                self.hashes[sub] = hash;
                self.uploads += 1;
            }
            for sub in firsts {
                let (a, b) = self.spans[sub];
                for pi in 0..self.page_hashes.len() {
                    let (from, to) = self.page(pi);
                    if from >= a && to <= b {
                        self.hashed += to - from;
                        self.page_hashes[pi] = hash_bytes(&scratch[from..to]);
                    }
                }
            }
            for (pi, _, _, h) in changed {
                self.page_hashes[pi] = h;
            }
            self.read += read_bytes;
            self.tried = true;
            self.scratch = scratch;
        }

        /// What the GPU should hold from `level` on: of memory mapped now its
        /// bytes; of memory unmapped zeros, or with `keep` what it held
        /// `before` this refresh.
        fn expect(&self, title: &[u8], unmapped: &BTreeSet<usize>, before: &[Vec<u8>], level: u32) {
            let mut mapped = vec![1; title.len()];
            for &pi in unmapped {
                let (a, b) = self.page(pi);
                mapped[a..b].fill(0);
            }
            let mips = self.layout.mips.len() as u32;
            for (sub, gpu) in self.gpu.iter().enumerate() {
                let (slice, mip) = (sub as u32 / mips, sub as u32 % mips);
                if mip < level {
                    continue;
                }
                let m = &self.layout.mips[mip as usize];
                let row = (m.width * self.layout.desc.element_bytes) as usize;
                let (mut want, mut here) = (vec![0; gpu.len()], vec![0; gpu.len()]);
                self.layout.detile(title, mip, slice, &mut want, row, row * m.height as usize).unwrap();
                self.layout.detile(&mapped, mip, slice, &mut here, row, row * m.height as usize).unwrap();
                for (i, &byte) in gpu.iter().enumerate() {
                    assert!(
                        byte == want[i] || (self.keep && here[i] == 0 && byte == before[sub][i]),
                        "{:?} mip {mip} slice {slice} byte {i}: {byte:#x} for {:#x}, mapped {}, single {} keep {}",
                        self.layout.desc, want[i], here[i], self.single, self.keep
                    );
                }
            }
        }
    }

    /// Random textures written, rewritten with the same bytes, zeroed,
    /// unmapped and mapped again at random: after each refresh every way
    /// holds the bytes the title's memory has ([`Model::expect`]), and one
    /// read gives what two did, by the old rules for unmapped pages and the
    /// new.
    /// The scratch is poisoned before each refresh, as other textures leave it.
    #[test]
    fn one_read_uploads_what_two_did() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut made, mut read, mut hashed) = (0, [0usize; 2], [0usize; 2]);
        while made < 400 {
            let (element_bytes, block) = [(1, 1), (2, 1), (4, 1), (8, 1), (16, 1), (8, 4), (16, 4)][rng.below(7)];
            let swizzle = [
                Swizzle::LINEAR,
                Swizzle::SW_256B_S,
                Swizzle::SW_256B_D,
                Swizzle::SW_4KB_S,
                Swizzle::SW_64KB_S,
                Swizzle::SW_64KB_D,
            ][rng.below(6)];
            let volume = rng.below(8) == 0;
            let (width, height) = (1 + rng.below(700) as u32, 1 + rng.below(700) as u32);
            let slices = if volume { 1 } else { 1 + rng.below(3) as u32 };
            let desc = Desc {
                dimension: if volume { Dimension::Tex3d } else { Dimension::Tex2d },
                width,
                height,
                depth: if volume { 1 + rng.below(9) as u32 } else { slices },
                mips: 1 + rng.below(width.max(height).ilog2() as usize + 1) as u32,
                element_bytes,
                block,
                samples: 1,
                swizzle,
            };
            let Ok(layout) = Layout::new(&desc) else { continue };
            made += 1;
            let align = (layout.alignment as usize).max(256);
            let memory = 16 * PAGE + rng.below(PAGE / align.min(PAGE)) * align;
            let mut all = [(false, false), (true, false), (false, true), (true, true)].map(|(single, keep)| Model::new(desc, slices, memory, single, keep));
            let mut title = vec![0u8; layout.size as usize];
            let pages = all[0].page_hashes.len();
            let mut unmapped = BTreeSet::new();
            let started_unmapped = rng.below(4) == 0;
            let mut level = rng.below(layout.mips.len()) as u32;
            for step in 0..8 {
                let mut dirty = BTreeSet::new();
                for pi in 0..pages {
                    let (a, b) = all[0].page(pi);
                    if step > 0 && rng.below(3) == 0 {
                        continue;
                    }
                    dirty.insert(pi);
                    unmapped.remove(&pi);
                    match if step == 0 && started_unmapped { 2 } else { rng.below(6) } {
                        0 => {}
                        1 => title[a..b].fill(0),
                        2 => {
                            title[a..b].fill(0);
                            unmapped.insert(pi);
                        }
                        3 => title[a + rng.below(b - a)] ^= 0x41,
                        _ => title[a..b].fill_with(|| rng.next() as u8),
                    }
                }
                if rng.below(3) == 0 {
                    level = rng.below(level as usize + 1) as u32;
                }
                for m in &mut all {
                    m.scratch.fill(0xcd);
                    let before = m.gpu.clone();
                    m.refresh(&title, &dirty, &unmapped, level);
                    // The old rules lose writes to a level shown later once a texture was first seen unmapped.
                    if m.keep || !started_unmapped {
                        m.expect(&title, &unmapped, &before, level);
                    }
                }
                for [old, new] in all.as_chunks::<2>().0 {
                    assert!(new.read <= old.read && new.hashed <= old.hashed, "{desc:?}");
                    assert!(old.gpu == new.gpu, "{desc:?}");
                    for (o, n) in old.hashes.iter().zip(&new.hashes) {
                        assert_eq!((*o == 0, *o == 1), (*n == 0, *n == 1), "{desc:?}");
                    }
                }
            }
            for (i, m) in all.iter().enumerate() {
                read[i % 2] += m.read;
                hashed[i % 2] += m.hashed;
            }
        }
        assert!(read[1] < read[0] && hashed[1] < hashed[0], "{read:?} {hashed:?}");
    }

    /// A texture whose memory is taken away a page at a time, and what
    /// comes back there.
    #[test]
    fn a_page_unmapped_leaves_the_picture() {
        let desc = Desc {
            dimension: Dimension::Tex2d,
            width: 512,
            height: 512,
            depth: 1,
            mips: 1,
            element_bytes: 4,
            block: 1,
            samples: 1,
            swizzle: Swizzle::SW_64KB_S,
        };
        let picture = |seed: u64| {
            let mut rng = Rng(seed);
            (0..1 << 20).map(|_| rng.next() as u8 | 1).collect::<Vec<u8>>()
        };
        let (one, two, none) = (picture(5), picture(9), BTreeSet::new());
        for single in [false, true] {
            for (gone, back) in [(vec![5], 0), (vec![5], 1), (vec![5], 2), ((0..16).collect(), 0), ((0..16).collect(), 2)] {
                let shown = |m: &Model, want: &[u8]| {
                    let mut picture = vec![0; m.gpu[0].len()];
                    m.layout.detile(want, 0, 0, &mut picture, 2048, 2048 * 512).unwrap();
                    m.gpu[0] == picture
                };
                let pages: BTreeSet<usize> = gone.iter().copied().collect();
                let mut now = one.clone();
                let black = |now: &mut Vec<u8>, bytes: Option<&[u8]>| {
                    for &pi in &pages {
                        let at = pi * PAGE..(pi + 1) * PAGE;
                        match bytes {
                            Some(b) => now[at.clone()].copy_from_slice(&b[at]),
                            None => now[at].fill(0),
                        }
                    }
                };
                let (mut new, mut old) = (Model::new(desc, 1, 16 * PAGE, single, true), Model::new(desc, 1, 16 * PAGE, single, false));
                let every: BTreeSet<usize> = (0..16).collect();
                for m in [&mut new, &mut old] {
                    m.refresh(&now, &every, &none, 0);
                    assert!(shown(m, &one));
                }
                black(&mut now, None);
                let uploads = new.uploads;
                for m in [&mut new, &mut old] {
                    m.refresh(&now, &pages, &pages, 0);
                }
                assert!(shown(&new, &one) && new.uploads == uploads, "the picture stays, nothing uploaded");
                assert!(shown(&old, &now), "by the old rules: black where the memory went");
                // Mapped again: with zeros, the same bytes, others. None may count as no change over what stays.
                match back {
                    0 => {}
                    1 => black(&mut now, Some(&one)),
                    _ => black(&mut now, Some(&two)),
                }
                new.refresh(&now, &pages, &none, 0);
                assert!(shown(&new, &now), "single {single}, {gone:?} back as {back}");
                // Written beside a page that is gone: the rows uploaded have zeros there, and the page back is uploaded.
                if gone.len() == 1 {
                    let mut now = now.clone();
                    black(&mut now, None);
                    new.refresh(&now, &pages, &pages, 0);
                    now[4 * PAGE] ^= 0x10;
                    new.refresh(&now, &BTreeSet::from([4]), &pages, 0);
                    black(&mut now, Some(&one));
                    new.refresh(&now, &pages, &none, 0);
                    assert!(shown(&new, &now));
                }
            }
        }
    }

    /// First seen with nothing mapped and only its coarse levels viewed;
    /// then streamed in, and a finer level shown.
    #[test]
    fn a_level_shown_late_has_what_was_written_before() {
        let desc = Desc {
            dimension: Dimension::Tex2d,
            width: 1024,
            height: 1024,
            depth: 1,
            mips: 11,
            element_bytes: 4,
            block: 1,
            samples: 1,
            swizzle: Swizzle::SW_64KB_S,
        };
        for single in [false, true] {
            let [mut new, mut old] = [true, false].map(|keep| Model::new(desc, 1, 16 * PAGE, single, keep));
            let every: BTreeSet<usize> = (0..new.page_hashes.len()).collect();
            let mut rng = Rng(3);
            let title: Vec<u8> = (0..new.scratch.len()).map(|_| rng.next() as u8 | 1).collect();
            let (zeros, none) = (vec![0; title.len()], BTreeSet::new());
            for m in [&mut new, &mut old] {
                m.refresh(&zeros, &every, &every, 3);
                m.refresh(&title, &every, &none, 3);
                let before = m.gpu.clone();
                m.refresh(&title, &none, &none, 0);
                if m.keep {
                    m.expect(&title, &none, &before, 0);
                } else {
                    assert!(m.gpu[0].iter().all(|&b| b == 0), "by the old rules: the level stays empty");
                }
            }
            // Refreshed before it has a view (every level, then), viewed at a coarse level, all of it written,
            // and viewed whole.
            let [mut new, mut old] = [true, false].map(|keep| Model::new(desc, 1, 16 * PAGE, single, keep));
            let written: Vec<u8> = title.iter().map(|b| b ^ 0x42).collect();
            for m in [&mut new, &mut old] {
                m.refresh(&title, &every, &none, 0);
                m.refresh(&written, &every, &none, 3);
                let (before, first) = (m.gpu.clone(), m.gpu[0].clone());
                m.refresh(&written, &none, &none, 0);
                if m.keep {
                    m.expect(&written, &none, &before, 0);
                } else {
                    assert!(m.gpu[0] == first, "by the old rules: the level stays as it was before the writes");
                }
            }
        }
    }

    /// `cargo test --release -p winmac-gpu upload_read_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "a timing"]
    fn upload_read_timing() {
        let desc = |width, height, mips, element_bytes, block, swizzle| Desc {
            dimension: Dimension::Tex2d,
            width,
            height,
            depth: 1,
            mips,
            element_bytes,
            block,
            samples: 1,
            swizzle,
        };
        let cases = [
            ("1080p RGBA8 64KB_D, all written", desc(1920, 1088, 1, 4, 1, Swizzle::SW_64KB_D), 1),
            ("2K BC7 64KB_S 12 mips, all written", desc(2048, 2048, 12, 16, 4, Swizzle::SW_64KB_S), 1),
            ("2K BC7 64KB_S 12 mips, 1 page in 8", desc(2048, 2048, 12, 16, 4, Swizzle::SW_64KB_S), 8),
            ("512 BC7 64KB_S 10 mips, all written", desc(512, 512, 10, 16, 4, Swizzle::SW_64KB_S), 1),
            ("2K BC7 64KB_S, dirty but unchanged", desc(2048, 2048, 12, 16, 4, Swizzle::SW_64KB_S), 0),
            ("2K BC7 64KB_S 12 mips, first upload", desc(2048, 2048, 12, 16, 4, Swizzle::SW_64KB_S), usize::MAX),
        ];
        for (name, d, every) in cases {
            let mut rng = Rng(7);
            let (mut us, mut work) = ([Vec::new(), Vec::new()], [(0, 0); 2]);
            let mut both = [false, true].map(|single| Model::new(d, 1, 16 * PAGE, single, true));
            let mut title: Vec<u8> = (0..both[0].scratch.len()).map(|_| rng.next() as u8).collect();
            both.iter_mut().for_each(|m| m.refresh(&title, &BTreeSet::new(), &BTreeSet::new(), 0));
            let pages = both[0].page_hashes.len();
            for round in 0..61 {
                let dirty: BTreeSet<usize> = (0..pages).filter(|p| every == usize::MAX || every == 0 || p % every == 0).collect();
                if every != 0 && every != usize::MAX {
                    for &p in &dirty {
                        title[both[0].page(p).0 + round] ^= 0x55;
                    }
                }
                for i in [round % 2, 1 - round % 2] {
                    let m = &mut both[i];
                    if every == usize::MAX {
                        m.tried = false;
                    }
                    (m.read, m.hashed) = (0, 0);
                    let started = std::time::Instant::now();
                    m.refresh(&title, &dirty, &BTreeSet::new(), 0);
                    us[i].push(started.elapsed().as_secs_f64() * 1e6);
                    work[i] = (m.read, m.hashed);
                }
            }
            us.iter_mut().for_each(|v| v.sort_by(f64::total_cmp));
            let mib = |n: usize| n as f64 / 1_048_576.0;
            eprintln!(
                "{name:<38} {:7.0} -> {:7.0} us ({:+.0} %)   read {:.2} -> {:.2} MiB   hashed {:.2} -> {:.2} MiB",
                us[0][30], us[1][30], (us[1][30] / us[0][30] - 1.0) * 100.0,
                mib(work[0].0), mib(work[1].0), mib(work[0].1), mib(work[1].1),
            );
        }
    }
}
