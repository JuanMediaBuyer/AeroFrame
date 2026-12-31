//! mac: the card side of the mip handles (`crate::mips`,
//! `WINMAC_MIPS_ON_CARD`), written for Metal. The
//! order it keeps is `crate::mips`'s ("Order").
//!
//! **A change's texture** ([`Hosted`]): a Metal texture of the levels from
//! the change's first on (`crate::metal::texture::for_handle`), with no title
//! memory behind it: no write-watch tracker, no checksum, never refreshed,
//! never resized, not in the table by memory. Made by the first that needs
//! it (the detiling of a read on a storage worker, or the drain).
//!
//! **The registry** by handle: the texture shown, and the heap slots made at
//! the handle. A handle shows nothing until the drain that records its
//! first exchange; a slot made before that is null and is written at that
//! drain. A slot made between a later completion and its drain gets the
//! texture shown before.
//!
//! **The drain** ([`drain`], on the submit thread, ahead of the frame's
//! lists and ahead of `crate::descriptor::metal::take_late` in the same
//! stream): the uploads and card copies in the order queued, and at each
//! exchange the slots showing the handle are given their new entries late,
//! written by the GPU after those copies. Work the GPU already has reads
//! the old entry and the old texture, which each slot held until now and
//! the late entry holds until the GPU has run it; lists submitted after
//! read the new one, filled ahead of them. This is what the earlier own
//! attempt (`WINMAC_METAL_TEX_VIEW_LEVELS`) lacked.

use crate::quick_hash::QuickMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use winmac_formats::texture::{Dimension, Layout};

#[cfg(windows)]
use super::Stream;
#[cfg(windows)]
use super::texture::{MetalTexture, Staging};
#[cfg(windows)]
use crate::mips::Op;
use crate::resource::ResourceDesc;

/// A placed resource description as it is compared: words 1 and 13 are
/// struct padding where the title leaves stack values.
pub(crate) fn desc_key(desc: &[u32; 14]) -> [u32; 14] {
    let mut key = *desc;
    key[1] = 0;
    key[13] = 0;
    key
}

/// The first level a placed texture's view shows:
/// every view kind with levels has it in the same word, and the title's
/// rewrite after a mip swap writes it into each.
pub(crate) fn first_mip(view: &[u32]) -> u32 {
    match *view {
        [_, 4 | 5 | 8 | 9 | 10, _, _, first, ..] => first.min(15),
        _ => 0,
    }
}

fn resource_desc(key: &[u32; 14]) -> ResourceDesc {
    // SAFETY: 56 bytes in the description's layout.
    unsafe { key.as_ptr().cast::<ResourceDesc>().read_unaligned() }
}

/// The console layout of plane 0 of a texture of description `desc`
/// (words); none for a buffer or a description the layout library does not
/// know.
pub(crate) fn placed_layout(desc: &[u32; 14]) -> Option<Layout> {
    let d = resource_desc(desc);
    if d.dimension == 1 {
        return None;
    }
    Some(crate::resource::texture_layout(&d)?.planes.first()?.layout.clone())
}

/// A handle's texture of one description from one first level: the full
/// description's console layout, which says where a read's levels lie.
pub(crate) struct Shape {
    layout: Layout,
    key: [u32; 14],
    first: u32,
}

impl Shape {
    pub(crate) fn layout(&self) -> &Layout {
        &self.layout
    }
}

type Shapes = QuickMap<([u32; 14], u32), Option<Arc<Shape>>>;
static SHAPES: Mutex<Option<Shapes>> = Mutex::new(None);

/// The shape of a mip handle's texture of description `key` that holds the
/// levels from `first` on; none where the layout library does not know the
/// description, or it has no such level. One per description and level for
/// the run (the title has a few hundred classes).
pub(crate) fn handle_shape(key: &[u32; 14], first: u32) -> Option<Arc<Shape>> {
    let mut shapes = SHAPES.lock().unwrap_or_else(|e| e.into_inner());
    shapes
        .get_or_insert_with(QuickMap::default)
        .entry((*key, first))
        .or_insert_with(|| {
            let layout = placed_layout(key)?;
            (first < layout.desc.mips).then(|| Arc::new(Shape { layout, key: *key, first }))
        })
        .clone()
}

/// A change's texture: the levels from `first` on of the description `key`.
pub(crate) struct Hosted {
    key: [u32; 14],
    first: u32,
    mips: u32,
    /// Array slices (1 for a volume, whose depth is `depth`).
    slices: u32,
    width: u32,
    height: u32,
    depth: u32,
    /// The bytes of its levels as they are uploaded.
    bytes: u64,
    #[cfg(windows)]
    texture: OnceLock<Option<Arc<MetalTexture>>>,
    /// A drain has recorded an exchange to it, and with that the uploads and copies that fill it ([`shows_at_once`]).
    filled: std::sync::atomic::AtomicBool,
}

static MADE: AtomicU64 = AtomicU64::new(0);
static MADE_BYTES: AtomicU64 = AtomicU64::new(0);
static GONE: AtomicU64 = AtomicU64::new(0);
static GONE_BYTES: AtomicU64 = AtomicU64::new(0);
static NOT_MADE: AtomicU64 = AtomicU64::new(0);

impl Hosted {
    /// A texture of `shape`, not made yet.
    pub(crate) fn for_handle(shape: &Shape) -> Option<Arc<Hosted>> {
        let l = &shape.layout;
        let three_d = l.desc.dimension == Dimension::Tex3d;
        let slices = if three_d { 1 } else { l.slices };
        let bytes: u64 = (shape.first..l.desc.mips)
            .map(|level| {
                let m = &l.mips[level as usize];
                u64::from(m.width)
                    * u64::from(l.desc.element_bytes)
                    * u64::from(m.height)
                    * u64::from(l.subresource_depth(level))
                    * u64::from(slices)
            })
            .sum();
        Some(Arc::new(Hosted {
            key: shape.key,
            first: shape.first,
            mips: l.desc.mips,
            slices,
            width: l.desc.width,
            height: l.desc.height,
            depth: if three_d { l.desc.depth.max(1) } else { 1 },
            bytes,
            #[cfg(windows)]
            texture: OnceLock::new(),
            filled: Default::default(),
        }))
    }

    /// Whether it holds title level `level` of slice `slice`.
    pub(crate) fn holds(&self, level: u32, slice: u32) -> bool {
        level >= self.first && level < self.mips && slice < self.slices
    }

    /// The texels of title level `level`, `depth` slices deep.
    pub(crate) fn texels(&self, level: u32, depth: u32) -> [u32; 3] {
        [(self.width >> level).max(1), (self.height >> level).max(1), depth.max(1)]
    }

    /// The Metal texture, made here if it is not yet; none: Metal made none.
    #[cfg(windows)]
    pub(crate) fn texture(&self) -> Option<&Arc<MetalTexture>> {
        self.texture
            .get_or_init(|| {
                let made = super::texture::for_handle(&resource_desc(&self.key), self.first).map(Arc::new);
                match &made {
                    Some(_) => {
                        MADE.fetch_add(1, Relaxed);
                        MADE_BYTES.fetch_add(self.bytes, Relaxed);
                    }
                    None => {
                        NOT_MADE.fetch_add(1, Relaxed);
                    }
                }
                made
            })
            .as_ref()
    }

    /// A texture like it, made at once in another heap that is there (`crate::mips::compact`); none: no such has room.
    #[cfg(windows)]
    pub(crate) fn moved(&self) -> Option<Arc<Hosted>> {
        let made = super::texture::for_handle_moved(&resource_desc(&self.key), self.first)?;
        MADE.fetch_add(1, Relaxed);
        MADE_BYTES.fetch_add(self.bytes, Relaxed);
        Some(Arc::new(Hosted { texture: OnceLock::from(Some(Arc::new(made))), filled: Default::default(), ..*self }))
    }

    /// The Metal texture's handle, if it is made.
    #[cfg(windows)]
    pub(crate) fn made(&self) -> Option<super::Handle> {
        self.texture.get()?.as_ref().map(|t| t.handle)
    }

    /// Every level and slice it holds, by title level.
    pub(crate) fn pieces(&self) -> Vec<(u32, u32)> {
        (self.first..self.mips).flat_map(|level| (0..self.slices).map(move |slice| (level, slice))).collect()
    }

    /// Whether Metal was asked for it and made none.
    pub(crate) fn unmade(&self) -> bool {
        #[cfg(windows)]
        { matches!(self.texture.get(), Some(None)) }
        #[cfg(not(windows))]
        { false }
    }

    /// Its bytes on the card; none for one Metal did not make.
    pub(crate) fn bytes(&self) -> Option<u64> {
        (!self.unmade()).then_some(self.bytes)
    }
}

#[cfg(windows)]
impl Drop for Hosted {
    fn drop(&mut self) {
        if matches!(self.texture.get(), Some(Some(_))) {
            GONE.fetch_add(1, Relaxed);
            GONE_BYTES.fetch_add(self.bytes, Relaxed);
        }
    }
}

/// Hide finer levels retained by a shrink, preserving the requested end.
pub(crate) fn visible_levels(level: u32, levels: u32, first: u32) -> (u32, u32) {
    (level.max(first), levels.saturating_sub(first.saturating_sub(level)).max(1))
}

#[test]
fn a_reused_chain_hides_dropped_levels() {
    assert_eq!(visible_levels(0, 6, 2), (2, 4));
    assert_eq!(visible_levels(0, 1, 2), (2, 1));
    assert_eq!(visible_levels(3, 2, 2), (3, 2));
}

/// A heap slot made at a handle: the record key it was made from and its
/// view (resource description, view description with the handle).
type Slot = (u64, [u32; 14], [u32; 16]);

#[derive(Default)]
struct Entry {
    shown: Option<(Arc<Hosted>, u32)>,
    /// mac: the frame (plus one) a slot was first made null at this handle while it showed nothing; 0: none.
    first_null: u64,
    /// mac: which texture of the title's the handle's levels are (its mip file's path hash and texinfo index), 0
    /// when it has no name: two handles with the same are two level sets of one texture.
    ident: u64,
    /// By heap (its address) and index.
    slots: QuickMap<(usize, u32), Slot>,
    /// Exchanges queued for it that no drain has taken.
    queued: u32,
}

/// In parts by handle, each with a lock and a line of its own: every slot made at a handle takes its part's, on every
/// thread of a heap sync at once (some 3,000 a frame in a city). No two are held together.
#[repr(align(128))]
struct Part(Mutex<Option<QuickMap<u64, Entry>>>);
const PARTS: usize = 64;
static REGISTRY: [Part; PARTS] = [const { Part(Mutex::new(None)) }; PARTS];
/// Held as well, as the registry's one lock was, while `WINMAC_METAL_LEAN_SYNC` is off: its turns are compared with that.
#[cfg(windows)]
static WHOLE: Mutex<()> = Mutex::new(());

/// mac: by [`Entry::ident`], the handle that last began showing a texture of it. Taken under a part's lock
/// or alone, never the other way round.
static BY_IDENT: Mutex<Option<QuickMap<u64, u64>>> = Mutex::new(None);

fn with_by_ident<R>(f: impl FnOnce(&mut QuickMap<u64, u64>) -> R) -> R {
    f(BY_IDENT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(QuickMap::default))
}

fn with_registry<R>(handle: u64, f: impl FnOnce(&mut QuickMap<u64, Entry>) -> R) -> R {
    #[cfg(windows)]
    let _whole = (!crate::descriptor::metal::uses::on()).then(|| WHOLE.lock().unwrap_or_else(|e| e.into_inner()));
    // A handle's low bits count up as handles are made.
    let Part(part) = &REGISTRY[handle as usize & (PARTS - 1)];
    f(part.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(QuickMap::default))
}

/// `handle` is handed out: known from here on, showing nothing, so that a
/// slot made at it before its first exchange is noted and written then.
pub(crate) fn handle_made(handle: u64, ident: u64) {
    with_registry(handle, |r| {
        r.entry(handle).or_default().ident = ident;
    });
}

/// `hosted` will be `handle`'s texture at the drain that takes its exchange (`crate::mips`, `exchange`, under the queue's
/// lock, with the exchange's op queued behind it): the drain does it ([`drain`]), so that no slot is made at a texture
/// whose copies are not recorded yet.
pub(crate) fn handle_shows(handle: u64) {
    if at_once() {
        with_registry(handle, |r| {
            if let Some(e) = r.get_mut(&handle) {
                e.queued += 1;
            }
        });
    }
}

/// `WINMAC_MIPS_AT_ONCE=1` (read once; off unless set): see [`shows_at_once`].
fn at_once() -> bool {
    #[cfg(test)]
    match AT_ONCE_FORCED.load(Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("WINMAC_MIPS_AT_ONCE").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("WINMAC_MIPS_AT_ONCE=1: a new handle whose texture is on the card already shows it with no work of a submission");
        }
        on
    })
}

#[cfg(test)]
static AT_ONCE_FORCED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static AT_ONCE: AtomicU64 = AtomicU64::new(0);

/// `WINMAC_MIPS_AT_ONCE=1`: `handle` shows `hosted` from now on, without an exchange for the submit thread; false: it
/// must be queued.
///
/// The title lets go of all its streamed textures at times and asks for the same ones again: some twenty thousand
/// handles, each answered from a kept texture, whose exchanges one submission then made with the frame waiting (six
/// frames of 107 to 178 ms in three hours, 30 December 2026). A drain is needed for two things only: to record what fills
/// the texture ahead of what reads it, and to write the slots again that were made while the handle showed nothing. So
/// not where the texture is `filled` (its uploads and copies are in the stream of an earlier drain, and lists with new
/// slots are submitted after that, as for a slot made after any exchange), the handle has shown nothing and has no slot,
/// and nothing of its own is queued that would come after this. All of it is looked at under the lock a slot is noted
/// under: a slot comes before, and the exchange is queued, or after, and finds the texture.
pub(crate) fn shows_at_once(handle: u64, first: u32, hosted: &Arc<Hosted>) -> bool {
    if !at_once() || !hosted.filled.load(std::sync::atomic::Ordering::Acquire) {
        return false;
    }
    let done = with_registry(handle, |r| {
        let Some(e) = r.get_mut(&handle).filter(|e| e.shown.is_none() && e.slots.is_empty() && e.queued == 0) else { return false };
        e.shown = Some((hosted.clone(), first));
        if e.ident != 0 {
            with_by_ident(|b| b.insert(e.ident, handle));
        }
        true
    });
    if done {
        AT_ONCE.fetch_add(1, Relaxed);
    }
    done
}

/// `handle` is released: it shows nothing, and its slots are forgotten
/// (each keeps the texture it shows until the title writes it again).
pub(crate) fn handle_released(handle: u64) {
    let gone = with_registry(handle, |r| {
        let gone = r.remove(&handle);
        if let Some(e) = &gone
            && e.ident != 0
        {
            with_by_ident(|b| {
                if b.get(&e.ident) == Some(&handle) {
                    b.remove(&e.ident);
                }
            });
        }
        gone
    });
    drop(gone);
}

/// mac: a slot was made null at `handle` because it shows nothing yet (black until its first exchange).
pub(crate) fn note_null(handle: u64) {
    with_registry(handle, |r| {
        if let Some(e) = r.get_mut(&handle)
            && e.first_null == 0
        {
            e.first_null = crate::frame::current() + 1;
        }
    });
}

/// mac: handles that first showed a texture after slots were made null at them, by the frames from the first
/// such slot to the exchange: 0, 1, 2-3, 4-15, 16 and more.
static NULL_WAITS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn note_null_wait(frames: u64) {
    let bucket = match frames {
        0 => 0,
        1 => 1,
        2..=3 => 2,
        4..=15 => 3,
        _ => 4,
    };
    NULL_WAITS[bucket].fetch_add(1, Relaxed);
}

/// mac: [`NULL_WAITS`] since the last call.
pub(crate) fn take_null_waits() -> [u64; 5] {
    std::array::from_fn(|i| NULL_WAITS[i].swap(0, Relaxed))
}

/// mac: the texture `handle` shows now (none before its first exchange) and its [`Entry::ident`]. With `stand_in`,
/// a handle that shows none yet gets the texture another handle of the same texture of the title's shows (another
/// level set of it), and says so (the third value).
#[cfg(windows)]
pub(crate) fn shown_and_ident(handle: u64, stand_in: bool) -> (Option<(Arc<MetalTexture>, u32)>, u64, bool) {
    let own = with_registry(handle, |r| r.get(&handle).map(|e| (e.visible(), e.ident)));
    or_stand_in(handle, own, stand_in)
}

/// What [`shown_and_ident`] says of `own`, what `handle` itself shows and its ident; `None`: it is not known.
#[cfg(windows)]
fn or_stand_in(handle: u64, own: Option<(Option<(Arc<MetalTexture>, u32)>, u64)>, stand_in: bool) -> (Option<(Arc<MetalTexture>, u32)>, u64, bool) {
    let (shown, ident) = own.unwrap_or_default();
    if shown.is_some() || !stand_in || ident == 0 {
        return (shown, ident, false);
    }
    // The other handle's part is locked with no other held; what it shows by then is as good.
    let other = with_by_ident(|b| b.get(&ident).copied()).filter(|&o| o != handle);
    let t = other.and_then(|o| with_registry(o, |r| r.get(&o)?.visible()));
    let stood = t.is_some();
    (t, ident, stood)
}

impl Entry {
    /// The texture it shows, and the first level where that is not the texture's own.
    #[cfg(windows)]
    fn visible(&self) -> Option<(Arc<MetalTexture>, u32)> {
        let (h, first) = self.shown.as_ref()?;
        Some((h.texture()?.clone(), if *first > h.first { *first } else { 0 }))
    }
}

/// [`slot_made`] and [`shown_and_ident`] in one visit: the slot is noted before what it is given is read, as with the two,
/// and an exchange comes before both or finds the slot.
#[cfg(windows)]
pub(crate) fn slot_made_shows(
    handle: u64,
    heap: usize,
    index: u32,
    key: u64,
    resource: &[u32; 14],
    desc: &[u32; 16],
    stand_in: bool,
) -> (Option<(Arc<MetalTexture>, u32)>, u64, bool) {
    let own = with_registry(handle, |r| {
        r.get_mut(&handle).map(|e| {
            e.slots.insert((heap, index), (key, *resource, *desc));
            (e.visible(), e.ident)
        })
    });
    or_stand_in(handle, own, stand_in)
}

/// Slot `index` of the heap at `heap` was made from record `key` as the view
/// `(resource, desc)` of `handle`: written again when the handle's texture
/// changes.
pub(crate) fn slot_made(handle: u64, heap: usize, index: u32, key: u64, resource: &[u32; 14], desc: &[u32; 16]) {
    with_registry(handle, |r| {
        if let Some(e) = r.get_mut(&handle) {
            e.slots.insert((heap, index), (key, *resource, *desc));
        }
    });
}

/// Frames between two lines.
const LINE_FRAMES: u64 = 600;
static LINE_AT: AtomicU64 = AtomicU64::new(0);

/// Records what waits for the handles (`crate::mips::take`) into `stream`,
/// in order: uploads, card copies, and at each exchange the late entries of
/// the slots showing the handle (queued for `take_late`, which the caller
/// runs on the same stream after this). The staging memory to keep until
/// the GPU ran the stream.
#[cfg(windows)]
pub(crate) fn drain(stream: &mut Stream) -> Vec<Staging> {
    let frame = crate::frame::current();
    let last = LINE_AT.load(Relaxed);
    if frame >= last + LINE_FRAMES && LINE_AT.compare_exchange(last, frame, Relaxed, Relaxed).is_ok() {
        crate::mips::line(frame - last);
    }
    crate::mips::submission();
    static LIMIT: OnceLock<std::time::Duration> = OnceLock::new();
    let limit = *LIMIT.get_or_init(|| {
        let ms = std::env::var("WINMAC_MIPS_DRAIN_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        std::time::Duration::from_millis(ms)
    });
    if limit.is_zero() {
        return record(stream, crate::mips::take());
    }

    // Submissions are serialized by the queue. Workers append to OPS while
    // we record, so never hold its lock across texture or descriptor work.
    static BUDGET: Mutex<Budget> = Mutex::new(Budget::new());
    let mut budget = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let start = std::time::Instant::now();
    if !budget.begin(frame, limit, start) {
        return Vec::new();
    }
    let mut ops = crate::mips::take().into_iter();
    let staging = record(stream, std::iter::from_fn(|| {
        if ops.len() == 0 || !budget.allow(start.elapsed(), limit) {
            return None;
        }
        ops.next()
    }));
    budget.finish(start.elapsed(), ops.len());
    if ops.len() != 0 {
        DEFERRED.fetch_add(ops.len() as u64, Relaxed);
        crate::mips::put_back(ops.collect());
    }
    staging
}

static DEFERRED: AtomicU64 = AtomicU64::new(0);

/// Charge CPU encoding time across all submissions in a frame. Always
/// finish the previous tail first, even if it exceeds the next allowance.
/// During loading, presents can stop. Reopen after 50 ms in that case.
struct Budget {
    frame: u64,
    since: Option<std::time::Instant>,
    spent: std::time::Duration,
    owed: usize,
}

impl Budget {
    const fn new() -> Self {
        Self { frame: 0, since: None, spent: std::time::Duration::ZERO, owed: 0 }
    }

    fn begin(&mut self, frame: u64, limit: std::time::Duration, now: std::time::Instant) -> bool {
        if self.frame != frame || self.since.is_none_or(|t| now.duration_since(t).as_millis() >= 50) {
            self.frame = frame;
            self.since = Some(now);
            self.spent = std::time::Duration::ZERO;
        }
        self.spent < limit
    }

    fn allow(&mut self, elapsed: std::time::Duration, limit: std::time::Duration) -> bool {
        if self.owed > 0 {
            self.owed -= 1;
            true
        } else {
            self.spent + elapsed < limit
        }
    }

    fn finish(&mut self, elapsed: std::time::Duration, remaining: usize) {
        self.spent += elapsed;
        self.owed = remaining;
    }
}

#[cfg(windows)]
fn record(stream: &mut Stream, ops: impl IntoIterator<Item = Op>) -> Vec<Staging> {
    let mut staging = Vec::new();
    let mut remade = 0u64;
    for op in ops {
        match op {
            Op::Upload { into, buffer, staging: memory, pieces } => {
                if let Some(t) = into.texture() {
                    for p in &pieces {
                        stream.upload(buffer, p.offset, p.row, p.image, t.handle, p.level - into.first, p.slice, [0; 3], p.size);
                    }
                }
                staging.push(memory);
            }
            Op::Copy { from, into, pieces } => {
                if let (Some(a), Some(b)) = (from.texture(), into.texture()) {
                    for (level, slice) in pieces {
                        let size = into.texels(level, into.depth >> level);
                        stream.copy_texture((a.handle, level - from.first, slice), [0; 3], size, (b.handle, level - into.first, slice), [0; 3]);
                    }
                }
            }
            Op::Shows { handle, first, hosted } => {
                // Made here if no read needed it (a change of kept levels
                // alone), so that the slots find it.
                let _ = hosted.texture();
                // What fills it is in the stream, ahead of this.
                hosted.filled.store(true, std::sync::atomic::Ordering::Release);
                let slots: Vec<((usize, u32), Slot)> = with_registry(handle, |r| match r.get_mut(&handle) {
                    // Released since: nothing shows it.
                    None => Vec::new(),
                    Some(e) => {
                        e.queued = e.queued.saturating_sub(1);
                        if e.shown.is_none() && e.first_null != 0 {
                            note_null_wait(crate::frame::current().saturating_sub(e.first_null - 1));
                        }
                        if e.ident != 0 {
                            with_by_ident(|b| b.insert(e.ident, handle));
                        }
                        e.shown = Some((hosted, first));
                        e.slots.iter().map(|(&at, &slot)| (at, slot)).collect()
                    }
                });
                // Outside the registry's lock: a making takes its heap's
                // stripe lock, then the registry's ([`shown`], [`slot_made`]).
                let (made_now, stale) = crate::descriptor::metal::remake_mip_batch(&slots);
                remade += made_now;
                if !stale.is_empty() {
                    with_registry(handle, |r| {
                        if let Some(e) = r.get_mut(&handle) {
                            for at in &stale {
                                e.slots.remove(at);
                            }
                        }
                    });
                }
            }
        }
    }
    if remade > 0 {
        crate::mips::remade(remade);
    }
    staging
}

/// For the line: the handles' textures made and gone since the start.
pub(crate) fn figures() -> String {
    let (made, gone) = (MADE.load(Relaxed), GONE.load(Relaxed));
    let (made_bytes, gone_bytes) = (MADE_BYTES.load(Relaxed), GONE_BYTES.load(Relaxed));
    format!(
        "the handles' textures since the start: {made} made, {gone} gone, {} standing with {:.1} MiB; Metal made none for {}, mip operations deferred {}, handles that showed a texture at once {}",
        made.saturating_sub(gone),
        made_bytes.saturating_sub(gone_bytes) as f64 / (1 << 20) as f64,
        NOT_MADE.load(Relaxed),
        DEFERRED.load(Relaxed),
        AT_ONCE.load(Relaxed),
    )
}

/// Diagnostics: `WINMAC_MIPS_VIEW_FLOOR=<n>` (read once; unset or 0: none), the finest title level a view of a
/// handle shows (`crate::descriptor::metal`, the placed arm).
pub(crate) fn view_floor() -> u32 {
    static FLOOR: OnceLock<u32> = OnceLock::new();
    *FLOOR.get_or_init(|| std::env::var("WINMAC_MIPS_VIEW_FLOOR").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// mac: the handle a texture's ident names is forgotten with it, and only by it.
    #[test]
    fn a_released_handle_leaves_the_ident_map_only_for_itself() {
        let (a, b, ident) = (0x7_1000_0001_u64, 0x7_1000_0002_u64, 0x8000_00ab_0000_0003_u64);
        handle_made(a, ident);
        handle_made(b, ident);
        with_by_ident(|m| m.insert(ident, b));
        handle_released(a);
        assert_eq!(with_by_ident(|m| m.get(&ident).copied()), Some(b), "another handle's release leaves it");
        handle_released(b);
        assert_eq!(with_by_ident(|m| m.get(&ident).copied()), None, "its own release forgets it");
        assert!(with_registry(b, |r| !r.contains_key(&b)));
        #[cfg(windows)]
        {
            let (shown, id, stood) = shown_and_ident(b, true);
            assert!(shown.is_none() && id == 0 && !stood, "a released handle shows nothing");
        }
    }

    /// Slots are made at handles on many threads while exchanges come: each slot is given the texture an exchange shows
    /// or is among those the exchange writes again, with one lock for all handles, with a part's, and as turns change.
    #[cfg(windows)]
    #[test]
    fn a_slot_made_beside_an_exchange_ends_at_the_new_texture() {
        const HANDLES: u32 = 40;
        const ROUNDS: usize = 40;
        if crate::metal::metal().is_none() {
            println!("SKIPPED a_slot_made_beside_an_exchange_ends_at_the_new_texture: no Metal bridge");
            return;
        }
        let handles: Vec<u64> = (0..HANDLES).map(|n| shown_in_a_test(0x50_0000 + n)).collect();
        let texture = |h: u64| with_registry(h, |r| r[&h].shown.as_ref().unwrap().0.clone());
        let before: Vec<Arc<Hosted>> = handles.iter().map(|&h| texture(h)).collect();
        let after: Vec<Arc<Hosted>> = (0..HANDLES).map(|n| texture(shown_in_a_test(0x51_0000 + n))).collect();
        for round in 0..ROUNDS {
            crate::descriptor::metal::uses::force(round % 2 == 0);
            let seen: Vec<Vec<(u32, usize)>> = std::thread::scope(|s| {
                let made: Vec<_> = (0..4u32)
                    .map(|t| {
                        let handles = &handles;
                        s.spawn(move || {
                            let mut seen = Vec::new();
                            for i in 0..HANDLES * 4 {
                                let (at, index) = ((i % HANDLES) as usize, t << 16 | i);
                                let h = handles[at];
                                let (shown, ..) = if (i + t) % 3 == 0 {
                                    slot_made(h, 1, index, 5, &[0; 14], &[0; 16]);
                                    shown_and_ident(h, true)
                                } else {
                                    slot_made_shows(h, 1, index, 5, &[0; 14], &[0; 16], true)
                                };
                                seen.push((index, Arc::as_ptr(&shown.expect("shown since before").0) as usize));
                            }
                            seen
                        })
                    })
                    .collect();
                if round % 5 == 4 {
                    crate::descriptor::metal::uses::force(round % 2 != 0);
                }
                // The exchanges: what each finds noted is written again, so it ends at the new texture.
                let again: Vec<Vec<u32>> = handles
                    .iter()
                    .zip(&after)
                    .map(|(&h, new)| {
                        with_registry(h, |r| {
                            let e = r.get_mut(&h).unwrap();
                            e.shown = Some((new.clone(), 0));
                            e.slots.keys().map(|&(_, index)| index).collect()
                        })
                    })
                    .collect();
                let seen: Vec<_> = made.into_iter().map(|t| t.join().unwrap()).collect();
                for (index, texture) in seen.iter().flatten() {
                    let at = (index & 0xffff) as usize % HANDLES as usize;
                    let new = Arc::as_ptr(after[at].texture().unwrap()) as usize;
                    assert!(*texture == new || again[at].contains(index), "round {round}: slot {index:x} keeps the old texture");
                }
                seen
            });
            assert_eq!(seen.iter().map(Vec::len).sum::<usize>(), 4 * 4 * HANDLES as usize);
            for (&h, old) in handles.iter().zip(&before) {
                with_registry(h, |r| {
                    let e = r.get_mut(&h).unwrap();
                    assert_eq!(e.slots.len(), 16, "every slot is noted once");
                    (e.shown, e.slots) = (Some((old.clone(), 0)), QuickMap::default());
                });
            }
        }
        crate::descriptor::metal::uses::force(false);
        for n in 0..HANDLES {
            handle_released(handles[n as usize]);
            handle_released(crate::mips::handle_of(0x51_0000 + n, 9));
        }
    }

    /// A new handle shows a texture that is on the card already with nothing queued; one that a drain has something to do
    /// for waits for it as before, and what is queued for a handle is never passed.
    #[cfg(windows)]
    #[test]
    fn a_new_handle_shows_a_filled_texture_at_once() {
        let _queue = crate::mips::tests::QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if crate::metal::metal().is_none() {
            return println!("SKIPPED a_new_handle_shows_a_filled_texture_at_once: no Metal bridge");
        }
        AT_ONCE_FORCED.store(2, Relaxed);
        let desc = [3, 0, 0, 0, 64, 0, 64, 1 | 7 << 16, 71, 1, 0, 0, 0, 0];
        let shape = handle_shape(&desc, 0).unwrap();
        let hosted = || Hosted::for_handle(&shape).unwrap();
        let new = |n: u32| {
            let h = crate::mips::handle_of(0x52_0000 + n, 9);
            handle_made(h, 0);
            h
        };
        let shows = |h: u64, t: &Arc<Hosted>| with_registry(h, |r| r[&h].shown.as_ref().is_some_and(|(s, _)| Arc::ptr_eq(s, t)));
        let (a, b) = (hosted(), hosted());
        let first = new(0);
        assert!(!shows_at_once(first, 0, &a), "nothing has filled it yet");
        handle_shows(first);
        record(&mut Stream::default(), [Op::Shows { handle: first, first: 0, hosted: a.clone() }]);
        assert!(shows(first, &a));
        // Filled: the next one needs no drain. A handle that shows one has it exchanged by a drain.
        let second = new(1);
        assert!(shows_at_once(second, 0, &a) && shows(second, &a));
        assert!(!shows_at_once(second, 0, &a), "it shows one");
        // A slot made before is written again by a drain.
        let noted = new(2);
        slot_made(noted, 1, 7, 5, &[0; 14], &[0; 16]);
        assert!(!shows_at_once(noted, 0, &a));
        // What is queued for it first comes first.
        let queued = new(3);
        handle_shows(queued);
        assert!(!shows_at_once(queued, 0, &a));
        record(&mut Stream::default(), [Op::Shows { handle: queued, first: 0, hosted: b.clone() }]);
        assert!(shows(queued, &b) && with_registry(queued, |r| r[&queued].queued == 0));
        // A moved one is not filled until its copy is recorded; a released handle shows nothing.
        let moved = Hosted { texture: OnceLock::new(), filled: Default::default(), ..*a };
        assert!(!shows_at_once(new(4), 0, &Arc::new(moved)));
        handle_released(second);
        assert!(!shows_at_once(second, 0, &a));
        AT_ONCE_FORCED.store(1, Relaxed);
        assert!(!shows_at_once(new(5), 0, &a), "off");
        // What it saves: a set of handles let go of and asked for again.
        for on in [1, 2] {
            const N: u32 = 17_000;
            AT_ONCE_FORCED.store(on, Relaxed);
            let handles: Vec<u64> = (0..N).map(|n| new(0x1000 + n)).collect();
            let ops: Vec<Op> = handles.iter().filter(|&&h| !shows_at_once(h, 0, &a)).map(|&h| Op::Shows { handle: h, first: 0, hosted: a.clone() }).collect();
            let (n, t) = (ops.len(), std::time::Instant::now());
            record(&mut Stream::default(), ops);
            println!("at once {}: {n} exchanges for the drain, {:.2} ms", on == 2, t.elapsed().as_secs_f64() * 1e3);
            assert!(handles.iter().all(|&h| shows(h, &a)));
            handles.into_iter().for_each(handle_released);
        }
        AT_ONCE_FORCED.store(0, Relaxed);
        for n in 0..6 {
            handle_released(crate::mips::handle_of(0x52_0000 + n, 9));
        }
    }

    /// mac: how long handles stayed null, by bucket.
    #[test]
    fn null_waits_are_bucketed_by_frames() {
        let _ = take_null_waits();
        for frames in [0, 1, 2, 3, 4, 15, 16, 900] {
            note_null_wait(frames);
        }
        let w = take_null_waits();
        // Other tests may add to the counts meanwhile: at least these.
        assert!(w[0] >= 1 && w[1] >= 1 && w[2] >= 2 && w[3] >= 2 && w[4] >= 2, "{w:?}");
    }
}

/// For tests: the texture `handle` shows, the first title level it shows and the first one the texture has.
#[cfg(all(test, windows))]
pub(crate) fn levels_in_a_test(handle: u64) -> (super::Handle, u32, u32) {
    with_registry(handle, |r| {
        let (hosted, first) = r[&handle].shown.as_ref().expect("a handle shows its texture");
        (hosted.made().expect("a Metal texture"), *first, hosted.first)
    })
}

/// For tests: handle number `n` of the title's, showing a texture of its own of 64 by 64.
#[cfg(all(test, windows))]
pub(crate) fn shown_in_a_test(n: u32) -> u64 {
    let handle = crate::mips::handle_of(n, 9);
    let desc = [3, 0, 0, 0, 64, 0, 64, 1 | 7 << 16, 71, 1, 0, 0, 0, 0];
    let shape = handle_shape(&desc, 0).expect("the layout library knows BC1");
    let hosted = Hosted::for_handle(&shape).expect("a texture");
    handle_made(handle, 0);
    hosted.texture().expect("a Metal texture");
    with_registry(handle, |r| r.get_mut(&handle).unwrap().shown = Some((hosted, 0)));
    handle
}

#[test]
fn mip_budget_spans_submissions_and_guarantees_progress() {
    use std::time::{Duration, Instant};
    let ms = Duration::from_millis;
    let now = Instant::now();
    let mut b = Budget::new();
    assert!(b.begin(0, ms(4), now));
    b.finish(ms(3), 0);
    assert!(b.begin(0, ms(4), now + ms(5)));
    assert!(!b.allow(ms(1), ms(4)));
    b.finish(ms(1), 2);
    assert!(!b.begin(0, ms(4), now + ms(8)));
    assert!(b.begin(1, ms(4), now + ms(16)));
    assert!(b.allow(ms(5), ms(4)));
    assert!(b.allow(ms(6), ms(4)));
    assert!(!b.allow(ms(7), ms(4)));
    b.finish(ms(7), 1);
    assert!(!b.begin(1, ms(4), now + ms(30)));
    assert!(b.begin(1, ms(4), now + ms(66)));
    assert!(b.allow(ms(5), ms(4)));
}
