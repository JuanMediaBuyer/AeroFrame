//! Streamed textures moved out of nearly empty Metal heaps, so that the heaps go back (`WINMAC_METAL_HEAP_COMPACT=1`,
//! off unless set).
//!
//! A heap is resident whole, whatever of it is used, and is given back only when nothing is in it. The title's small
//! textures live for minutes and its large ones for half of one, so every heap soon holds a few that keep it: 0.4 to
//! 1.0 GiB of a played session's 2 GiB of texture heaps was unused. With the switch the handles' textures are placed in
//! heaps of their own (the others, a tenth of the bytes, cannot be moved), and a thread of this module empties those
//! heaps one by one: where they leave more than [`LEAST_UNUSED`] unused, the one with the least in it takes no more
//! textures, and the textures in it are moved to others that have room.
//!
//! **A move** is a change of the level set that brings no level and drops none ("Changes", [`super`]): a texture of the
//! same levels is made in another heap, the levels are copied on the card, and the handles show the new texture from the
//! drain that records the copies on. All of a name's users move at once, and the store with them. A handle with a change
//! open is left for the next round: its change shows another texture soon. The old texture goes as every replaced one
//! does, when no slot holds it and the GPU has run what could read it.
//!
//! No new heap is made for a move, so none can add to what is resident; where no other heap has room, the heap takes
//! textures again and is left alone for [`LEFT_ALONE`].

use super::*;

/// Unused bytes in all the streamed textures' heaps before one is emptied.
const LEAST_UNUSED: u64 = 96 << 20;
/// Hundredths of a heap in use above which it is not worth emptying.
const BELOW: u64 = 80;
/// What is moved before the thread waits for the time of a frame: bytes, and textures.
const STEP: (u64, usize) = (1 << 20, 8);
#[cfg(windows)]
const FRAME: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 2 } else { 33 });
/// How long a heap that could not be emptied is not tried again.
#[cfg(windows)]
const LEFT_ALONE: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(test)]
pub(crate) static FORCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `WINMAC_METAL_HEAP_COMPACT=1`, with the mip handles; read once.
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if FORCED.load(Relaxed) {
        return true;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| super::on() && std::env::var("WINMAC_METAL_HEAP_COMPACT").is_ok_and(|v| v.trim() == "1"))
}

/// A texture that stands, with who holds it.
struct Standing {
    hosted: Arc<Hosted>,
    /// The store's name for it, if it is the store's.
    name: Option<Name>,
    /// The handles that showed it when it was looked at; none for a kept one.
    handles: Vec<u64>,
}

/// Every texture that handles show or that is kept. The handles' lock is held for a few hundred records at a time.
fn standing() -> Vec<Standing> {
    const AT_ONCE: usize = 512;
    let mut by: HashMap<usize, Standing> = HashMap::new();
    let mut from = 0;
    while with_mips_read(|m| {
        let Some(m) = m else { return false };
        let to = (from + AT_ONCE).min(m.slots.len());
        for (i, slot) in m.slots.iter().enumerate().take(to).skip(from) {
            let Some(r) = &slot.record else { continue };
            let Some((_, _, hosted)) = &r.shown else { continue };
            let s = by.entry(Arc::as_ptr(hosted) as usize).or_insert_with(|| Standing {
                hosted: hosted.clone(),
                name: r.shown_name,
                handles: Vec::new(),
            });
            s.handles.push(handle_of(i as u32, slot.generation));
        }
        from = to;
        to < m.slots.len()
    }) {}
    let mut all: Vec<Standing> = by.into_values().collect();
    with_mips_read(|m| {
        let Some(m) = m else { return };
        all.extend(m.store.kept.values().filter_map(|name| {
            let s = m.store.by_name.get(name)?;
            Some(Standing { hosted: s.hosted.clone(), name: Some(*name), handles: Vec::new() })
        }));
    });
    all
}

/// `new`, a texture like `s`'s, takes its place wherever it is held: its copy and the exchanges are queued. False, with
/// nothing done, where someone else holds it by now or a handle that showed it has a change open or shows another.
fn swap(m: &mut Mips, s: &Standing, new: &Arc<Hosted>) -> bool {
    let holds = |r: &Record| {
        r.loaded.is_none()
            && r.changes.is_empty()
            && r.shown_name == s.name
            && r.shown.as_ref().is_some_and(|(_, _, h)| Arc::ptr_eq(h, &s.hosted))
    };
    if !s.handles.iter().all(|&h| record_ref(m, h).is_ok_and(holds)) {
        return false;
    }
    match s.name {
        // Every user is one of the handles: no other handle, and no open change that found it.
        Some(name) => match m.store.by_name.get_mut(&name) {
            Some(stored) if Arc::ptr_eq(&stored.hosted, &s.hosted) && stored.users as usize == s.handles.len() => {
                stored.hosted = new.clone();
            }
            _ => return false,
        },
        None if s.handles.len() == 1 => {}
        None => return false,
    }
    let mut ops = vec![Op::Copy { from: s.hosted.clone(), into: new.clone(), pieces: new.pieces() }];
    for &h in &s.handles {
        let Ok(r) = record_in(&mut m.slots, h) else { continue };
        let Some((first, shape)) = r.shown.as_ref().map(|(first, shape, _)| (*first, shape.clone())) else { continue };
        exchange(h, r, first, shape.clone(), new.clone(), std::mem::take(&mut ops));
        r.shown = Some((first, shape, new.clone()));
    }
    // A kept one: the copy alone.
    queue(ops);
    true
}

/// Heaps emptied, heaps left alone, textures moved, their bytes, textures someone changed meanwhile: since the start.
static DONE: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The thread, once.
#[cfg(windows)]
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if !on() {
        return;
    }
    STARTED.call_once(|| {
        let made = std::thread::Builder::new().name("winmac heap compact".into()).spawn(run);
        tracing::info!(on = made.is_ok(), "WINMAC_METAL_HEAP_COMPACT=1: streamed textures in heaps of their own, nearly empty ones emptied");
    });
}

#[cfg(windows)]
fn run() {
    use std::time::{Duration, Instant};
    let mut alone = Vec::new();
    let mut said = (Instant::now(), 0);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some(m) = crate::metal::metal() else { continue };
        let found = round(m, LEAST_UNUSED, &mut alone);
        let moved = DONE[2].load(Relaxed);
        if said.0.elapsed().as_secs() >= 30 && moved != said.1 {
            said = (Instant::now(), moved);
            let n = |i: usize| DONE[i].load(Relaxed);
            tracing::info!(
                "streamed textures' heaps (WINMAC_METAL_HEAP_COMPACT): {} MiB, {} used; since the start {} emptied, {} left alone, {} textures moved ({} MiB), {} changed meanwhile",
                found.total >> 20, found.total_used >> 20, n(0), n(1), n(2), n(3) >> 20, n(4),
            );
        }
    }
}

/// Empties a heap, if one is worth it: what was found. `alone`: the heaps that could not be emptied, and since when.
#[cfg(windows)]
fn round(m: &crate::metal::Metal, unused: u64, alone: &mut Vec<(u64, std::time::Instant)>) -> crate::metal::bridge::HeapEmptyArgs {
    alone.retain(|(_, since)| since.elapsed() < LEFT_ALONE);
    let but: Vec<u64> = alone.iter().map(|a| a.0).collect();
    let found = m.heap_to_empty(unused, BELOW, &but);
    if found.heap != 0 {
        let emptied = empty(m);
        m.heap_reopened();
        DONE[usize::from(!emptied)].fetch_add(1, Relaxed);
        if !emptied {
            alone.push((found.heap, std::time::Instant::now()));
        }
    }
    found
}

/// Moves what lies in the heap being emptied, a little a frame. Whether nothing is left in it.
#[cfg(windows)]
fn empty(m: &crate::metal::Metal) -> bool {
    // What came between a look and its moves, and what a change held, goes in the next round.
    for _ in 0..3 {
        let mut all = standing();
        let mut inside: Vec<_> = all.iter().filter_map(|s| s.hosted.made()).collect();
        m.in_heap_to_empty(&mut inside);
        let inside: std::collections::HashSet<_> = inside.into_iter().collect();
        // The others are let go of at once: held here, one replaced meanwhile would stay on the card.
        all.retain(|s| s.hosted.made().is_some_and(|t| inside.contains(&t)));
        let mut step = (0, 0);
        for s in all {
            let Some(new) = s.hosted.moved() else { return false };
            if with_mips(|m| swap(m, &s, &new)) {
                let bytes = new.bytes().unwrap_or(0);
                step = (step.0 + bytes, step.1 + 1);
                DONE[2].fetch_add(1, Relaxed);
                DONE[3].fetch_add(bytes, Relaxed);
            } else {
                DONE[4].fetch_add(1, Relaxed);
            }
            if step.0 >= STEP.0 || step.1 >= STEP.1 {
                step = (0, 0);
                std::thread::sleep(FRAME);
            }
        }
        // The old ones go when the GPU has run what could read them.
        for _ in 0..10 {
            std::thread::sleep(3 * FRAME);
            if m.heap_left() == 0 {
                return true;
            }
        }
    }
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    /// BC1, square: edge and levels, as the title's streamed textures are.
    const SHAPES: [(u32, u32); 4] = [(64, 7), (128, 8), (256, 9), (512, 10)];
    const SEEDS: u32 = 12;

    fn desc(shape: usize) -> [u32; 14] {
        let (edge, levels) = SHAPES[shape];
        [3, 0, 0, 0, edge, 0, edge, 1 | levels << 16, 71, 1, 0, 0, 0, 0]
    }

    fn next(state: &mut u64) -> u32 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        (*state >> 20) as u32
    }

    /// Lands bytes `from..to` of the image that `seed` names in the open change of `handle`.
    fn land(handle: u64, seed: u32, from: u64, to: u64) {
        if !wants_reads(handle) {
            return issued(handle);
        }
        let at = read_into(handle, from, to - from) as usize;
        issued(handle);
        for (i, word) in (from / 4..to / 4).enumerate() {
            let v = ((word as u32) ^ seed.wrapping_mul(0x9e37_79b9)).wrapping_mul(0x85eb_ca6b) ^ seed;
            // SAFETY: `read_into` gave `to - from` bytes that wait for this read.
            unsafe { (at as *mut u32).add(i).write_unaligned(v) };
        }
        landed(destination(at, (to - from) as usize), true);
    }

    #[derive(Clone, Copy)]
    struct Held {
        handle: u64,
        shape: usize,
        seed: u32,
        first: u32,
    }

    /// `own`: a number for its content (the seed follows from it), or none.
    fn made(shape: usize, seed: u32, first: u32, own: Option<u32>) -> Held {
        let d = desc(shape);
        let size = mipcard::placed_layout(&d).unwrap().size;
        let content = own.map(|own| Content { path: 0x7e57_0000 + shape as u32, index: own * SEEDS + seed });
        let range = Range { kind: Kind::InPlace, texinfo: 0x1000, class: 7, desc: d, first, size, cpu_read: false, shifted: false, content };
        let handle = hand_out(&range);
        land(handle, seed, 0, size);
        Held { handle, shape, seed, first }
    }

    /// The submissions of a run: what is queued goes to the GPU, presents pass, and what is done with is released.
    struct Submits {
        staging: VecDeque<(u64, Vec<crate::metal::texture::Staging>)>,
        last: u64,
    }

    impl Submits {
        fn one(&mut self, m: &crate::metal::Metal) {
            let mut stream = crate::metal::Stream::default();
            let staging = mipcard::drain(&mut stream);
            let _ = crate::descriptor::metal::take_late(&mut stream);
            if !stream.is_empty() {
                self.last = m.submit(&mut stream).expect("submit");
                self.staging.push_back((self.last, staging));
            }
            while self.staging.front().is_some_and(|(serial, _)| *serial <= m.completed()) {
                self.staging.pop_front();
            }
            crate::frame::advance_for_test();
            crate::metal::memory::reap(crate::frame::current(), self.last);
            while crate::metal::memory::let_some_go() {}
        }

        fn settle(&mut self, m: &crate::metal::Metal) {
            for _ in 0..12 {
                self.one(m);
                m.wait(self.last, Duration::from_secs(5));
            }
        }
    }

    /// The bytes of every level each handle's slots would show, read back from the card.
    fn read_back(m: &crate::metal::Metal, held: &[Held]) -> Vec<Vec<Vec<u8>>> {
        const LEN: usize = 4 << 20;
        let out = m.new_buffer(LEN).expect("a buffer");
        let mut all = Vec::new();
        for some in held.chunks(LEN / (192 << 10)) {
            let mut stream = crate::metal::Stream::default();
            let (mut at, mut places) = (0u64, Vec::new());
            for h in some {
                let (t, first, own) = mipcard::levels_in_a_test(h.handle);
                let (edge, levels) = SHAPES[h.shape];
                assert_eq!(first, h.first, "the level it shows from");
                places.push((h.first..levels).map(|level| {
                    let texels = (edge >> level).max(1);
                    let blocks = u64::from(texels.div_ceil(4));
                    let place = (at, blocks * blocks * 8);
                    stream.download(t, level - own, 0, [0; 3], [texels, texels, 1], out.handle, at, blocks * 8, place.1);
                    at = (at + place.1).next_multiple_of(256);
                    place
                }).collect::<Vec<_>>());
            }
            let serial = m.submit(&mut stream).expect("submit");
            assert!(m.wait(serial, Duration::from_secs(10)) >= serial);
            // SAFETY: `LEN` bytes of ours, and the GPU is done with them.
            let bytes = unsafe { std::slice::from_raw_parts(out.cpu as *const u8, LEN) };
            all.extend(places.iter().map(|p| p.iter().map(|&(at, len)| bytes[at as usize..][..len as usize].to_vec()).collect::<Vec<_>>()));
        }
        all
    }

    /// Thousands of handles of real sizes come, change and go on two threads while their heaps are emptied under them:
    /// every handle left shows its own bytes in every level, and the heaps hold less than they did.
    #[test]
    fn moved_textures_keep_their_bytes_while_handles_come_and_go() {
        let name = "moved_textures_keep_their_bytes_while_handles_come_and_go";
        let _queue = super::super::tests::QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(m) = crate::metal::metal() else { return println!("SKIPPED {name}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)") };
        FORCED.store(true, Relaxed);
        let mut submits = Submits { staging: VecDeque::new(), last: 0 };
        // What each content is when nothing moved.
        let plain: Vec<Held> = (0..SHAPES.len()).flat_map(|shape| (0..SEEDS).map(move |seed| made(shape, seed, 0, None))).collect();
        submits.settle(m);
        let reference = read_back(m, &plain);
        assert!(reference.iter().enumerate().all(|(i, r)| reference[..i].iter().all(|o| o[0] != r[0])), "the contents differ");
        plain.iter().for_each(|h| release(h.handle));

        let bytes = || { let f = m.heap_to_empty(u64::MAX, BELOW, &[]); (f.total, f.total_used) };
        let seconds = std::env::var("WINMAC_TEST_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
        let (stop, churned) = (AtomicBool::new(false), AtomicU64::new(0));
        let before: Vec<u64> = DONE.iter().map(|n| n.load(Relaxed)).collect();
        let (mut held, looks) = std::thread::scope(|s| {
            let churn: Vec<_> = (0..2u64).map(|thread| {
                let (stop, churned) = (&stop, &churned);
                s.spawn(move || {
                    let (mut state, mut held) = (0x1234_5678_9abc ^ thread << 40, Vec::<Held>::new());
                    let mut most = 1500;
                    while !stop.load(Relaxed) {
                        let r = next(&mut state);
                        let at = next(&mut state) as usize % held.len().max(1);
                        if r % 1000 == 0 {
                            // A place left: most go, and few come for a while.
                            most = if most == 1500 { 400 } else { 1500 };
                        }
                        if held.len() < most && (r / 1000) % 3 != 0 {
                            let shape = [0, 0, 1, 1, 1, 2, 2, 3][next(&mut state) as usize % 8];
                            let own = next(&mut state) % 600;
                            held.push(made(shape, next(&mut state) % SEEDS, 0, (own % 3 != 0).then_some(own)));
                        } else if !held.is_empty() && (held.len() > most || (r / 1000) % 3 == 0) {
                            release(held.swap_remove(at).handle);
                        } else if let Some(h) = held.get_mut(at) {
                            // Its finest level goes, or comes back.
                            let (_, end) = place(&mipcard::placed_layout(&desc(h.shape)).unwrap(), 0, 0);
                            h.first ^= 1;
                            set_levels(h.handle, h.first);
                            if h.first == 1 { issued(h.handle) } else { land(h.handle, h.seed, 0, end) }
                        }
                        churned.fetch_add(1, Relaxed);
                        std::thread::sleep(Duration::from_micros(300));
                    }
                    held
                })
            }).collect();
            let mover = s.spawn(|| {
                let (mut alone, mut looks) = (Vec::new(), Vec::new());
                while !stop.load(Relaxed) {
                    let f = round(m, 8 << 20, &mut alone);
                    looks.push((f.total, f.total_used));
                    // Heaps that filled up meanwhile are tried again here.
                    alone.truncate(1);
                    std::thread::sleep(Duration::from_millis(5));
                }
                looks
            });
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_secs(seconds) {
                submits.one(m);
                std::thread::sleep(Duration::from_millis(2));
            }
            stop.store(true, Relaxed);
            // The mover may wait for the GPU to be done with what it moved.
            while !mover.is_finished() {
                submits.one(m);
                std::thread::sleep(Duration::from_millis(2));
            }
            (churn.into_iter().flat_map(|t| t.join().expect("the handles' thread")).collect::<Vec<_>>(), mover.join().expect("the mover"))
        });
        submits.settle(m);
        let n: Vec<u64> = DONE.iter().zip(&before).map(|(n, b)| n.load(Relaxed) - b).collect();
        println!(
            "{} changes, {} handles left; {} heaps emptied, {} left alone, {} textures moved ({} MiB), {} changed meanwhile; unused MiB {:?}",
            churned.load(Relaxed), held.len(), n[0], n[1], n[2], n[3] >> 20, n[4],
            looks.iter().step_by((looks.len() / 12).max(1)).map(|l| (l.0 - l.1) >> 20).collect::<Vec<_>>(),
        );
        let check = |held: &[Held], when: &str| {
            for (h, bytes) in held.iter().zip(read_back(m, held)) {
                let r = &reference[h.shape * SEEDS as usize + h.seed as usize];
                for (level, b) in (h.first..).zip(&bytes) {
                    assert!(*b == r[level as usize], "{when}: a texture of {} with seed {}: level {level} is not its own", SHAPES[h.shape].0, h.seed);
                }
            }
        };
        check(&held, "after the run");
        assert!(n[0] > 0 && n[2] > 50, "nothing was moved");

        // What is left, with four fifths gone and nothing coming: emptied until it is not worth it.
        for h in held.split_off(held.len() / 5) {
            release(h.handle);
        }
        with_mips(|m| while m.store.drop_oldest(0).is_some() {});
        submits.settle(m);
        let (before, mut alone) = (bytes(), Vec::new());
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                for _ in 0..200 {
                    if round(m, 16 << 20, &mut alone).heap == 0 { break }
                }
                done.store(true, Relaxed);
            });
            while !done.load(Relaxed) {
                submits.one(m);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        submits.settle(m);
        let after = bytes();
        println!("with a fifth left: {} MiB of heaps with {} used, then {} with {}", before.0 >> 20, before.1 >> 20, after.0 >> 20, after.1 >> 20);
        check(&held, "after the heaps were emptied");
        assert!(after.0 - after.1 <= 32 << 20 || after.0 * 2 <= before.0, "the heaps still hold {} MiB unused", (after.0 - after.1) >> 20);
        held.iter().for_each(|h| release(h.handle));
        FORCED.store(false, Relaxed);
        assert_eq!(m.errors(), 0);
    }
}
