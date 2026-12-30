use super::*;

/// One at a time: they share [`BOARD`].
static ALONE: Mutex<()> = Mutex::new(());

const RGBA8_UNORM: u32 = 28;

/// `n` square textures of `side` texels, one after the other in a write-watched pool of the title's.
pub(in super::super) struct Bench {
    pool: usize,
    pub(in super::super) each: usize,
    pub(in super::super) texs: Vec<Arc<MetalTexture>>,
    out: *mut u8,
    wrapped: crate::metal::Wrapped,
}

// SAFETY: `out` is only read by `same`, after the GPU wrote it.
unsafe impl Sync for Bench {}

impl Bench {
    pub(in super::super) fn new(n: usize, side: u32) -> Option<Self> {
        let m = crate::metal::metal()?;
        let res = crate::resource::test_texture(u64::from(side), side, RGBA8_UNORM, 1);
        let (_, desc) = crate::resource::texture_memory(res).expect("test texture desc");
        let each = (side * side * 4) as usize;
        let pool = crate::watch::tests::pool((n * each).div_ceil(1 << 16));
        // SAFETY: the pool's memory.
        unsafe { std::slice::from_raw_parts_mut(pool as *mut u8, n * each) }.iter_mut().enumerate().for_each(|(i, b)| *b = (i * 7 % 251) as u8);
        let texs = (0..n).map(|i| Arc::new(make(pool + i * each, &desc, 0, None).expect("Metal texture"))).collect();
        let whole = each.next_multiple_of(1 << 16);
        // SAFETY: a fresh allocation of ours.
        let out = unsafe { VirtualAlloc(std::ptr::null(), whole, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast::<u8>();
        assert!(!out.is_null());
        Some(Self { pool, each, texs, out, wrapped: m.wrap(out, whole).expect("wrapped") })
    }

    pub(in super::super) fn memory(&self, i: usize) -> &[u8] {
        // SAFETY: the pool's memory; the caller is its only writer.
        unsafe { std::slice::from_raw_parts((self.pool + i * self.each) as *const u8, self.each) }
    }

    pub(in super::super) fn write(&self, i: usize, at: usize, value: u8) {
        // SAFETY: a byte of texture `i`.
        unsafe { ((self.pool + i * self.each + at % self.each) as *mut u8).write_volatile(value) };
    }

    /// The refresh of a frame's first submission, for these textures.
    fn refresh(&self, frame: u64, stream: &mut Stream) -> (Vec<usize>, Option<Staging>) {
        let (mut cmds, mut batch, mut uploaded) = (Vec::new(), StagingBatch::default(), Vec::new());
        for (i, t) in self.texs.iter().enumerate() {
            let before = cmds.len();
            if let Some(dw) = t.take_dirty(frame) {
                dw.tex.detile_dirty(&dw, &mut cmds, &mut batch);
            }
            if cmds.len() > before {
                uploaded.push(i);
            }
        }
        for c in cmds {
            stream.upload(c.buf, c.offset, c.row, c.image, c.tex, c.mip, c.slice, c.origin, c.size);
        }
        (uploaded, batch.finish())
    }

    pub(in super::super) fn run(&self, stream: &mut Stream) {
        if !stream.is_empty() {
            let m = crate::metal::metal().unwrap();
            let serial = m.submit(stream).expect("submit");
            assert!(m.wait(serial, Duration::from_secs(5)) >= serial);
        }
    }

    /// The Metal texture holds the title's texels.
    pub(in super::super) fn same(&self, i: usize) -> bool {
        let side = self.texs[i].width;
        let mut s = Stream::default();
        s.download(self.texs[i].handle, 0, 0, [0; 3], [side, side, 1], self.wrapped.handle, 0, u64::from(side) * 4, self.each as u64);
        self.run(&mut s);
        // SAFETY: `out` holds a texture.
        (unsafe { std::slice::from_raw_parts(self.out, self.each) }) == self.memory(i)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        crate::metal::metal().unwrap().release(self.wrapped.handle);
        self.texs.clear();
        // SAFETY: ours, no longer used.
        unsafe { VirtualFree(self.out.cast(), 0, MEM_RELEASE) };
        crate::watch::tests::free(self.pool);
    }
}

pub(in super::super) fn alone() -> MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

macro_rules! bench {
    ($name:literal, $n:expr, $side:expr) => {
        match Bench::new($n, $side) {
            Some(b) => b,
            None => return println!("SKIPPED {}: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)", $name),
        }
    };
}

#[test]
fn a_pass_is_due_some_way_before_the_next_refresh() {
    let start = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(due(start, None, Duration::ZERO), None, "nothing is known yet");
    let ([first, second], gap) = due(start + ms(40), Some(start), Duration::ZERO).unwrap();
    assert_eq!(gap, ms(40));
    assert!(first > start + ms(61) && first < start + ms(63), "22 of 40 ms after it");
    assert!(second > start + ms(73) && second < start + ms(75), "and 34");
    // After a long frame the shorter one before counts: early costs a second look, late is no gain.
    let ([_, second], gap) = due(start + ms(90), Some(start), ms(40)).unwrap();
    assert_eq!(gap, ms(90));
    assert!(second < start + ms(125));
    assert_eq!(due(start + ms(400), Some(start), ms(400)), None, "a pause is no frame");
}

#[test]
fn a_pass_starts_when_due_and_never_beside_a_submission() {
    let b = Board::new();
    b.refreshed(Instant::now(), false);
    b.refreshed(Instant::now(), false);
    assert_eq!(b.plan().step, Step::Idle, "off: none is planned");
    b.refreshed(Instant::now(), true);
    assert!(matches!(b.plan().step, Step::Due(_)));
    let hold = b.quiet().1;
    assert!(matches!(b.plan().step, Step::Due(_)), "a submission leaves it due");
    assert_eq!(b.plan().holds, 1, "and none starts before that is done");
    drop(hold);
    assert_eq!(b.plan().holds, 0);
    b.next();
    assert_eq!(b.plan().step, Step::Running);
    b.done(Found::default());
    assert!(matches!(b.plan().step, Step::Due(_)), "the frame's second pass");
    b.next();
    b.done(Found::default());
    assert_eq!(b.plan().step, Step::Idle, "and no third");
    // A refresh while a pass runs: the frame's own two come after it.
    b.refreshed(Instant::now(), true);
    b.next();
    b.refreshed(Instant::now(), true);
    assert_eq!(b.plan().step, Step::Running);
    b.done(Found::default());
    assert!(matches!(b.plan().step, Step::Due(_)));
    assert_eq!(b.plan().more.len(), 1);
}

#[test]
fn what_a_pass_read_is_not_read_again_and_what_is_written_after_it_is() {
    let _alone = alone();
    let b = bench!("what_a_pass_read_is_not_read_again_and_what_is_written_after_it_is", 3, 64);
    let go = AtomicBool::new(false);
    // What a pass over them uploads, recorded.
    let read = |s: &mut Stream| {
        let found = pass(b.texs.clone(), &go);
        let n = found.cmds.len();
        BOARD.done(found);
        let taken = collect(s);
        (n, taken)
    };
    let mut s = Stream::default();
    let (n, first) = read(&mut s);
    assert_eq!(n, 3, "never uploaded: all of them");
    b.write(1, 5000, 0xa5);
    let (uploaded, staging) = b.refresh(1, &mut s);
    assert_eq!(uploaded, [1], "the one written since, alone");
    b.run(&mut s);
    assert!((0..3).all(|i| b.same(i)));
    drop((first, staging));
    assert_eq!(read(&mut Stream::default()).0, 0, "nothing changed");
    // Written, read by a pass, written again: both uploads, the later one last.
    b.write(2, 100, 1);
    let mut s = Stream::default();
    let (n, ahead) = read(&mut s);
    assert_eq!(n, 1);
    b.write(2, 100, 2);
    let (uploaded, staging) = b.refresh(2, &mut s);
    assert_eq!(uploaded, [2]);
    b.run(&mut s);
    assert!(b.same(2));
    drop((ahead, staging));
}

#[test]
fn a_pass_told_to_stop_leaves_the_rest_to_the_refresh() {
    let _alone = alone();
    let b = bench!("a_pass_told_to_stop_leaves_the_rest_to_the_refresh", 2, 64);
    assert!(pass(b.texs.clone(), &AtomicBool::new(true)).of.is_empty());
    let mut s = Stream::default();
    let (uploaded, staging) = b.refresh(1, &mut s);
    assert_eq!(uploaded, [0, 1]);
    b.run(&mut s);
    assert!(b.same(0) && b.same(1));
    drop(staging);
}

#[test]
fn a_texture_the_gpu_writes_and_one_a_view_widened_are_left_alone() {
    let _alone = alone();
    let b = bench!("a_texture_the_gpu_writes_and_one_a_view_widened_are_left_alone", 2, 64);
    b.texs[0].gpu_written.store(true, Ordering::Relaxed);
    b.texs[1].needs_mip_upload.store(true, Ordering::Release);
    assert!(pass(b.texs.clone(), &AtomicBool::new(false)).of.is_empty());
    assert!(b.texs[1].needs_mip_upload.load(Ordering::Acquire), "for the refresh");
}

/// Passes run at any moment of a frame against a title that writes, copies from its textures and submits: after every
/// submission the GPU holds what the memory held at it.
#[test]
fn the_gpu_holds_the_memory_at_every_submission_whatever_a_pass_was_doing() {
    let _alone = alone();
    let b = bench!("the_gpu_holds_the_memory_at_every_submission_whatever_a_pass_was_doing", 6, 256);
    let end = AtomicBool::new(false);
    let passes = AtomicUsize::new(0);
    let mut wrong: Vec<(u64, usize)> = Vec::new();
    std::thread::scope(|scope| {
        let passing = scope.spawn(|| {
            while !end.load(Ordering::Relaxed) {
                BOARD.next();
                let found = pass(b.texs.clone(), &BOARD.stop);
                passes.fetch_add(usize::from(!found.of.is_empty()), Ordering::Relaxed);
                BOARD.done(found);
            }
        });
        let mut r = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r >> 11) as usize % n
        };
        // An assertion in here would wait for the pass thread for ever: what is wrong is told after it.
        for frame in 1..=150u64 {
            let mut lists: Vec<(Stream, Option<Staging>)> = Vec::new();
            for _ in 0..next(60) {
                b.write(next(6), next(1 << 18), next(256) as u8);
                match next(24) {
                    // A list that copies from a texture brings it up to date itself.
                    0 => {
                        let mut s = Stream::default();
                        let staging = b.texs[next(6)].refresh_now(frame, &mut s);
                        lists.push((s, staging));
                    }
                    1 => std::thread::sleep(Duration::from_micros(next(400) as u64)),
                    _ => {}
                }
            }
            let mut s = Stream::default();
            let ahead = collect(&mut s);
            let (_, staging) = b.refresh(frame, &mut s);
            BOARD.refreshed(Instant::now(), true);
            b.run(&mut s);
            for (mut list, staging) in lists {
                b.run(&mut list);
                drop(staging);
            }
            drop((ahead, staging));
            if frame % 5 == 0 {
                // Every page written once more, then a submission: what an older list put there is gone.
                (0..6).for_each(|i| (0..4).for_each(|p| b.write(i, p << 16, b.memory(i)[p << 16] ^ 1)));
                let mut s = Stream::default();
                let ahead = collect(&mut s);
                let (_, staging) = b.refresh(frame + 1000, &mut s);
                b.run(&mut s);
                wrong.extend((0..6).filter(|&i| !b.same(i)).map(|i| (frame, i)));
                drop((ahead, staging));
            }
        }
        end.store(true, Ordering::Relaxed);
        last_turn(&passing);
    });
    drop(collect(&mut Stream::default()));
    assert!(wrong.is_empty(), "frame and texture: {wrong:?}");
    assert!(passes.load(Ordering::Relaxed) > 20, "passes ran: {}", passes.load(Ordering::Relaxed));
}

/// The pass thread waits for a turn: refreshes give it one until it is gone.
fn last_turn(passing: &std::thread::ScopedJoinHandle<'_, ()>) {
    while !passing.is_finished() {
        BOARD.refreshed(Instant::now(), true);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Frames of 25 ms in which other threads write 12 textures at scattered times, beside eight busy ones: how long the
/// submission's part takes without and with passes, in turns.
/// `tools/macos/test-wine.sh --release -p winmac-gpu --lib ahead_of_the_submission -- --ignored --nocapture`
#[test]
#[ignore = "a timing"]
fn time_a_submission_with_and_without_passes_ahead_of_the_submission() {
    let _alone = alone();
    let b = bench!("time_a_submission_with_and_without_passes_ahead_of_the_submission", 48, 512);
    let end = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let mut x = 1u64;
                while !end.load(Ordering::Relaxed) {
                    // Recording jobs: 3 ms of work, 1 ms of waiting.
                    let began = Instant::now();
                    while began.elapsed() < Duration::from_millis(3) {
                        (0..500).for_each(|i| x = std::hint::black_box(x.rotate_left(7) ^ i));
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
        }
        let passing = scope.spawn(|| {
            loop {
                BOARD.next();
                if end.load(Ordering::Relaxed) {
                    return BOARD.done(Found::default());
                }
                let found = pass(b.texs.clone(), &BOARD.stop);
                BOARD.done(found);
            }
        });
        let mut times = [Vec::new(), Vec::new()];
        let mut uploaded = [0usize; 2];
        for frame in 0..800u64 {
            let on = matches!(frame / 40 % 4, 1 | 2);
            for step in 0..12u64 {
                let i = ((frame * 12 + step) % 48) as usize;
                (0..16).for_each(|p| b.write(i, p << 16 | 64, (frame + p as u64) as u8));
                std::thread::sleep(Duration::from_millis(2));
            }
            let began = Instant::now();
            let mut s = Stream::default();
            let ahead = collect(&mut s);
            let mut work = Vec::new();
            b.texs.iter().for_each(|t| work.extend(t.take_dirty(frame + 1)));
            let left = work.len();
            // As the refresh does it.
            let way = match (on, work.iter().map(near::bytes).sum::<usize>() <= 768 << 10) {
                (false, _) => near::Way::Pool,
                (true, true) => near::Way::Alone,
                (true, false) => near::Way::Shared,
            };
            let staging = detile_as(way, work, &mut s);
            let took = began.elapsed();
            if frame % 40 >= 4 {
                times[usize::from(on)].push(took.as_secs_f64() * 1e3);
                uploaded[usize::from(on)] += left;
            }
            BOARD.refreshed(Instant::now(), on);
            b.run(&mut s);
            drop((ahead, staging));
        }
        end.store(true, Ordering::Relaxed);
        last_turn(&passing);
        for (name, (t, n)) in ["off", "on"].iter().zip(times.iter_mut().zip(uploaded)) {
            t.sort_unstable_by(f64::total_cmp);
            let mean = t.iter().sum::<f64>() / t.len() as f64;
            println!("ahead {name}: submission's part {mean:.3} ms, median {:.3}, P95 {:.3}; {:.1} textures left to it", t[t.len() / 2], t[t.len() * 95 / 100], n as f64 / t.len() as f64);
        }
        println!("{}", line(1.0).unwrap_or_default());
    });
    drop(collect(&mut Stream::default()));
}
