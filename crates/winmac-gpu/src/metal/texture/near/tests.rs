use std::time::{Duration, Instant};

use super::super::ahead::tests::{Bench, alone};
use super::*;

const WAYS: [Way; 3] = [Way::Pool, Way::Shared, Way::Alone];

#[test]
fn parts_are_balanced_and_hold_each_texture_once() {
    let costs = [5, 900, 64, 64, 1, 300, 300, 299, 0, 2];
    let parts = shares(&costs, 3);
    let mut all: Vec<usize> = parts.iter().flatten().copied().collect();
    all.sort_unstable();
    assert_eq!(all, (0..costs.len()).collect::<Vec<_>>());
    let loads: Vec<usize> = parts.iter().map(|p| p.iter().map(|&at| costs[at]).sum()).collect();
    assert_eq!(*loads.iter().max().unwrap(), 900, "the large one stands alone: {loads:?}");
    assert_eq!(shares(&[7], 1), [[0]]);
}

#[test]
fn a_reading_wakes_no_more_helpers_than_it_has_bytes_for() {
    const MIB: usize = 1 << 20;
    for (bytes, most, parts) in [(ALONE + 1, 8, 2), (2 * MIB, 8, 4), (3 * MIB + 1, 8, 7), (64 * MIB, 8, 8), (64 * MIB, 3, 3), (MIB, 2, 2)] {
        assert_eq!(parts_of(bytes, most), parts, "{bytes} bytes, at most {most}");
    }
}

/// Small, odd and large levels: the same bytes as in one go, whoever does the bands.
#[test]
fn a_level_in_bands_is_the_level() {
    for (width, height) in [(512u32, 512u32), (1024, 700), (1024, 1024), (2048, 1090)] {
        use winmac_formats::texture::{Desc, Dimension, Swizzle};
        let desc = Desc { dimension: Dimension::Tex2d, width, height, depth: 1, mips: 1, element_bytes: 4, block: 1, samples: 1, swizzle: Swizzle::SW_64KB_S };
        let layout = Layout::new(&desc).expect("a layout");
        let tiled: Vec<u8> = (0..layout.size as usize).map(|i| (i * 31 % 253) as u8).collect();
        let row = width as usize * 4;
        let mut expected = vec![0u8; row * height as usize];
        layout.detile(&tiled, 0, 0, &mut expected, row, row * height as usize).unwrap();
        for _ in 0..20 {
            let mut found = vec![0xeeu8; expected.len()];
            level(&layout, &tiled, (0, 0), &mut found, row, height).unwrap();
            assert!(found == expected, "{width}x{height}");
        }
    }
}

fn work_of(b: &Bench, frame: u64) -> Vec<DirtyWork> {
    b.texs.iter().filter_map(|t| t.take_dirty(frame)).collect()
}

/// Whoever reads them, the GPU holds the memory afterwards; and little work is done by the thread itself.
#[test]
fn every_way_uploads_the_same() {
    let _alone = alone();
    let Some(b) = Bench::new(7, 256) else {
        return println!("SKIPPED every_way_uploads_the_same: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
    };
    line(1.0);
    let mut frame = 0;
    for way in WAYS {
        for changed in [7usize, 3, 1] {
            frame += 1;
            if frame > 1 {
                (0..changed).for_each(|i| b.write(i * 2 % 7, 70_000 * (i + 1), (frame * 16 + i as u64) as u8));
            }
            let work = work_of(&b, frame);
            assert_eq!(work.len(), if frame == 1 { 7 } else { changed });
            let read: usize = work.iter().map(bytes).sum();
            assert_eq!(read, if frame == 1 { 7 * b.each } else { changed << 16 });
            let mut s = Stream::default();
            let staging = detile_as(way, work, &mut s);
            b.run(&mut s);
            assert!((0..7).all(|i| b.same(i)), "{way:?}, {changed} changed");
            drop(staging);
        }
    }
    let said = line(1.0).expect("counted");
    assert!(said.contains(" 9.00 times, 33.0 textures (7.0 for the first time)"), "{said}");
    assert_eq!(line(1.0), None);
}

/// A turn's line has its own frames alone, those with many textures apart, and not the first moment's.
#[test]
fn a_turns_uploads_are_told_apart_from_its_streaming_frames() {
    let mut cost = Cost::default();
    let ms = |n: u64| Duration::from_millis(n);
    let (mut at, mut upload, mut read) = (0, 0, 0);
    let mut lines = Vec::new();
    // Three turns of 40 frames of 30 ms, every fourth frame with 12 textures and 3 ms of uploads for 1; the second at half.
    for n in 0..121u64 {
        let turn = (n / 40) as u32;
        let (many, b) = (n % 4 == 3, turn == 1);
        lines.extend(cost.frame((turn < 3).then_some((turn, b)), ms(at), upload, read));
        at += if many { 42 } else { 30 };
        upload += if many { 3_000_000 } else { 1_000_000 } / if b { 2 } else { 1 };
        read += if many { 12 } else { 9 };
    }
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("near uploads: turn 0 side A: "), "{}", lines[0]);
    assert!(lines[0].ends_with("with 10 textures to read or more, 3.000 ms of uploads, 42.000 ms a frame"), "{}", lines[0]);
    assert!(lines[1].starts_with("near uploads: turn 1 side B: ") && lines[1].contains("more, 1.500 ms of uploads, 42.000"), "{}", lines[1]);
    assert!(cost.frame(None, ms(at), upload, read).is_none(), "outside the turns nothing is kept");
}

/// A frame's refresh as in play (13 textures with a page written over with the same bytes, 8 changed; twice that in the
/// heavy one) beside threads that record: how long the submission waits in each way, taking turns frame by frame.
/// `t-ros.exe --ignored --nocapture time_a_frames_refresh_in_each_way`
#[test]
#[ignore = "a timing"]
fn time_a_frames_refresh_in_each_way() {
    let _alone = alone();
    let b = Bench::new(64, 512).expect("a Metal bridge");
    let pages = |i: usize| [1usize, 1, 4, 4, 4, 8, 16, 16][i % 8];
    let end = AtomicBool::new(false);
    // The submit thread's place in play: before the title's threads and the helpers.
    // SAFETY: this thread's own pseudo handle.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut s = Stream::default();
    let first = detile_as(Way::Pool, work_of(&b, 1), &mut s);
    b.run(&mut s);
    drop(first);
    std::thread::scope(|scope| {
        // 14: more threads that want a core than there are cores, as in the slow windows of a session.
        for busy in [0usize, 5, 9, 14] {
            end.store(false, Ordering::Relaxed);
            let threads: Vec<_> = (0..busy)
                .map(|_| {
                    scope.spawn(|| {
                        let mut x = 1u64;
                        while !end.load(Ordering::Relaxed) {
                            let began = Instant::now();
                            while began.elapsed() < Duration::from_millis(3) {
                                (0..500).for_each(|i| x = std::hint::black_box(x.rotate_left(7) ^ i));
                            }
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    })
                })
                .collect();
            for (name, clean, changed) in [("small", 3usize, 1usize), ("usual", 13, 8), ("heavy", 26, 20)] {
                let mut times = [const { Vec::new() }; 3];
                for frame in 0..180u64 {
                    // Written by another thread, as in play: not in this one's cache.
                    std::thread::scope(|w| {
                        w.spawn(|| {
                            for i in 0..clean {
                                b.write(i, 64, b.memory(i)[64]);
                            }
                            for i in 0..changed {
                                for p in 0..pages(i) {
                                    // SAFETY: a page of texture `clean + i`, written by this thread alone.
                                    unsafe { ((b.memory(clean + i).as_ptr() as *mut u8).add(p << 16)).write_bytes((frame as usize + i + p) as u8, 1 << 16) };
                                }
                            }
                        });
                    });
                    std::thread::sleep(Duration::from_millis(3));
                    let way = [0, 1, 2, 2, 1, 0][(frame % 6) as usize];
                    let mut s = Stream::default();
                    let began = Instant::now();
                    let work = work_of(&b, 1000 * (busy as u64 + 1) + clean as u64 * 200 + frame);
                    let staging = detile_as(WAYS[way], work, &mut s);
                    times[way].push(began.elapsed().as_secs_f64() * 1e3);
                    b.run(&mut s);
                    drop(staging);
                }
                for (way, t) in WAYS.iter().zip(&mut times) {
                    t.sort_unstable_by(f64::total_cmp);
                    println!("{busy} busy, {name}, {way:?}: mean {:.3} ms, median {:.3}, P95 {:.3}", t.iter().sum::<f64>() / t.len() as f64, t[t.len() / 2], t[t.len() * 95 / 100]);
                }
            }
            end.store(true, Ordering::Relaxed);
            threads.into_iter().for_each(|t| t.join().unwrap());
        }
    });
}

/// The refresh of the slow city stretches of air-1226-161515 (52 textures with 61 pages of other bytes, 3.8 MiB; 23 with
/// 1.4 MiB; 7 with little), with as many threads as stood ready in them: 9 at work and 14 queued, four of which ask for
/// memory, touch it and give it back as the streaming does. `CITY_FRAMES`: frames of each.
#[test]
#[ignore = "a timing"]
fn time_a_city_burst() {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, SetPriorityClass, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    let _alone = alone();
    let b = Bench::new(56, 512).expect("a Metal bridge");
    let frames: usize = std::env::var("CITY_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(240);
    // SAFETY: this process's and thread's own pseudo handles; the launcher's ranks.
    unsafe {
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut s = Stream::default();
    let first = detile_as(Way::Pool, work_of(&b, 1), &mut s);
    b.run(&mut s);
    drop(first);
    let end = AtomicBool::new(false);
    let mut frame = 1u64;
    std::thread::scope(|scope| {
        for (busy, streams) in [(0usize, 0usize), (6, 2), (19, 4)] {
            end.store(false, Ordering::Relaxed);
            let mut threads: Vec<_> = (0..busy)
                .map(|_| {
                    scope.spawn(|| {
                        let mut x = 1u64;
                        while !end.load(Ordering::Relaxed) {
                            let began = Instant::now();
                            while began.elapsed() < Duration::from_millis(3) {
                                (0..500).for_each(|i| x = std::hint::black_box(x.rotate_left(7) ^ i));
                            }
                            std::thread::sleep(Duration::from_micros(300));
                        }
                    })
                })
                .collect();
            threads.extend((0..streams).map(|_| {
                scope.spawn(|| {
                    while !end.load(Ordering::Relaxed) {
                        // SAFETY: fresh memory of this thread's, given back once.
                        unsafe {
                            let at = VirtualAlloc(std::ptr::null(), 1 << 20, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).cast::<u8>();
                            assert!(!at.is_null());
                            (0..16).for_each(|p| at.add(p << 16).write_bytes(p as u8, 1 << 16));
                            VirtualFree(at.cast(), 0, MEM_RELEASE);
                        }
                    }
                })
            }));
            for (name, textures, pages) in [("little", 7usize, 7usize), ("usual", 23, 23), ("burst", 52, 61)] {
                let mut times = [const { Vec::new() }; 3];
                let mut takes = Vec::new();
                for n in 0..frames * 3 {
                    frame += 1;
                    std::thread::scope(|w| {
                        w.spawn(|| {
                            for p in 0..pages {
                                let (i, page) = (p % textures, p / textures);
                                // SAFETY: a page of texture `i`, written by this thread alone.
                                unsafe { ((b.memory(i).as_ptr() as *mut u8).add(page << 16)).write_bytes((frame as usize + i + page) as u8, 1 << 16) };
                            }
                        });
                    });
                    std::thread::sleep(Duration::from_millis(2));
                    let way = [0, 1, 2, 2, 1, 0][n % 6];
                    let mut s = Stream::default();
                    let began = Instant::now();
                    let work = work_of(&b, frame);
                    let taken = Instant::now();
                    let staging = detile_as(WAYS[way], work, &mut s);
                    times[way].push(taken.elapsed().as_secs_f64() * 1e3);
                    takes.push((taken - began).as_secs_f64() * 1e3);
                    b.run(&mut s);
                    drop(staging);
                }
                let told = |t: &mut Vec<f64>| {
                    t.sort_unstable_by(f64::total_cmp);
                    format!("mean {:.2} median {:.2} P95 {:.2} P99 {:.2}", t.iter().sum::<f64>() / t.len() as f64, t[t.len() / 2], t[t.len() * 95 / 100], t[t.len() * 99 / 100])
                };
                println!("{busy}+{streams} threads, {name}: take {}", told(&mut takes));
                for (way, t) in WAYS.iter().zip(&mut times) {
                    println!("{busy}+{streams} threads, {name}: {way:?} {}", told(t));
                }
            }
            end.store(true, Ordering::Relaxed);
            threads.into_iter().for_each(|t| t.join().unwrap());
        }
    });
}

/// A large level in the global pool's four bands, as before, and in this thread's and its helpers', beside threads that
/// want the cores. `t-ros.exe --ignored --nocapture time_a_large_level`
#[test]
#[ignore = "a timing"]
fn time_a_large_level() {
    use rayon::prelude::*;
    use winmac_formats::texture::{Desc, Dimension, Swizzle};
    // SAFETY: this thread's own pseudo handle.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let end = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for busy in [0usize, 24] {
            end.store(false, Ordering::Relaxed);
            let threads: Vec<_> = (0..busy)
                .map(|_| {
                    scope.spawn(|| {
                        let mut x = 1u64;
                        while !end.load(Ordering::Relaxed) {
                            let began = Instant::now();
                            while began.elapsed() < Duration::from_millis(3) {
                                (0..500).for_each(|i| x = std::hint::black_box(x.rotate_left(7) ^ i));
                            }
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    })
                })
                .collect();
            for side in [512u32, 1024] {
                let desc = Desc { dimension: Dimension::Tex2d, width: side, height: side, depth: 1, mips: 1, element_bytes: 4, block: 1, samples: 1, swizzle: Swizzle::SW_64KB_S };
                let layout = Layout::new(&desc).expect("a layout");
                let tiled = vec![7u8; layout.size as usize];
                let row = side as usize * 4;
                let mut out = vec![0u8; row * side as usize];
                let mut times = [const { Vec::new() }; 2];
                for round in 0..300usize {
                    std::thread::sleep(Duration::from_millis(2));
                    let began = Instant::now();
                    if round % 2 == 0 {
                        let rows = side.div_ceil(4);
                        out.par_chunks_mut(rows as usize * row)
                            .enumerate()
                            .try_for_each(|(i, dst)| layout.detile_rows_band(&tiled, 0, 0, dst, row, i as u32 * rows..(i as u32 + 1) * rows))
                            .unwrap();
                    } else {
                        level(&layout, &tiled, (0, 0), &mut out, row, side).unwrap();
                    }
                    times[round % 2].push(began.elapsed().as_secs_f64() * 1e3);
                }
                for (name, t) in ["the pool's", "this thread's"].into_iter().zip(&mut times) {
                    t.sort_unstable_by(f64::total_cmp);
                    println!("{busy} busy, {} MiB, {name}: mean {:.3} ms, median {:.3}, P95 {:.3}", (side * side * 4) >> 20, t.iter().sum::<f64>() / t.len() as f64, t[t.len() / 2], t[t.len() * 95 / 100]);
                }
            }
            end.store(true, Ordering::Relaxed);
            threads.into_iter().for_each(|t| t.join().unwrap());
        }
    });
}
