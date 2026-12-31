use super::super::ahead::tests::{Bench, alone};
use super::super::near::Way;
use super::*;

#[test]
fn sizes_follow_the_need() {
    let was = ON.swap(1, Ordering::Relaxed);
    assert_eq!([next(100, 0), next(PART, 1), next(100, 2), next(PART + 1, 0)], [Some(PART), Some(PART), None, None]);
    assert_eq!([whole(64 << 10), whole(65 << 10), whole(300 << 10), whole(PART), whole(PART + 1)], [None, Some(128 << 10), Some(512 << 10), Some(PART), None]);
    for bytes in [LEAST, 200 << 10, 700 << 10, PART] {
        assert!(pool(whole(bytes).unwrap()).is_some(), "{bytes} bytes come back to a pool");
    }
    assert!(pool(CHUNK_BYTES).is_none() && pool(LEAST / 2).is_none() && pool(3 << 17).is_none());
    ON.store(0, Ordering::Relaxed);
    assert_eq!((next(100, 0), whole(300 << 10), pool(PART).is_none()), (None, None, true));
    ON.store(was, Ordering::Relaxed);
}

/// The same texels arrive from fitted chunks, new and used again, small readings and ones that outgrow them; and they
/// take a fraction of the memory.
#[test]
fn fitted_chunks_upload_the_same_from_less_memory() {
    let _alone = alone();
    let was = ON.load(Ordering::Relaxed);
    let mut held = [0u64; 2];
    for (side, fit) in [(0, 0u8), (1, 1), (1, 1)] {
        ON.store(fit, Ordering::Relaxed);
        // 24 textures of 1 MiB: at first a part has six, more than its two chunks of 2 MiB hold.
        let Some(b) = Bench::new(24, 512) else {
            return println!("SKIPPED fitted_chunks_upload_the_same_from_less_memory: no Metal bridge (WINMAC_METAL_DLL, WINEDLLPATH)");
        };
        for frame in 1..=6u64 {
            if frame > 1 {
                (0..12).for_each(|i| b.write(i * 2, 70_000 * (i + 1), (frame * 16 + i as u64) as u8));
            }
            let work: Vec<DirtyWork> = b.texs.iter().filter_map(|t| t.take_dirty(frame)).collect();
            let mut s = Stream::default();
            let staging = detile_as(Way::Shared, work, &mut s);
            if frame == 6 {
                held[side] = staging.iter().flat_map(|s| &s._chunks).map(|c| c.raw().len as u64).sum();
            }
            b.run(&mut s);
            assert!((0..24).all(|i| b.same(i)), "fit {fit}, frame {frame}");
            drop(staging);
        }
    }
    println!("12 textures with a changed page: {} MiB of staging memory without, {} with", held[0] >> 20, held[1] >> 20);
    assert!(held[1] * 4 <= held[0], "{held:?}");
    // Idle ones go back in time, down to the few kept.
    let last = crate::frame::current() + 1000;
    (0..200).for_each(|_| trim(last));
    assert!(FREE.iter().all(|f| f.lock().unwrap().len() <= 1) && FREE_CHUNKS.lock().unwrap().len() <= 2);
    ON.store(was, Ordering::Relaxed);
}

/// What a streamed level's staging memory costs, made each time and used again: 200 of 65 KiB to 1 MiB, eight in flight.
#[test]
#[ignore = "a timing"]
fn time_a_levels_staging_memory() {
    let _alone = alone();
    if crate::metal::metal().is_none() {
        return println!("SKIPPED time_a_levels_staging_memory: no Metal bridge");
    }
    for fit in [0u8, 1, 0, 1] {
        ON.store(fit, Ordering::Relaxed);
        let mut held = VecDeque::new();
        let began = std::time::Instant::now();
        for i in 0..200usize {
            held.push_back(stage((65 + i * 97 % 960) << 10).expect("memory"));
            if held.len() > 8 {
                held.pop_front();
            }
        }
        println!("fit {fit}: {:.1} us a level", began.elapsed().as_secs_f64() * 1e6 / 200.0);
    }
    ON.store(0, Ordering::Relaxed);
}
