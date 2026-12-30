//! What `submit` (the bridge's encoding of a submission) costs the thread that calls it, for submissions of the
//! shape a dense city frame has ([`SHAPE`], from a recording of the play session eval-1223-213614: 5,470 draws in 80
//! passes, 3,180 dispatches, 80 lists), and that what it draws is the same however it was encoded.
//!
//! `cargo test ... metal::submit_bench -- --ignored --nocapture`; `SUBMIT_BENCH_FRAMES` (200),
//! `SUBMIT_BENCH_PIPES` (how many pipelines of each kind: 600), `SUBMIT_BENCH_BUFFERS` (vertex buffers: 2,000),
//! `SUBMIT_BENCH_ARGS` (bytes of a stage's arguments: 1,024) and `SUBMIT_BENCH_BUSY` (threads that keep other cores
//! and the caches busy: 0; `SUBMIT_BENCH_SPIN=1`: only the cores) change the run. The numbers are not the title's: its programs and memory are others. They
//! compare two bridges on one Mac.

use std::time::{Duration, Instant};

use super::bridge::*;
use super::stream::{self, Stream};
use super::*;

const VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/metal-draw-vs.dxil"));
const PS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/metal-draw-ps.dxil"));
const COUNT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/metal-count.dxil"));
const RGBA32_FLOAT: u64 = 125;
const SIDE: u32 = 16;
/// The order of a frame's work: `L` a list begins, `C` so many dispatches, `D` a pass of so many draws, `X` copies.
const SHAPE: &str = "L X5 C7 L C84 X1 C7 D242 C2 L C13 L C7 L X2 D1 X2 D1 X1 C1 D8 X2 C1 X1 D1 X1 D1 X1 D1 X1 D1 X1 D1 X3 C1 D8 X2 \
    C1 X1 D1 X1 D1 X1 D1 X1 D1 X1 D1 X4 D2 L C1 L C36 X8 C1 L X1 L C16 L C486 X6 C1 L C18 L C1 L X1 L C333 L C4 L \
    D1 C15 L X8 C3 L D26 C7 D546 L D13 C7 D16 L C7 D48 C3 D335 L D25 L D777 L C7 D134 L C7 D95 L C7 D24 L D2 C7 \
    D161 L X1 C321 X9 C372 L C2 D117 L X1 C23 D17 C3 X1 C8 D1 L X3 L X1 D83 C6 D301 L D2 L X1 C7 X1 C12 L X1 C7 \
    D338 L C7 D548 L C7 D717 L C7 D51 L X2 C7 D78 C1 L X1 C2 L X1 L X2 C1 L X1 C5 X2 D8 L X1 D1 L X1 D2 C2 X1 D2 \
    X1 C5 D64 L C135 L X1 D1 X1 C39 X4 C4 X1 C1 D3 C4 X1 C20 L C40 L C138 L C409 L C5 X2 L C6 X1 L C7 D4 L X1 C5 L \
    D180 L C6 D24 C1 D36 L C42 L D1 X1 C7 D4 L C2 D1 X1 L C8 D5 L C4 X6 D100 C8 L C48 D3 C33 D1 C1 X1 C5 X1 C201 L \
    C2 X1 L C1 L D1 X2 D4 C1 D107 L X1 D1 C22 L D19 C5 L D100 L D2 C2 L C1 X2 C5 X1 C1 D2 C16 L D2 C2 D1 X1 L D1 \
    C2 D2 L C1 D3 C8 D1 C3 D6 C18 X1 D1 X1 D9 L C10 L C1 D5 L D1 L C1 L X2 L C2 D2 C1 X1 L X1 D32 L X1";

fn number(name: &str, or: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

struct Kit {
    vertices: Vec<SharedBuffer>,
    draws: Vec<RenderPipeline>,
    count: Vec<ComputePipeline>,
    targets: Vec<Object>,
    buffer: SharedBuffer,
}

fn kit(m: &Metal) -> Option<Kit> {
    use winmac_shader::emit::root::{Param, ParamKind, RootLayout, Visibility, with_root_signature};
    let layout = RootLayout {
        params: vec![Param { kind: ParamKind::Constants { dwords: 4 }, register: 0, space: 0, visibility: Visibility::Pixel }],
        samplers: Vec::new(),
        flags: RootLayout::flags_for(false),
    };
    let first = with_root_signature(VS, &layout.for_stage(Visibility::Vertex).serialize()).unwrap();
    let pixel = with_root_signature(PS, &layout.for_stage(Visibility::Pixel).serialize()).unwrap();
    // Three blends whose result depends on the order of the draws: one, half and a quarter of what was there.
    // `MTLBlendFactor`: zero 0, one 1, source alpha 4, one minus source alpha 5.
    let pipes = number("SUBMIT_BENCH_PIPES", 600);
    let mut made = Vec::new();
    for to in [[1u64, 5, 0], [1, 4, 0], [4, 5, 0]].into_iter().cycle().take(pipes.max(3)) {
        let mut targets = RenderTargets { samples: 1, topology: 3, ..Default::default() };
        targets.colors[0] = RGBA32_FLOAT;
        targets.blend[0] = blend_word(true, to, to, 15);
        match m.render_pipeline(Program::Vertex(&first), Some(&pixel), &targets, &[]) {
            Ok(p) => made.push(p),
            Err(e) if e.contains("WINMAC_MSC_LIB") => {
                println!("SKIPPED submit_bench: {e}");
                return None;
            }
            Err(e) => panic!("pipeline: {e}"),
        }
    }
    let uav = RootLayout {
        params: vec![Param { kind: ParamKind::Uav, register: 0, space: 0, visibility: Visibility::All }],
        samplers: Vec::new(),
        flags: RootLayout::flags_for(false),
    }
    .serialize();
    let code = with_root_signature(COUNT, &uav).unwrap();
    let count = (0..pipes.max(1)).map(|_| m.compute_pipeline(&code).expect("compute")).collect();
    let targets = (0..32)
        .map(|_| {
            m.texture(TextureArgs { kind: 2, format: RGBA32_FLOAT, width: SIDE.into(), height: SIDE.into(), usage: 1 | 4, storage: 0, ..Default::default() })
                .expect("target")
        })
        .collect();
    let buffer = m.new_buffer(1 << 20).expect("buffer");
    // SAFETY: a fresh shared buffer the GPU does not use yet.
    unsafe { std::ptr::write_bytes(buffer.cpu as *mut u8, 0, 1 << 20) };
    let vertices = (0..number("SUBMIT_BENCH_BUFFERS", 2000)).map(|_| m.new_buffer(16384).expect("buffer")).collect();
    Some(Kit { vertices, draws: made, count, targets, buffer })
}

/// A pass of `draws` draws on target `t`, each with arguments of its own for both stages, as the title's have.
fn pass(s: &mut Stream, k: &Kit, t: usize, draws: usize, noise: &mut u32) {
    let mut pipe = *noise as usize % k.draws.len();
    let attachment = stream::Attachment { texture: k.targets[t].handle, load: 0, ..Default::default() };
    s.pass(&[(attachment, [0.0; 4])], None, None, (SIDE, SIDE), 1, 1);
    let side = SIDE as f32;
    s.viewports(&[[0.0, 0.0, side, side, 0.0, 1.0]]);
    for d in 0..draws {
        *noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let n = *noise >> 8;
        if d % 3 == 0 {
            pipe += 1;
            s.render_pipeline(k.draws[pipe % k.draws.len()].handle, 0);
            s.raster(u64::from(n & 1) * 2, 0, 0, [0.0; 3], 0);
        }
        s.scissors(&[[n % 12, n / 16 % 12, 4, 4]]);
        let mut a = vec![0u8; number("SUBMIT_BENCH_ARGS", 1024).max(32)];
        a[16..20].copy_from_slice(&n.to_le_bytes());
        s.args(stream::RenderStage::Vertex, (k.buffer.handle, 0), &a);
        for (i, c) in [n % 7, n / 7 % 7, n / 49 % 7, n / 343 % 7].into_iter().enumerate() {
            a[4 * i..4 * i + 4].copy_from_slice(&(c as f32 / 8.0).to_le_bytes());
        }
        s.args(stream::RenderStage::Fragment, (k.buffer.handle, 0), &a);
        s.vertex_buffers(&[(0, k.vertices[n as usize % k.vertices.len()].handle, 0, 16), (1, k.vertices[(n / 64) as usize % k.vertices.len()].handle, 64, 32)]);
        s.draw(3, 0, 3, 1, 0);
    }
    s.end_pass();
}

/// `n` dispatches, one in three followed by a barrier (596 of 1,400 a frame in play).
fn compute(s: &mut Stream, k: &Kit, n: usize, at: &mut usize) {
    for _ in 0..n {
        *at += 1;
        let mut a = [0u8; 256];
        a[..8].copy_from_slice(&(k.buffer.gpu + (*at as u64 % 64) * 256).to_le_bytes());
        a[16..24].copy_from_slice(&(*at as u64).to_le_bytes());
        let p = &k.count[*at / 3 % k.count.len()];
        s.dispatch(p.handle, p.threads, (k.buffer.handle, 0), &a, [1, 1, 1]);
        if *at % 3 == 0 {
            s.barrier();
        }
    }
}

/// A frame's eight submissions of ten lists each, with only the parts asked for.
fn frame(k: &Kit, draws: bool, dispatches: bool) -> Vec<Stream> {
    let (mut noise, mut at, mut lists, mut passes) = (7u32, 0, 0, 0);
    let mut streams = vec![Stream::default()];
    for word in SHAPE.split_whitespace() {
        let n: usize = word[1..].parse().unwrap_or(0);
        let s = streams.last_mut().expect("one");
        match &word[..1] {
            "L" => {
                lists += 1;
                if lists % 10 == 1 && lists > 1 {
                    streams.push(Stream::default());
                } else {
                    s.barrier();
                }
            }
            "C" if dispatches => {
                compute(s, k, n, &mut at);
                s.barrier();
            }
            "D" if draws => {
                pass(s, k, passes % 32, n, &mut noise);
                passes += 1;
            }
            "X" if dispatches => {
                for i in 0..n as u64 {
                    s.copy((k.buffer.handle, 0x8_0000 + i * 256), (k.buffer.handle, 0xc_0000 + i * 256), 256);
                }
                s.barrier();
            }
            _ => {}
        }
    }
    streams
}

fn run(m: &Metal, streams: &mut [Stream]) -> (Duration, u64) {
    let mut spent = Duration::ZERO;
    let mut serial = 0;
    for s in streams {
        let at = Instant::now();
        serial = m.submit(s).unwrap_or_else(|bad| panic!("the stream stopped at word {bad}"));
        spent += at.elapsed();
    }
    (spent, serial)
}

fn pixels(m: &Metal, k: &Kit) -> Vec<u8> {
    let bytes = (SIDE * SIDE * 16) as usize;
    let mut all = vec![0u8; bytes * k.targets.len()];
    for (t, out) in k.targets.iter().zip(all.chunks_mut(bytes)) {
        m.texture_region(t.handle, false, (SIDE, SIDE), out.as_mut_ptr(), (SIDE * 16) as usize);
    }
    all
}

#[test]
#[ignore = "a timing"]
fn a_city_frames_submissions() {
    let Some(m) = metal() else { return };
    let Some(k) = kit(m) else { return };
    let frames = number("SUBMIT_BENCH_FRAMES", 200);
    let busy = number("SUBMIT_BENCH_BUSY", 0);
    // As in play: the process above normal (`WINMAC_PROCESS_PRIORITY=1`), this thread time critical
    // (`WINMAC_METAL_SUBMIT_PRIORITY=critical`). `SUBMIT_BENCH_RANK=0`: as they are.
    if std::env::var("SUBMIT_BENCH_RANK").as_deref() != Ok("0") {
        use windows::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetCurrentThread, SetPriorityClass, SetThreadPriority, THREAD_PRIORITY,
        };
        // SAFETY: the pseudo-handles of this process and thread.
        unsafe {
            SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS).unwrap();
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(15)).unwrap();
        }
    }
    let spin = std::env::var("SUBMIT_BENCH_SPIN").as_deref() == Ok("1");
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let others: Vec<_> = (0..busy)
        .map(|_| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut memory = vec![1u64; 4 << 20];
                let mut at = 1usize;
                while !stop.load(Ordering::Relaxed) {
                    if spin {
                        (0..4096u64).for_each(|i| at = std::hint::black_box(at ^ i as usize).rotate_left(5));
                        continue;
                    }
                    for _ in 0..4096 {
                        at = at.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                        let i = at >> 42;
                        memory[i] = memory[i].wrapping_add(memory[(i + 7) & 0x3f_ffff]);
                    }
                }
            })
        })
        .collect();
    for (part, draws, dispatches) in [("all", true, true), ("draws", true, false), ("dispatches", false, true)] {
        let mut streams = frame(&k, draws, dispatches);
        let commands: usize = streams.iter().map(Stream::commands).sum();
        let mut times = Vec::new();
        for i in 0..frames {
            let (spent, serial) = run(m, &mut streams);
            assert!(m.wait(serial, Duration::from_secs(5)) >= serial, "the GPU did not finish");
            if i >= frames / 10 {
                times.push(spent.as_secs_f64() * 1e3);
            }
        }
        assert_eq!(m.errors(), 0);
        times.sort_by(f64::total_cmp);
        let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
        println!("submit bench {part}: {commands} commands a frame, median {:.2} ms, P90 {:.2}, P99 {:.2}", at(0.5), at(0.9), at(0.99));
    }
    stop.store(true, Ordering::Relaxed);
    others.into_iter().for_each(|t| t.join().unwrap());
    let sum = pixels(m, &k).iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    println!("submit bench picture {sum:016x}");
}
