//! mac: slots of plain buffer views from their records alone (`WINMAC_METAL_FAST_BUFFERS`; off).
//!
//! The idea is ViciousSquid's (WinMac fork, commit `c95e037`, GPL-3.0): a constant buffer view, and a raw or structured
//! view of a placed buffer, is named whole in its record (`WINMAC_VIEW_INLINE=all`), so its slot needs no [`View`] and no
//! kept entry. What a shape gives every view of it is worked out once ([`Shape`]), by the functions the general path uses.
//!
//! Written anew for this tree, whose slots hold more than that fork's: a slot is taken here only while it shows no
//! texture, depth view, copy-back note, typed view or shadow ([`MetalHeap::plain_slot`]), and it is written through
//! [`MetalHeap::set_slot`], so a slot the GPU has yet to write, or one whose wrap's forget is deferred, keeps its order.
//! Anything a wrap does not hold whole is left to the general path, which has it wait for the rest.
//!
//! That fork looks every address up under the wraps' lock. With the title's memory in thousands of 64 KiB wraps that cost
//! more than our kept entries do, so the wrap comes from a table of each thread's own
//! ([`crate::metal::memory::translate_kept`]). Measured natively on an M5 (`tests::timing`; 192 slots a pass, one in four of a
//! new record, 640 to 6,400 wraps): 150 to 53 and 171 to 122 ns a slot with four threads at it, 579 to 156 with eight.

use super::*;
use super::super::inline;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU8;

pub(super) const OFF: u8 = 0;
pub(super) const ON: u8 = 1;
/// The general path writes; what this one would have written is compared with it.
pub(super) const VERIFY: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(OFF);

/// How slots are written now.
#[inline]
pub(super) fn mode() -> u8 {
    MODE.load(Ordering::Relaxed)
}

#[cfg(test)]
pub(super) fn force(mode: u8) {
    MODE.store(mode, Ordering::Relaxed);
}

/// Where the general path finds a buffer view's memory, holding `BUILDING.read()`: while this path is on, by the same kept
/// lookup, so a view it leaves to the general one waits for no lock either.
#[inline]
pub(super) fn place(at: u64, size: u64) -> Option<crate::metal::memory::Place> {
    if mode() == ON { crate::metal::memory::translate_kept(at, size) } else { crate::metal::memory::translate(at, size) }
}

/// Slots written, compared and equal, compared and different.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn count(which: usize, n: u64) {
    if n != 0 {
        COUNTS[which].fetch_add(n, Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(super) fn counts() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.load(Ordering::Relaxed))
}

/// What every view of one placed buffer shape has beside its address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    offset: u64,
    size: u64,
    stand: u64,
    stride: u32,
    /// The address its address words name, less the view's.
    delta: u64,
    records: u32,
}

const SLAB: usize = 1 << 10;
/// By shape number: not looked at yet, or what [`Shape::of`] found.
static SHAPES: [OnceLock<Box<[OnceLock<Option<Shape>>]>>; inline::SHAPES / SLAB] =
    [const { OnceLock::new() }; inline::SHAPES / SLAB];

impl Shape {
    fn known(shape: usize, i: u32, generation: u32) -> Option<Shape> {
        let slab = SHAPES.get(shape / SLAB)?.get_or_init(|| (0..SLAB).map(|_| OnceLock::new()).collect());
        if let Some(known) = slab[shape % SLAB].get() {
            return *known;
        }
        // A shape not there yet is not remembered as none.
        let view = inline::view_of(i, generation)?;
        *slab[shape % SLAB].get_or_init(|| Shape::of(&view))
    }

    /// None for a texture's view, a typed view, or one whose address words do not follow its address.
    pub(super) fn of(view: &View) -> Option<Shape> {
        let View::Placed(unordered, resource, desc) = view else { return None };
        if resource[0] != 1 {
            return None;
        }
        let d: &[u32; 10] = desc[..10].try_into().ok()?;
        let words = if *unordered { 2 } else { 4 };
        if d[1] == 1 && d[0] != 0 && d[8] & 1 == 0 && d[words + 3] == 0 {
            return None;
        }
        let len = u64::from(resource[4]) | u64::from(resource[5]) << 32;
        let (offset, size) = buffer_range(d, *unordered, len);
        let as_data = crate::shader_cache::descriptor_as_data();
        // Two addresses: what differs between their words must be the address and nothing else.
        const AT: [u64; 2] = [0x12_3456_0000, 0x7a_bcde_f000];
        let [a, b] = AT.map(|at| {
            let mut desc = *desc;
            (desc[10], desc[11]) = (at as u32, (at >> 32) as u32);
            super::super::host::address_words(Some(&View::Placed(*unordered, *resource, desc)), as_data)
        });
        let named = |w: [u32; 4]| u64::from(w[0]) | u64::from(w[1]) << 32;
        let delta = named(a).wrapping_sub(AT[0]);
        if a[3] != 0 || b[3] != 0 || a[2] != b[2] || named(b).wrapping_sub(AT[1]) != delta {
            return None;
        }
        Some(Shape {
            offset,
            size,
            stand: stand_in(d[0]).unwrap_or(0),
            stride: super::super::host::view_stride(view) | super::super::host::view_kind(view),
            delta,
            records: a[2],
        })
    }
}

/// What a slot is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slot {
    entry: Entry,
    words: [u32; 4],
    stride: u32,
    wrap_id: u64,
    null_view: u64,
}

impl Slot {
    /// Whether both name the same bytes of title memory, and are otherwise equal. Where a buffer of 64 KiB and a span over
    /// it both hold a view whole, either may be named: the general path takes the one its batch found last, this one the
    /// one its thread keeps.
    fn same(&self, other: &Slot) -> bool {
        let named = |s: &Slot| crate::metal::memory::title_address(s.wrap_id, s.entry.gpu);
        // A typed view is an object made on the buffer named: another buffer, another object, of the same format.
        let typed = |s: &Slot| s.entry.view != s.null_view;
        let view = if typed(self) && typed(other) { other.entry.view } else { self.entry.view };
        *self == *other
            || (Slot { entry: Entry { gpu: other.entry.gpu, view, ..self.entry }, wrap_id: other.wrap_id, ..*self } == *other
                && named(self).is_some_and(|at| named(other) == Some(at)))
    }
}

impl MetalHeap {
    /// Whether slot `index` shows nothing that has to be let go when a buffer view replaces it.
    #[inline]
    pub(super) fn plain_slot(&self, index: u32) -> bool {
        let (word, bit) = (index as usize >> 6, 1u64 << (index as usize & 63));
        (self.tex_bits[word].load(Ordering::Relaxed)
            | self.depth_bits[word].load(Ordering::Relaxed)
            | self.texback_bits[word].load(Ordering::Relaxed)
            | self.typed_bits[word].load(Ordering::Relaxed))
            & bit
            == 0
            && self.slot_typed.get(index as usize).is_none_or(|s| s.load(Ordering::Relaxed) == 0)
            && self.slot_shadows.get(index as usize).is_none_or(|s| s.load(Ordering::Relaxed) == 0)
    }

    /// What record `(i, generation)` gives a slot, if it names a plain buffer view one wrap holds whole.
    /// Holding `BUILDING.read()`; pins the wrap and names the range as the general path does.
    #[inline]
    pub(super) fn fast_slot(&self, i: u32, generation: u32) -> Option<Slot> {
        let (at, size, stand, words, stride) = match inline::kind(generation) {
            inline::CONSTANT => {
                let (address, size) = inline::constant_parts(i, generation);
                let words = if self.memory.is_some() {
                    super::super::host::address_words(
                        Some(&View::Constant(address, size)),
                        crate::shader_cache::descriptor_as_data(),
                    )
                } else {
                    [0; 4]
                };
                (address, u64::from(size), stand_in(0).unwrap_or(0), words, 4)
            }
            inline::PLACED => {
                let (address, shape) = inline::placed_parts(i, generation);
                let s = Shape::known(shape, i, generation)?;
                if address == 0 {
                    return None;
                }
                let words = if self.memory.is_some() {
                    let named = address.wrapping_add(s.delta);
                    [named as u32, (named >> 32) as u32 & 0xFFFF, s.records, 0]
                } else {
                    [0; 4]
                };
                (address + s.offset, s.size, s.stand, words, s.stride)
            }
            _ => return None,
        };
        if at == 0 {
            return None;
        }
        pages::name_holding(at, size);
        let p = crate::metal::memory::translate_kept(at, size)?;
        if (p.left as u64) < size {
            return None;
        }
        Some(Slot {
            entry: Entry { gpu: p.gpu, view: stand, metadata: size.min(u64::from(u32::MAX)) },
            words,
            stride: if self.strides.is_some() { stride } else { 0 },
            wrap_id: p.wrap_id,
            null_view: stand,
        })
    }

    /// Writes `s` into slot `index`, a [`MetalHeap::plain_slot`], holding `BUILDING.read()` and its stripe lock. The
    /// wrap's use to note, if its chunk has not been noted with it.
    #[inline]
    pub(super) fn write_fast(&self, index: u32, key: u64, s: &Slot) -> Option<(u64, u32)> {
        let at = index as usize;
        self.slot_nulls[at].store(s.null_view, Ordering::Relaxed);
        self.slot_wraps[at].store(s.wrap_id, Ordering::Relaxed);
        let chunk = index >> WRAP_CHUNK_SHIFT;
        let noted = self.use_to_note(chunk, s.wrap_id);
        self.set_slot(index, s.entry, Some((s.words, s.stride)), false, None);
        self.keys[at].store(key, Ordering::Release);
        noted
    }

    /// Whether slot `index`, just written by the general path from record `key`, holds `s`. True where there is nothing
    /// to compare: the slot is looked at again, or the GPU writes it later.
    pub(super) fn holds(&self, index: u32, key: u64, s: &Slot) -> bool {
        let at = index as usize;
        let bit = 1u64 << (at & 63);
        if self.keys[at].load(Ordering::Acquire) != key || self.late_bits[at >> 6].load(Ordering::Acquire) & bit != 0 {
            return true;
        }
        // SAFETY: inside our entries, the address words (16 bytes a slot) and the strides (a dword a slot).
        let has = unsafe {
            Slot {
                entry: self.entries.add(at).read_volatile(),
                words: self.memory.as_ref().map_or(s.words, |(_, a, _)| a.at.cast::<[u32; 4]>().add(at).read_volatile()),
                stride: self.strides.as_ref().map_or(s.stride, |t| t.at.cast::<u32>().add(at).read_volatile()),
                wrap_id: self.slot_wraps[at].load(Ordering::Relaxed),
                null_view: self.slot_nulls[at].load(Ordering::Relaxed),
            }
        };
        let same = has.same(s);
        if !same {
            static SAID: AtomicU64 = AtomicU64::new(0);
            if SAID.fetch_add(1, Ordering::Relaxed) < 12 {
                tracing::warn!(slot = index, record = format_args!("{key:#x}"), ?has, fast = ?s, "WINMAC_METAL_FAST_BUFFERS=verify: a slot differs");
            }
        }
        same
    }
}

/// A slot, its record's key and what this path would have given it.
pub(super) type Check = (u32, u64, Slot);

impl MetalHeap {
    /// `verify`: what the records of `changed` give their slots here, while their stripe is locked.
    pub(super) fn fast_checks(&self, changed: &[(u32, u64)]) -> Vec<Check> {
        let of = |&(index, handle): &(u32, u64)| {
            // SAFETY: the caller verified the page containing `handle` is mapped.
            let [tag, i, generation] = unsafe { (handle as *const [u32; 3]).read_unaligned() };
            let slot = (tag == VIEW_TAG).then(|| self.fast_slot(i, generation)).flatten()?;
            Some((index, u64::from(generation) << 32 | u64::from(i), slot))
        };
        changed.iter().filter_map(of).collect()
    }

    /// `verify`: compares them once the general path has written the slots, under the same lock.
    pub(super) fn fast_check(&self, checks: &[Check]) {
        let same = checks.iter().filter(|(index, key, s)| self.holds(*index, *key, s)).count();
        count(1, same as u64);
        count(2, (checks.len() - same) as u64);
    }
}

/// Once a frame: whose turn it is.
#[cfg(windows)]
pub(crate) fn frame() {
    use crate::metal::letgo::{Mode, Turns, mode};
    static SET: OnceLock<(Mode, bool)> = OnceLock::new();
    static BEGAN: OnceLock<std::time::Instant> = OnceLock::new();
    static TURNS: Mutex<Option<Turns>> = Mutex::new(None);
    let &(set, verify) = SET.get_or_init(|| {
        let value = std::env::var("WINMAC_METAL_FAST_BUFFERS").ok();
        let verify = value.as_deref().is_some_and(|v| v.trim() == "verify");
        let set = if verify { Mode::Off } else { mode(value.as_deref()) };
        if verify || set != Mode::Off {
            tracing::info!(mode = ?set, verify, "WINMAC_METAL_FAST_BUFFERS: slots of plain buffer views are made from their records alone");
        }
        (set, verify)
    });
    let now = match set {
        Mode::Off if verify => VERIFY,
        Mode::Off => return,
        Mode::On => ON,
        Mode::Sides(window) => {
            let at = BEGAN.get_or_init(std::time::Instant::now).elapsed();
            let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(line) = turns.get_or_insert_with(|| Turns::named("fast", window)).frame(at) {
                tracing::info!("{line}");
            }
            if window.is_b(at) { ON } else { OFF }
        }
    };
    MODE.store(now, Ordering::Relaxed);
}

/// The frame line's part since the last call; nothing while no slot came this way.
pub(crate) fn log(frames: f64) {
    let [made, same, differ] = COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    if made + same + differ != 0 {
        tracing::info!(
            "metal fast buffers: {:.0} slots a frame made from their records alone; compared: {same} the same, {differ} different",
            made as f64 / frames.max(1.0)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metal::memory::{unwrap, wrap};

    /// The mode is the process's, and other tests make slots: one at a time.
    static ALONE: Mutex<()> = Mutex::new(());

    struct Memory(u64);
    const SIZE: usize = 1 << 20;

    #[derive(Clone, Copy, Debug)]
    enum Layout {
        /// One buffer.
        Whole,
        /// Buffers of 64 KiB, each next to the last: a view over an edge is held by a span.
        Steps,
        /// Slices of 64 KiB of one buffer, as mapped physical pages are.
        Slices,
    }

    impl Memory {
        fn new() -> Memory {
            // SAFETY: a fresh allocation of ours.
            let at = unsafe { VirtualAlloc(std::ptr::null(), SIZE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as u64;
            assert_ne!(at, 0);
            Memory(at)
        }

        /// Has the GPU reach it, as the title's memory is reached.
        fn wrap(&self, how: Layout) {
            match how {
                Layout::Whole => wrap(self.0 as usize, SIZE),
                Layout::Steps => (0..SIZE).step_by(1 << 16).for_each(|at| wrap(self.0 as usize + at, 1 << 16)),
                Layout::Slices => {
                    let b = crate::metal::metal().unwrap().wrap(self.0 as *const u8, SIZE).expect("a buffer");
                    for at in (0..SIZE).step_by(1 << 16) {
                        crate::metal::memory::wrap_slice(self.0 as usize + at, 1 << 16, b.handle, at, b.gpu + at as u64);
                    }
                }
            }
        }
    }
    impl Drop for Memory {
        fn drop(&mut self) {
            unwrap(self.0 as usize, SIZE);
            // SAFETY: ours, no longer used.
            unsafe { VirtualFree(self.0 as *mut _, 0, MEM_RELEASE) };
        }
    }

    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, n: u64) -> u64 {
            (self.0 ^= self.0 << 13, self.0 ^= self.0 >> 7, self.0 ^= self.0 << 17);
            (self.0 >> 11) % n
        }
    }

    /// Any view a buffer record can name: constant, raw, structured, typed, of either kind; some past the wrap's end,
    /// some of address 0.
    fn any(d: &mut Dice, at: u64) -> View {
        let address = match d.roll(40) {
            0 => 0,
            1 => at + SIZE as u64 - 256,
            2 => at + 64 * SIZE as u64,
            _ => at + d.roll(3000) * 256,
        };
        if d.roll(3) == 0 {
            return View::Constant(address, [0, 16, 256, 4096, 65536][d.roll(5) as usize]);
        }
        let unordered = d.roll(2) == 1;
        let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
        resource[0] = 1;
        resource[4] = [256, 4096, 65536][d.roll(3) as usize];
        let kind = d.roll(5);
        let base = if unordered { 2 } else { 4 };
        desc[1] = 1;
        desc[base] = d.roll(20) as u32;
        desc[base + 2] = 1 + d.roll(64) as u32;
        match kind {
            0 => (desc[0], desc[8]) = (39, 1),
            1 => desc[0] = [41, 42, 28][d.roll(3) as usize],
            // The console keeps a format in structured views too.
            2 => (desc[0], desc[base + 3]) = (42, 16),
            _ => desc[base + 3] = [4, 12, 32, 112][d.roll(4) as usize],
        }
        (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
        View::Placed(unordered, resource, desc)
    }

    fn record(v: &View) -> [u32; 8] {
        let [i, generation] = inline::words(v, true).expect("an inline record");
        [VIEW_TAG, i, generation, 0, 0, 0, 0, 0]
    }

    /// What slot `i` holds, and its record's key.
    fn state(h: &MetalHeap, i: usize) -> (Slot, u64) {
        // SAFETY: inside the heap's tables.
        let words = h.memory.as_ref().map(|(_, a, _)| unsafe { a.at.cast::<[u32; 4]>().add(i).read_volatile() });
        let stride = h.strides.as_ref().map(|t| unsafe { t.at.cast::<u32>().add(i).read_volatile() });
        // SAFETY: as above.
        let entry = unsafe { h.entries.add(i).read_volatile() };
        let of = |v: &[AtomicU64]| v[i].load(Ordering::Acquire);
        let (words, stride) = (words.unwrap_or_default(), stride.unwrap_or(0));
        (Slot { entry, words, stride, wrap_id: of(&h.slot_wraps), null_view: of(&h.slot_nulls) }, of(&h.keys))
    }

    fn sync(h: &MetalHeap, records: &[[u32; 8]], how: u8) {
        force(how);
        h.sync_ranges(&[(0, records.len() as u32)], records.as_ptr() as u64, 32);
        force(OFF);
    }

    /// A slot that names a wrap has it noted where a release looks: in the heap's rows or in the process's map. A slot
    /// keeps its typed view in one place alone.
    fn held(h: &MetalHeap, what: &str) {
        let me = h as *const MetalHeap as usize;
        for i in 0..h.count as usize {
            let w = h.slot_wraps[i].load(Ordering::Acquire);
            let chunk = i as u32 >> WRAP_CHUNK_SHIFT;
            if w != 0 {
                let mut chunks = Vec::new();
                h.use_bits.chunks(&uses::Wanted::new(&[w]), &mut chunks);
                let mapped = || {
                    let uses = use_shard(w).lock().unwrap_or_else(|e| e.into_inner());
                    uses.as_ref().and_then(|u| u.get(&w)).is_some_and(|c| c.contains(&(me, chunk)))
                };
                assert!(chunks.contains(&chunk) || mapped(), "{what}, slot {i}: wrap {w} is noted nowhere");
            }
            let own = h.slot_typed[i].load(Ordering::Acquire) != 0;
            let mapped = h.typed_slots.read().unwrap_or_else(|e| e.into_inner()).contains_key(&(i as u32));
            assert!(!(own && mapped), "{what}, slot {i}: two typed views");
            assert_eq!(h.typed_bits[i >> 6].load(Ordering::Acquire) >> (i & 63) & 1 == 1, mapped, "{what}, slot {i}");
        }
    }

    /// Two heaps given the same records over and over, one by each path, stay the same in all a slot holds, while views
    /// change kind, slots are cleared, memory is unwrapped and wrapped again at the same address, and heaps share it.
    #[test]
    fn slots_are_the_same_as_the_general_paths() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        const N: usize = 1024;
        let (Some(general), Some(quick)) = (MetalHeap::new(false, N as u32), MetalHeap::new(false, N as u32)) else {
            println!("SKIPPED slots_are_the_same_as_the_general_paths: no Metal bridge");
            return;
        };
        // The second heap also by its own rows of wraps and its own typed views (`uses`), or the first; or by turns.
        let cases = [(Layout::Whole, 1), (Layout::Steps, 1), (Layout::Slices, 1), (Layout::Steps, 2), (Layout::Slices, 3), (Layout::Whole, 0)];
        for (how, lean) in cases {
            let memory = Memory::new();
            memory.wrap(how);
            let mut d = Dice(0x9e37_79b9_7f4a_7c15);
            let mut records = vec![[0u32; 8]; N];
            let before = counts();
            let same = |what: &str, records: &[[u32; 8]]| {
                for i in 0..N {
                    let (a, b) = (state(&general, i), state(&quick, i));
                    assert!(a.1 == b.1 && a.0.same(&b.0), "{how:?}, {what}, slot {i}, record {:x?}: {a:x?} and {b:x?}", records[i]);
                }
            };
            for round in 0..200 {
                for _ in 0..N / 3 {
                    let at = d.roll(N as u64) as usize;
                    records[at] = if d.roll(12) == 0 { [0; 8] } else { record(&any(&mut d, memory.0)) };
                }
                uses::force(lean == 2 || lean == 3 && round / 3 % 2 == 0);
                sync(&general, &records, OFF);
                uses::force(lean == 1 || lean == 3 && round / 5 % 2 == 0);
                sync(&quick, &records, ON);
                same(&format!("round {round}, lean {lean}"), &records);
                held(&general, &format!("round {round}, lean {lean}"));
                held(&quick, &format!("round {round}, lean {lean}"));
                // Some of it goes and comes back, as a buffer of its own now and at another GPU address; then all of it.
                if round % 10 == 4 && !matches!(how, Layout::Whole) {
                    let at = memory.0 as usize + ((d.roll(SIZE as u64) as usize) & !0xffff);
                    unwrap(at, 1 << 16);
                    // A slot that named a span over the part is cleared until it is made again; one that named a buffer
                    // still there stays. None names what is gone.
                    for i in 0..N {
                        let (a, b) = (state(&general, i), state(&quick, i));
                        let cleared = |s: &(Slot, u64)| s.1 == FORGOTTEN_KEY && (s.0.entry.gpu, s.0.wrap_id) == (0, 0);
                        let lives = |s: &(Slot, u64)| crate::metal::memory::title_address(s.0.wrap_id, s.0.entry.gpu).is_some();
                        let fine = (a.1 == b.1 && a.0.same(&b.0)) || (cleared(&a) && lives(&b)) || (cleared(&b) && lives(&a));
                        assert!(fine, "{how:?}, a part gone, slot {i}: {a:x?} and {b:x?}");
                    }
                    wrap(at, 1 << 16);
                    general.sync_forgotten(records.as_ptr() as u64, 32);
                    quick.sync_forgotten(records.as_ptr() as u64, 32);
                    same("the part back", &records);
                }
                if round % 10 == 9 {
                    unwrap(memory.0 as usize, SIZE);
                    same("all gone", &records);
                    for i in 0..N {
                        let has = state(&quick, i);
                        assert_eq!((has.0.entry.gpu, has.0.wrap_id), (0, 0), "slot {i} names memory that is gone");
                    }
                    memory.wrap(how);
                    general.sync_forgotten(records.as_ptr() as u64, 32);
                    quick.sync_forgotten(records.as_ptr() as u64, 32);
                }
            }
            assert!(counts()[0] - before[0] > 10_000, "few slots came the quick way: {:?}", counts());
            // The switch's own check finds the same, for entries kept and made.
            sync(&general, &vec![[0; 8]; N], OFF);
            let before = counts();
            sync(&general, &records, VERIFY);
            sync(&general, &vec![[0; 8]; N], OFF);
            sync(&general, &records, VERIFY);
            assert_eq!(counts()[2], before[2], "a slot differed");
            assert!(counts()[1] > before[1] + 500);
            uses::force(false);
            // The next layout starts with both heaps empty.
            for h in [&general, &quick] {
                sync(h, &vec![[0; 8]; N], OFF);
            }
        }
    }

    /// Threads write the same slots through both paths while the memory comes and goes: what stands at the end is what
    /// one thread makes of the last records, and no slot names memory that is gone.
    #[test]
    fn racing_syncs_and_unwraps_leave_the_last_record() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        // FAST_RACE=<times>: over and over, for what comes once in hundreds.
        for _ in 0..std::env::var("FAST_RACE").ok().and_then(|v| v.parse().ok()).unwrap_or(1) {
            for how in [Layout::Whole, Layout::Steps, Layout::Slices] {
                race(how);
            }
        }
    }

    fn race(how: Layout) {
        const N: usize = 1024;
        let Some(h) = MetalHeap::new(false, N as u32) else {
            println!("SKIPPED racing_syncs_and_unwraps_leave_the_last_record: no Metal bridge");
            return;
        };
        let memory = Memory::new();
        memory.wrap(how);
        let records: Vec<[AtomicU64; 4]> = (0..N).map(|_| std::array::from_fn(|_| AtomicU64::new(0))).collect();
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            for t in 0..4u64 {
                let (h, records, stop, at) = (&h, &records, &stop, memory.0);
                s.spawn(move || {
                    let mut d = Dice(77 + t);
                    while !stop.load(Ordering::Relaxed) {
                        // A record's 12 bytes are read again under the lock, as the title may write meanwhile.
                        let i = d.roll(N as u64) as usize;
                        let r = record(&any(&mut d, at));
                        records[i][1].store(u64::from(r[2]), Ordering::Relaxed);
                        records[i][0].store(u64::from(r[1]) << 32 | u64::from(r[0]), Ordering::Release);
                        let first = d.roll(N as u64 - 64) as u32;
                        h.sync_ranges(&[(first, first + 64)], records.as_ptr() as u64, 32);
                    }
                });
            }
            let mut d = Dice(5);
            for round in 0..300 {
                force([ON, OFF][round % 2]);
                uses::force(round / 7 % 2 == 0);
                std::thread::sleep(std::time::Duration::from_micros(500 + d.roll(1500)));
                if round % 5 == 4 {
                    unwrap(memory.0 as usize, SIZE);
                    memory.wrap(how);
                }
            }
            stop.store(true, Ordering::Relaxed);
        });
        force(OFF);
        uses::force(false);
        held(&h, "raced");
        let settled: Vec<[u32; 8]> = records
            .iter()
            .map(|r| {
                let (a, b) = (r[0].load(Ordering::Relaxed), r[1].load(Ordering::Relaxed));
                [a as u32, (a >> 32) as u32, b as u32, 0, 0, 0, 0, 0]
            })
            .collect();
        let alone = MetalHeap::new(false, N as u32).unwrap();
        for h in [&h, &alone] {
            h.sync_forgotten(settled.as_ptr() as u64, 32);
            sync(h, &settled, OFF);
            h.sync_forgotten(settled.as_ptr() as u64, 32);
        }
        // An unwrap under way has the GPU write a slot in its order: what the slot will hold is the last write queued.
        let mut queued = HashMap::new();
        for (heap, index, entry, aux, _) in LATE.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if *heap == Arc::as_ptr(&h) as usize {
                let (words, stride) = aux.expect("a buffer view's words");
                queued.insert(*index as usize, (*entry, words, stride));
            }
        }
        assert!(!queued.is_empty(), "no slot was written by way of the GPU: that order is not tested");
        for i in 0..N {
            let (mut has, alone) = (state(&h, i), state(&alone, i));
            assert_eq!(queued.contains_key(&i), h.late_bits[i >> 6].load(Ordering::Acquire) >> (i & 63) & 1 == 1);
            if let Some(&(entry, words, stride)) = queued.get(&i) {
                (has.0.entry, has.0.words, has.0.stride) = (entry, words, stride);
            }
            assert!(has.1 == alone.1 && has.0.same(&alone.0), "{how:?}, slot {i}: {has:x?}, alone {alone:x?}");
        }
    }

    /// A frame's slots as the 91-minute session of 21 December had them: 41,000 slots of records met before, 14,000 of
    /// new ones, in passes of 192, on `FAST_THREADS` threads at once. Prints the median thread time a slot by path.
    #[test]
    #[ignore = "timings only"]
    fn timing() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let threads: usize = std::env::var("FAST_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
        let fresh: u64 = std::env::var("FAST_FRESH").ok().and_then(|v| v.parse().ok()).unwrap_or(25);
        const PASS: usize = 192;
        const PASSES: usize = 280;
        // The title's memory is many wraps; a pass names some of them.
        let wraps: usize = std::env::var("FAST_WRAPS").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
        let memory: Vec<_> = (0..wraps).map(|_| Memory::new()).collect();
        let how = if std::env::var_os("FAST_SLICES").is_some() { Layout::Slices } else { Layout::Whole };
        let _buffers: Vec<_> = memory.iter().map(|m| m.wrap(how)).collect();
        let places: Vec<u64> = memory.iter().map(|m| m.0).collect();
        let heaps: Vec<_> = (0..threads).map(|_| MetalHeap::new(false, PASS as u32 * 8).expect("a Metal bridge")).collect();
        let mut took = [Vec::new(), Vec::new()];
        for frame in 0..40u64 {
            for how in if frame % 2 == 0 { [OFF, ON] } else { [ON, OFF] } {
                force(how);
                let gate = std::sync::Barrier::new(threads);
                let ns: u64 = std::thread::scope(|s| {
                    let each: Vec<_> = heaps
                        .iter()
                        .enumerate()
                        .map(|(t, h)| {
                            let (gate, places) = (&gate, &places);
                            s.spawn(move || {
                                let mut d = Dice(1 + t as u64 + frame * 64);
                                // Whole buffer views only: what both paths take without waiting.
                                let view = |d: &mut Dice, fresh: bool| {
                                    let at = places[d.roll(places.len() as u64) as usize];
                                    let address = at + if fresh { 0x40000 + d.roll(0xb0000 / 16) * 16 } else { d.roll(600) * 256 };
                                    // Whole within its 64 KiB.
                                    let address = if address & 0xffff > 0xefff { address - 0x1000 } else { address };
                                    if d.roll(3) > 0 {
                                        return record(&View::Constant(address, 256 + 16 * d.roll(8) as u32));
                                    }
                                    let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
                                    (resource[0], resource[4]) = (1, 4096);
                                    (desc[1], desc[6], desc[7]) = (1, 16, [4, 12, 32, 112][d.roll(4) as usize]);
                                    (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
                                    record(&View::Placed(false, resource, desc))
                                };
                                let known: Vec<_> = (0..1200).map(|_| view(&mut d, false)).collect();
                                let passes: Vec<Vec<[u32; 8]>> = (0..PASSES)
                                    .map(|_| {
                                        (0..PASS)
                                            .map(|_| if d.roll(100) < fresh { view(&mut d, true) } else { known[d.roll(1200) as usize] })
                                            .collect()
                                    })
                                    .collect();
                                let warm: Vec<_> = known.iter().copied().cycle().take(PASS * 8).collect();
                                h.sync_ranges(&[(0, warm.len() as u32)], warm.as_ptr() as u64, 32);
                                gate.wait();
                                let begin = std::time::Instant::now();
                                for (k, records) in passes.iter().enumerate() {
                                    let first = (k % 8 * PASS) as u32;
                                    let start = records.as_ptr() as u64 - u64::from(first) * 32;
                                    h.sync_ranges(&[(first, first + PASS as u32)], start, 32);
                                }
                                begin.elapsed().as_nanos() as u64
                            })
                        })
                        .collect();
                    each.into_iter().map(|t| t.join().unwrap()).sum()
                });
                took[usize::from(how == ON)].push(ns as f64 / (threads * PASS * PASSES) as f64);
            }
        }
        force(OFF);
        let mid = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() / 4], v[v.len() * 3 / 4])
        };
        let ([a, b], n) = (took.each_mut().map(mid), 54_400.0);
        println!(
            "{threads} threads, {wraps} MiB, {fresh} % new: general {:.1} ns a slot ({:.1} to {:.1}), alone {:.1} ({:.1} to {:.1}); 54,400 slots: {:.2} -> {:.2} ms of thread time",
            a.0, a.1, a.2, b.0, b.1, b.2, a.0 * n / 1e6, b.0 * n / 1e6
        );
    }

    /// The syncs of a city frame in one heap, as the 28 minutes of 23 December had them in the slowest fifth: 84,000 slots
    /// told in 8 takings, two thirds of them plain buffers, the wraps 24,000 of 64 KiB, other threads busy meanwhile. The
    /// wall time a frame, with the wraps noted in the process's map (A) and in the heap's rows (B), by who makes the slots.
    #[test]
    #[ignore = "timings only"]
    fn world() {
        use std::sync::atomic::AtomicBool;
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let of = |name: &str, or: usize| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        let (mib, busy, frames) = (of("WORLD_MIB", 1500), of("WORLD_BUSY", 6), of("WORLD_FRAMES", 24));
        const SLOTS: usize = 1 << 19;
        const TAKING: usize = 10_500;
        let memory: Vec<_> = (0..mib).map(|_| Memory::new()).collect();
        let _: Vec<_> = memory.iter().map(|m| m.wrap(Layout::Slices)).collect();
        let heap = MetalHeap::new(false, SLOTS as u32).expect("a Metal bridge");
        let handles: Vec<u64> = (0..2000).map(crate::metal::mipcard::shown_in_a_test).collect();
        let mut d = Dice(77);
        // One view in two of what the frame writes, near together; the rest of anything.
        let mut view = |d: &mut Dice, frame: usize| {
            let m = if d.roll(2) == 0 { (frame * 3 + d.roll(4) as usize) % mib } else { d.roll(mib as u64) as usize };
            let address = memory[m].0 + (d.roll(16) << 16) + d.roll(0xe000 / 16) * 16;
            let kind = d.roll(100);
            if kind < 4 {
                // A streamed texture, by its handle.
                let at = handles[if d.roll(2) == 0 { d.roll(100) } else { d.roll(2000) } as usize];
                let resource = [3, 0, 0, 0, 64, 0, 64, 1 | 7 << 16, 71, 1, 0, 0, 0, 0];
                let mut desc = [0u32; 16];
                (desc[0], desc[1], desc[2], desc[5]) = (71, 4, 0x1688, 7);
                (desc[10], desc[11]) = (at as u32, (at >> 32) as u32);
                return record(&View::Placed(false, resource, desc));
            }
            if kind < 16 {
                // A texture of 64 by 64, one of 4,000 (12 to a MiB); half of them of 200.
                let t = if d.roll(2) == 0 { d.roll(200) } else { d.roll(4000) } as usize;
                let at = memory[t / 12 % mib].0 + (t as u64 % 12 + 4 << 16);
                let resource = [3, 0, 0, 0, 64, 0, 64, 1 | 1 << 16, 28, 1, 0, 0, 0, 0];
                let mut desc = [0u32; 16];
                (desc[0], desc[1], desc[2], desc[5]) = (28, 4, 0x1688, 1);
                (desc[10], desc[11]) = (at as u32, (at >> 32) as u32);
                return record(&View::Placed(false, resource, desc));
            }
            if kind < 32 {
                let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
                (resource[0], resource[4]) = (1, 4096);
                (desc[0], desc[1], desc[6]) = (41, 1, 64);
                (desc[10], desc[11]) = (memory[m].0 as u32, (memory[m].0 >> 32) as u32);
                return record(&View::Placed(false, resource, desc));
            }
            if d.roll(3) > 0 {
                return record(&View::Constant(address, 256 + 16 * d.roll(8) as u32));
            }
            let (mut resource, mut desc) = ([0u32; 14], [0u32; 16]);
            (resource[0], resource[4]) = (1, 4096);
            (desc[1], desc[6], desc[7]) = (1, 16, [4, 12, 32, 112][d.roll(4) as usize]);
            (desc[10], desc[11]) = (address as u32, (address >> 32) as u32);
            record(&View::Placed(false, resource, desc))
        };
        let mut records = vec![[0u32; 8]; SLOTS];
        let start = records.as_ptr() as u64;
        force(ON);
        let pool = crate::descriptor::pool::Pool::new(4);
        let stop = AtomicBool::new(false);
        let work = AtomicU64::new(0);
        let (look_how, in_sync) = (of("WORLD_LOOK", 9), AtomicU64::new(0));
        std::thread::scope(|s| {
            for k in 0..busy {
                let (stop, work) = (&stop, &work);
                s.spawn(move || {
                    let mut own = vec![k as u64; 1 << 17];
                    let mut d = Dice(9 + k as u64);
                    while !stop.load(Ordering::Relaxed) {
                        for _ in 0..4096 {
                            let at = d.roll(1 << 17) as usize;
                            own[at] = own[at].wrapping_mul(31) ^ d.0;
                        }
                        work.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            // WORLD_LOOK=<0 to 3>: where this thread is while it syncs that way, by the rows, as places of the program.
            let in_sync = &in_sync;
            if look_how < 4 {
                let stop = &stop;
                // SAFETY: a handle to this thread for the one that looks, closed by the end of the process.
                let thread = unsafe { windows_sys::Win32::System::Threading::OpenThread(0x1fffff, 0, windows_sys::Win32::System::Threading::GetCurrentThreadId()) } as usize;
                s.spawn(move || {
                    use windows_sys::Win32::System::{Diagnostics::Debug::*, LibraryLoader::*, Threading::*};
                    #[repr(align(16))]
                    struct Aligned(CONTEXT);
                    // SAFETY: the program's own base.
                    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as u64;
                    let ours = base..base + 0x800_0000;
                    let mut seen: HashMap<u64, u32> = HashMap::new();
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_micros(300));
                        if in_sync.load(Ordering::Relaxed) == 0 {
                            continue;
                        }
                        // SAFETY: the thread outlives the scope; it runs again before anything else is done.
                        unsafe {
                            let mut c: Aligned = std::mem::zeroed();
                            c.0.ContextFlags = CONTEXT_CONTROL_AMD64;
                            SuspendThread(thread as _);
                            let ok = GetThreadContext(thread as _, &mut c.0);
                            ResumeThread(thread as _);
                            if ok != 0 && in_sync.load(Ordering::Relaxed) != 0 {
                                // In a library: what called it, by the first place of the program's on the stack.
                                let caller = std::env::var_os("WORLD_CALLER").filter(|_| !ours.contains(&c.0.Rip));
                                let on_stack = caller.and_then(|_| {
                                    (0..24).map(|i| (c.0.Rsp as *const u64).add(i).read_volatile()).find(|v| ours.contains(v))
                                });
                                *seen.entry(on_stack.unwrap_or(c.0.Rip).wrapping_sub(base)).or_default() += 1;
                            }
                        }
                    }
                    for (at, n) in seen {
                        let mut module = std::ptr::null_mut();
                        let mut name = [0u8; 260];
                        // SAFETY: asks which module holds an address, and its name into our buffer.
                        let len = unsafe {
                            GetModuleHandleExA(6, at.wrapping_add(base) as *const u8, &mut module);
                            GetModuleFileNameA(module, name.as_mut_ptr(), 260)
                        } as usize;
                        let name = std::str::from_utf8(&name[..len]).unwrap_or("").rsplit('\\').next().unwrap_or("");
                        println!("look {:x} {n} {name}", at.wrapping_add(base).wrapping_sub(module as u64));
                    }
                });
            }
            let mut at = 0usize;
            let mut took: [[Vec<f64>; 2]; 4] = Default::default();
            for frame in 0..frames * 8 {
                let (how, b) = (frame / 2 % 4, frame % 2 == 1);
                super::super::uses::force(b);
                let mut ns = 0u64;
                for _ in 0..8 {
                    let (mut ranges, mut n) = (Vec::new(), 0);
                    while n < TAKING {
                        let len = 1 + d.roll(24) as usize;
                        if at + len + 8 > SLOTS {
                            at = 0;
                        }
                        for r in &mut records[at..at + len] {
                            *r = view(&mut d, frame);
                        }
                        ranges.push((at as u32, (at + len) as u32));
                        at += len + d.roll(4) as usize;
                        n += len;
                    }
                    in_sync.store(u64::from(frame >= 16 && how == look_how && b), Ordering::Relaxed);
                    let begin = std::time::Instant::now();
                    match how {
                        0 => heap.sync_ranges(&ranges, start, 32),
                        1 | 2 => {
                            let threads = [2, 4][how - 1];
                            let chunk = ranges.len().div_ceil(threads * 2);
                            if threads == 4 {
                                pool.run(ranges.len().div_ceil(chunk), &|i| {
                                    heap.sync_ranges(&ranges[i * chunk..((i + 1) * chunk).min(ranges.len())], start, 32)
                                });
                            } else {
                                let half = ranges.len() / 2;
                                rayon::join(|| heap.sync_ranges(&ranges[..half], start, 32), || heap.sync_ranges(&ranges[half..], start, 32));
                            }
                        }
                        _ => {
                            use rayon::prelude::*;
                            ranges.par_chunks(ranges.len().div_ceil(6)).for_each(|r| heap.sync_ranges(r, start, 32));
                        }
                    }
                    ns += begin.elapsed().as_nanos() as u64;
                    in_sync.store(0, Ordering::Relaxed);
                }
                in_sync.store(0, Ordering::Relaxed);
                if frame >= 16 {
                    took[how][usize::from(b)].push(ns as f64 / 1e6);
                }
            }
            stop.store(true, Ordering::Relaxed);
            for (how, name) in ["the caller", "2 threads", "pool of 4", "rayon, 6"].into_iter().enumerate() {
                let [a, b] = took[how].each_mut().map(|v| {
                    v.sort_by(f64::total_cmp);
                    (v[v.len() / 2], v[v.len() * 9 / 10])
                });
                println!("{busy} busy, {name}: map {:.2} ms a frame (p90 {:.2}), rows {:.2} ({:.2})", a.0, a.1, b.0, b.1);
            }
        });
        super::super::uses::force(false);
        force(OFF);
    }
}
