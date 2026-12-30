//! `fast-bcpack` against our own decoders, byte for byte. The cases are
//! upstream WinMac's (github.com/sahib453/WinMac, commit 5f2e861,
//! GPL-3.0-or-later; see `NOTICE`), compared here with the decoder this tree
//! runs, which refuses other streams than upstream's reference does.

use super::super::{BUILTIN, Decoder, Tables, burst, decode_burst, decode_fast, decode_plain, decode_with};
use super::super::burst::{Model, Small, Table, decode as lanes_of};
use super::*;
use fast_bcpack::encode::{self, Fragment, Rng};
use fast_bcpack::{format::Mode, rans};

const MODES: [Mode; 6] = [Mode::Bc1, Mode::Bc3, Mode::Bc4, Mode::Bc5, Mode::Bc6h, Mode::Bc7];

struct Pair {
    fast: fast_bcpack::Tables,
    original: Tables,
}

/// What each took of one stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Took {
    fast: bool,
    ours: bool,
}

impl Pair {
    fn new(old_bc7: bool) -> Self {
        Self { fast: tables(BUILTIN, old_bc7).unwrap(), original: Tables::parse_with(BUILTIN, old_bc7).unwrap() }
    }

    /// Both over one stream, into unaligned destinations with guard bytes:
    /// the same bytes where both take it; a destination `fast-bcpack`
    /// refuses untouched; and [`super::super::decode_fast`], what the title
    /// gets, never less than our decoder gives.
    fn check(&self, bc: u8, src: &[u8], len: usize) -> Took {
        let fresh = vec![0xa5; len + 2];
        let (mut ours, mut fast, mut title) = (fresh.clone(), fresh.clone(), fresh.clone());
        let took = Took {
            ours: decode_plain(bc, src, &mut ours[1..=len], &self.original).is_ok(),
            fast: decode(bc, src, &mut fast[1..=len], &self.fast),
        };
        let what = || format!("BC{bc}, {} -> {len} bytes, {took:?}", src.len());
        for guarded in [&ours, &fast] {
            assert!(guarded[0] == 0xa5 && guarded[len + 1] == 0xa5, "{}: wrote outside", what());
        }
        if took.ours && took.fast {
            let at = ours.iter().zip(&fast).position(|(a, b)| a != b);
            assert!(at.is_none(), "{}: first difference at {at:?}", what());
        }
        assert!(took.fast || fast == fresh, "{}: a refusal wrote", what());
        let given = decode_fast(bc, src, &mut title[1..=len], &self.original).is_ok();
        assert_eq!(given, took.ours || took.fast, "{}", what());
        assert!(title == if took.fast { fast } else { ours }, "{}: not what the decoder that took it gave", what());
        // Our burst lanes take the streams `fast-bcpack` takes (and BC7 blocks with the reserved control
        // bit, which our rebuild ignores), and the title gets the same bytes by them.
        let mut lanes = fresh.clone();
        let burst = burst(bc, src, &mut lanes[1..=len], &self.original, Decoder::Burst);
        assert!(lanes[0] == 0xa5 && lanes[len + 1] == 0xa5, "{}: the burst lanes wrote outside", what());
        assert!(burst || !took.fast, "{}: the burst lanes refuse it", what());
        assert!(!burst || took.fast || took.ours, "{}: only the burst lanes take it", what());
        let mut by_burst = vec![0xa5; len + 2];
        let given_burst = decode_burst(bc, src, &mut by_burst[1..=len], &self.original, Decoder::Burst).is_ok();
        assert_eq!(given_burst, given, "{}", what());
        assert!(!given || by_burst == title, "{}: the burst lanes give other bytes", what());
        // The rebuild by words, and the lanes in vectors: the same verdict and the same bytes, those before an
        // error too.
        for by in [Decoder::Words, Decoder::Vectors] {
            let mut other = fresh.clone();
            assert_eq!(super::super::burst(bc, src, &mut other[1..=len], &self.original, by), burst, "{}, {by:?}", what());
            let at = other.iter().zip(&lanes).position(|(a, b)| a != b);
            assert!(at.is_none(), "{}, {by:?}: other bytes from {at:?}", what());
        }
        // Where there are vectors, what runs without them too.
        if cfg!(any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "arm64ec")) && matches!(bc, 1 | 3..=7) && len != 0 && len.is_multiple_of(if matches!(bc, 1 | 4) { 8 } else { 16 }) {
            let (widths, per) = super::super::layout(bc);
            let mut records = [const { Vec::new() }; 2].map(|_: Vec<u8>| vec![0; len / if matches!(bc, 1 | 4) { 8 } else { 16 } * widths.len() * per]);
            let [a, b] = &mut records;
            let plain = lanes_of::<1, false, Small>(&self.original, widths, src, a);
            assert_eq!(plain, lanes_of::<1, true, Small>(&self.original, widths, src, b), "{}", what());
            assert!(plain.is_none() || a == b, "{}: the lanes in vectors give other symbols", what());
        }
        took
    }
}

#[test]
fn version_and_tables() {
    assert_eq!(TABLES_SIZE, fast_bcpack::TABLES_SIZE);
    assert_eq!(fast_bcpack::VERSION, "0.2.0");
    for len in [0, 1, TABLES_SIZE - 1, TABLES_SIZE + 1] {
        assert!(tables(&vec![0; len], false).is_err() && tables(&vec![0; len], true).is_err());
    }
    assert!(tables(&vec![0; TABLES_SIZE], false).is_err());
}

#[test]
fn empty_misaligned_and_unsupported() {
    let pair = Pair::new(false);
    for bc in 0..=u8::MAX {
        for len in 0..=33 {
            for src in [&[][..], &[0; 128]] {
                assert_eq!(pair.check(bc, src, len), Took { fast: false, ours: false });
            }
        }
    }
}

#[test]
fn history_boundaries_fragmentation_and_padding() {
    for old in [false, true] {
        let pair = Pair::new(old);
        for mode in MODES {
            if old && mode != Mode::Bc7 {
                continue;
            }
            let bc = mode.codec() / 4;
            for blocks in (1..=33).chain([
                63, 64, 65, 127, 128, 129, 254, 255, 256, 257, 511, 512, 513, 4096,
            ]) {
                let bytes = blocks * mode.block_bytes();
                let frag = [1, 7, 64, 1024][blocks % 4];
                let (mut src, _) =
                    encode::synthetic(mode, blocks as u64 * 17, blocks, frag, &pair.fast);
                assert!(pair.check(bc, &src, bytes).fast);
                assert!(!pair.check(bc, &src[..src.len() - 1], bytes).fast);
                src.extend([0xff, 0, 0x10, 1, 0, 0xff, 0]);
                assert!(pair.check(bc, &src, bytes).fast);
            }
        }
    }
}

#[test]
fn every_cut_and_single_bit_flip_and_random_garbage() {
    let pair = Pair::new(false);
    let mut rng = Rng(0xcafe_1855_f00d_0470);
    for mode in MODES {
        let bc = mode.codec() / 4;
        let len = mode.block_bytes() * 3;
        let (mut src, _) = encode::synthetic(mode, rng.next_u64(), 3, 17, &pair.fast);
        for i in 0..src.len() {
            assert!(!pair.check(bc, &src[..i], len).fast);
            for bit in 0..8 {
                src[i] ^= 1 << bit;
                pair.check(bc, &src, len);
                src[i] ^= 1 << bit;
            }
        }
        for n in 0..512 {
            let junk: Vec<_> = (0..n).map(|_| rng.next_u64() as u8).collect();
            pair.check(bc, &junk, mode.block_bytes() * (1 + n % 19));
        }
    }
}

#[test]
fn all_control_pairs_including_reserved_bits_and_invalid_prefixes() {
    let pair = Pair::new(false);
    for mode in [Mode::Bc6h, Mode::Bc7] {
        let bc = mode.codec() / 4;
        let mut lanes = vec![
            vec![Fragment {
                symbols: vec![0; 6],
                q: 7,
                z: 0,
            }];
            16
        ];
        let first = if bc == 6 {
            0
        } else {
            pair.fast
                .bc7
                .control
                .iter()
                .position(Option::is_some)
                .unwrap() as u16
        };
        for code in 0..1024u16 {
            lanes[15][0].symbols = vec![
                first & 31,
                first >> 5,
                code & 31,
                code >> 5,
                first & 31,
                first >> 5,
            ];
            let src = encode::encode_lanes(mode.alphabet_bits(), &lanes).unwrap();
            let valid = if bc == 6 {
                code & 31 < 14
            } else {
                pair.fast.bc7.control[usize::from(code & 511)].is_some()
            };
            // BC7's reserved control bit (code 512 up) is ours to ignore.
            let took = pair.check(bc, &src, 48);
            assert_eq!(took.ours || took.fast, valid, "control {code}");
        }
    }
}

#[test]
fn large_bc7_exceeds_retained_scratch_then_decodes_a_small_request() {
    let pair = Pair::new(false);
    for blocks in [262_145, 7] {
        let (src, _) = encode::synthetic(Mode::Bc7, 0xbca7, blocks, 1024, &pair.fast);
        assert!(pair.check(7, &src, blocks * 16).fast);
    }
}

#[test]
fn gdk_blocks_and_truncated_requests() {
    let pair = Pair::new(false);
    for case in GDK_CASES {
        let mut packed = unhex(case.packed);
        let mut out = vec![0; case.size];
        assert!(decode(case.bc, &packed, &mut out, &pair.fast), "{}", case.name);
        assert_eq!(fnv(&out), case.hash, "{}", case.name);
        let both = Took { fast: true, ours: true };
        assert_eq!(pair.check(case.bc, &packed, case.size), both);
        for cut in 0..packed.len() {
            assert!(!pair.check(case.bc, &packed[..cut], case.size).fast, "{} at {cut}", case.name);
        }
        packed.extend([0, 1, 0xff, 0x10]);
        assert_eq!(pair.check(case.bc, &packed, case.size), both);
    }
}

/// Large outputs against both of our decoders: the plain one and the one in
/// chunks on two threads (`WINMAC_BCPACK_FAST=1`).
#[test]
fn large_streams_match_both_of_our_decoders() {
    let pair = Pair::new(false);
    for mode in MODES {
        let bc = mode.codec() / 4;
        let blocks = (1 << 20) / mode.block_bytes() + 3;
        let (src, _) = encode::synthetic(mode, 0x5eed ^ u64::from(bc), blocks, 4096, &pair.fast);
        let len = blocks * mode.block_bytes();
        assert_eq!(pair.check(bc, &src, len), Took { fast: true, ours: true });
        let (mut a, mut b) = (vec![0; len], vec![0; len]);
        assert!(decode(bc, &src, &mut a, &pair.fast));
        decode_with(bc, &src, &mut b, &pair.original, true).unwrap();
        assert!(a == b, "BC{bc}");
    }
}

/// Damaged streams of every size class, several threads at once (the
/// DirectStorage workers each keep a working buffer of their own): no panic,
/// and the destination as our decoder leaves it.
#[test]
fn damaged_streams_on_many_threads() {
    damaged_streams(0x9e37_79b9, 120);
}

/// The same for longer: 40,000 streams.
#[test]
#[ignore = "takes minutes"]
fn damaged_streams_for_minutes() {
    (1..=10).for_each(|seed| damaged_streams(seed * 0x1234_5679, 670));
}

fn damaged_streams(seed: u64, rounds: usize) {
    let pair = Pair::new(false);
    std::thread::scope(|scope| {
        for thread in 0..6u64 {
            let pair = &pair;
            scope.spawn(move || {
                let mut rng = Rng(seed + thread);
                for round in 0..rounds {
                    let mode = MODES[(rng.next_u64() % 6) as usize];
                    let blocks = 1 + (rng.next_u64() % [8, 300, 5000][round % 3]) as usize;
                    let (mut src, _) = encode::synthetic(mode, rng.next_u64(), blocks, 1 + round % 120 * 9, &pair.fast);
                    for _ in 0..rng.next_u64() % 4 {
                        let at = (rng.next_u64() % src.len() as u64) as usize;
                        src[at] = rng.next_u64() as u8;
                    }
                    if rng.next_u64().is_multiple_of(5) {
                        src.truncate((rng.next_u64() % src.len() as u64) as usize);
                    }
                    pair.check(mode.codec() / 4, &src, blocks * mode.block_bytes());
                }
            });
        }
    });
}

/// Valid streams of every fragment length: `fast-bcpack` takes each, its
/// lanes give the symbols the encoder put in, and ours gives the same blocks
/// for each it takes: all of them once fragments are as long as a packer
/// makes them.
#[test]
fn every_valid_stream_is_taken() {
    let pair = Pair::new(false);
    for mode in MODES {
        let bc = mode.codec() / 4;
        for frag in [1, 2, 7, 64, 300, 1024, 1 << 16] {
            let mut refused = 0;
            for seed in 0..12u64 {
                for blocks in [1, 2, 5, 33, 257, 1200] {
                    let (src, symbols) = encode::synthetic(mode, seed * 7919 + 3, blocks, frag, &pair.fast);
                    let took = pair.check(bc, &src, blocks * mode.block_bytes());
                    assert!(took.fast, "BC{bc}, {blocks} blocks, fragments of {frag}");
                    refused += usize::from(!took.ours && blocks > 1);
                    let lanes = rans::decode_slice(&src, mode.alphabet_bits(), blocks * mode.symbols_per_block()).unwrap();
                    for (i, want) in symbols.iter().enumerate() {
                        assert!(lanes.lane(i) == &want[..], "BC{bc} lane {i}");
                    }
                }
            }
            assert!(frag < 1 << 16 || refused == 0, "BC{bc}: ours refused {refused}");
        }
    }
}

/// `cargo test --release -p winmac-formats decoders_side_by_side -- --ignored --nocapture`,
/// under Rosetta with `--target x86_64-apple-darwin` and `ROSETTA_ADVERTISE_AVX=1`.
/// Many different streams in turn: one stream again and again is learnt by
/// the branch predictor, which no title's textures are.
#[test]
#[ignore = "a timing"]
fn decoders_side_by_side() {
    let pair = Pair::new(false);
    #[cfg(target_arch = "x86_64")]
    eprintln!("x86-64, AVX2 seen: {}", is_x86_feature_detected!("avx2"));
    for mode in MODES {
        let bc = mode.codec() / 4;
        for kib in [4usize, 16, 64, 128, 256, 1024, 4096] {
            let len = kib << 10;
            let count = (8192 / kib).clamp(2, 512);
            let mut out = vec![0; len];
            // Those ours takes too (a fragment's last symbols may be ones it refuses).
            let streams: Vec<Vec<u8>> = (0..)
                .map(|i| encode::synthetic(mode, i * 31 + 7, len / mode.block_bytes(), 1 << 16, &pair.fast).0)
                .filter(|src| decode_plain(bc, src, &mut out, &pair.original).is_ok())
                .take(count)
                .collect();
            let mut times = [const { Vec::new() }; 5];
            for round in 0..10 {
                for k in 0..5 {
                    let k = (k + round) % 5;
                    let started = std::time::Instant::now();
                    for src in &streams {
                        let by = match k {
                            0 => {
                                decode_plain(bc, src, &mut out, &pair.original).unwrap();
                                continue;
                            }
                            1 => {
                                assert!(decode(bc, src, &mut out, &pair.fast));
                                continue;
                            }
                            2 => Decoder::Burst,
                            3 => Decoder::Words,
                            _ => Decoder::Vectors,
                        };
                        assert!(burst(bc, src, &mut out, &pair.original, by));
                    }
                    times[k].push(started.elapsed().as_secs_f64());
                }
            }
            let mbs = times.map(|mut v| {
                v.sort_by(f64::total_cmp);
                let of = |at: usize| (len * count) as f64 / v[at] / 1e6;
                (of(v.len() / 2), of(v.len() - 1), of(0))
            });
            let of = |k: usize| format!("{:5.1} [{:.1}-{:.1}]", mbs[k].0, mbs[k].1, mbs[k].2);
            eprintln!(
                "BC{bc} {kib:5} KiB x {count:3}, MB/s: original {}, fast-bcpack {}, burst {}, words {}, vectors {} = {:.2}x burst, {:.2}x original",
                of(0), of(1), of(2), of(3), of(4), mbs[4].0 / mbs[2].0, mbs[4].0 / mbs[0].0
            );
        }
    }
}

/// Where the time of a block goes, by stage, in nanoseconds a block:
/// `cargo test --release -p winmac-formats stages_of_a_block -- --ignored --nocapture`.
/// The stages are the functions [`super::super::burst`] runs, over the same streams.
#[test]
#[ignore = "a timing"]
fn stages_of_a_block() {
    use super::super::{Rebuild, layout, words};
    let pair = Pair::new(false);
    for mode in MODES {
        let bc = mode.codec() / 4;
        let (widths, per) = layout(bc);
        for (kib, count) in [(16usize, 64usize), (64, 32), (1024, 4)] {
            let blocks = (kib << 10) / mode.block_bytes();
            let mut out = vec![0; kib << 10];
            let streams: Vec<Vec<u8>> = (0..)
                .map(|i| encode::synthetic(mode, i * 31 + 7, blocks, 1 << 16, &pair.fast).0)
                .filter(|src| decode_plain(bc, src, &mut out, &pair.original).is_ok())
                .take(count)
                .collect();
            let mut records: Vec<Vec<u8>> = streams.iter().map(|_| vec![0; blocks * widths.len() * per]).collect();
            let mut ns = [const { Vec::new() }; 7];
            for _ in 0..9 {
                let mut timed = |k: usize, run: &mut dyn FnMut()| {
                    let started = std::time::Instant::now();
                    run();
                    ns[k].push(started.elapsed().as_nanos() as f64 / (blocks * count) as f64);
                };
                timed(0, &mut || {
                    for (src, records) in streams.iter().zip(&mut records) {
                        let done = if per == 1 { lanes_of::<1, false, Table>(&pair.original, widths, src, records) } else { lanes_of::<2, false, Table>(&pair.original, widths, src, records) };
                        done.unwrap();
                    }
                });
                let t = pair.original.words.as_ref().unwrap();
                let first = records.clone();
                timed(5, &mut || {
                    for (src, records) in streams.iter().zip(&mut records) {
                        lanes_of::<1, true, Small>(&pair.original, widths, src, records).unwrap();
                    }
                });
                timed(6, &mut || {
                    for records in &records {
                        words::run::<true>(bc, t, records, &mut out).unwrap();
                        std::hint::black_box(&out);
                    }
                });
                for records in &mut records {
                    match widths.len() * per {
                        24 => records.as_chunks_mut::<24>().0.iter_mut().for_each(|two| *two = words::paired(two)),
                        32 => records.as_chunks_mut::<32>().0.iter_mut().for_each(|two| *two = words::paired(two)),
                        _ => {}
                    }
                }
                assert!(records == first);
                timed(1, &mut || {
                    for records in &records {
                        Rebuild::new(bc, &pair.original).run(0, records, &mut out).unwrap();
                        std::hint::black_box(&out);
                    }
                });
                timed(2, &mut || {
                    for src in &streams {
                        assert!(burst(bc, src, &mut out, &pair.original, Decoder::Burst));
                    }
                });
                timed(4, &mut || {
                    for records in &records {
                        words::run::<false>(bc, t, records, &mut out).unwrap();
                        std::hint::black_box(&out);
                    }
                });
                // What a store of the records and the blocks costs at the least.
                timed(3, &mut || {
                    for records in &records {
                        let len = out.len();
                        out.copy_from_slice(&records[..len]);
                        std::hint::black_box(&out);
                    }
                });
            }
            let [lanes, rebuild, whole, copy, by_words, vectors, by_rows] = ns.map(|mut v| {
                v.sort_by(f64::total_cmp);
                (v[4], v[1], v[7])
            });
            let symbols = (widths.len() * per) as f64;
            eprintln!(
                "BC{bc} {kib:4} KiB: lanes {:6.1} ns a block ({:.2} a symbol), rebuild {:6.1} ({:.0} %), both {:6.1} [{:.1}-{:.1}] = {:5.1} MB/s; copying a block {:.1}; rebuild by words {:.1} [{:.1}-{:.1}], from rows {:.1} [{:.1}-{:.1}]; lanes in vectors {:.1} [{:.1}-{:.1}]",
                lanes.0, lanes.0 / symbols, rebuild.0, 100.0 * rebuild.0 / (lanes.0 + rebuild.0), whole.0, whole.1, whole.2,
                mode.block_bytes() as f64 * 1e3 / whole.0, copy.0, by_words.0, by_words.1, by_words.2, by_rows.0, by_rows.1, by_rows.2, vectors.0, vectors.1, vectors.2
            );
        }
    }
}

/// The rebuild by words against ours on records made up symbol by symbol:
/// every mode, partition, rotation and selector, each lane's least and
/// greatest values and random ones, references into the dictionary, to
/// blocks of other modes, to the block before and 255 back, and none.
#[test]
fn records_rebuilt_by_words() {
    use super::super::{Rebuild, layout, words};
    let pair = Pair::new(false);
    let t = pair.original.words.as_ref().expect("the shipped tables are taken");
    let mut rng = Rng(0x0dd_b10c);
    let controls: [Vec<u16>; 2] = [
        (0..14 * 32).map(|c| c % 14 | (c / 14) << 5).collect(),
        (0..512).filter(|&c| pair.original.ctrl7[usize::from(c)] != 0).collect(),
    ];
    let none = Vec::new();
    let mut wrong = std::collections::BTreeMap::<(u8, usize), (usize, u128)>::new();
    for (bc, controls) in [(1u8, &none), (3, &none), (4, &none), (5, &none), (6, &controls[0]), (7, &controls[1])] {
        let (widths, per) = layout(bc);
        let (stride, block) = (widths.len() * per, if bc == 1 || bc == 4 { 8 } else { 16 });
        // The references' symbols.
        let first = 2 * per;
        for round in 0..48 {
            let blocks = 2048;
            let mut records = vec![0u8; blocks * stride];
            for (i, s) in records.chunks_exact_mut(stride).enumerate() {
                for (k, v) in s.iter_mut().enumerate() {
                    let most = ((2u16 << widths[k / per]) - 1) as u8;
                    *v = match round % 4 {
                        0 => rng.next_u64() as u8 & most,
                        1 => [0, 1, most, most - 1][(rng.next_u64() % 4) as usize],
                        2 if k >= first => 0,
                        _ => (rng.next_u64() as u8 & most) >> (rng.next_u64() % 8),
                    };
                }
                if controls.is_empty() {
                    continue;
                }
                let code = controls[(i * 7 + round + rng.next_u64() as usize % 3) % controls.len()];
                // BC7's reserved fourth bit too.
                (s[30], s[31]) = ((code & 31) as u8, (code >> 5) as u8 | (rng.next_u64() as u8 & if bc == 7 { 16 } else { 0 }));
            }
            let (mut ours, mut by_words) = (vec![0; blocks * block], vec![0; blocks * block]);
            Rebuild::new(bc, &pair.original).run(0, &records, &mut ours).unwrap();
            words::run::<false>(bc, t, &records, &mut by_words).unwrap();
            // Each lane's two symbols in two rows, as the lanes in vectors leave them.
            let rows: Vec<u8> = records.chunks_exact(stride).flat_map(|s| (0..stride).map(|i| s[i * per % stride + i * per / stride])).collect();
            let mut by_rows = vec![0; blocks * block];
            words::run::<true>(bc, t, &rows, &mut by_rows).unwrap();
            assert!(by_rows == by_words, "BC{bc}: from rows");
            for (i, (a, b)) in ours.chunks_exact(block).zip(by_words.chunks_exact(block)).enumerate() {
                let s = &records[i * stride..][..stride];
                let mode = if bc < 6 { 0 } else if bc == 6 { usize::from(s[30]) + 1 } else { usize::from(pair.original.ctrl7[usize::from(s[31] & 15) << 5 | usize::from(s[30])] & 7) };
                let [a, b] = [a, b].map(|v| v.iter().rev().fold(0u128, |acc, &v| acc << 8 | u128::from(v)));
                if a != b {
                    let e = wrong.entry((bc, mode)).or_default();
                    *e = (e.0 + 1, e.1 | (a ^ b));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.iter().map(|(k, v)| format!("\n{k:?}: {} blocks, bits {:032x}", v.0, v.1)).collect::<String>());
}

/// Both kinds of table over every slot of every model a stream can name.
#[test]
fn small_tables_say_what_large_ones_do() {
    let t = Pair::new(false).original;
    for m in 0..super::super::MODELS {
        let (large, small) = (Table::get(&t, m), Small::get(&t, m));
        for slot in 0..1 << 16 {
            assert_eq!(small.look(slot), large.look(slot), "model {m}, slot {slot}");
        }
    }
}

/// A lane whose state is exactly the bound, with bytes of its fragment left,
/// neither reads nor decodes: every decoder must give the stream up, in time.
#[test]
fn a_lane_held_at_the_bound_is_given_up() {
    let pair = Pair::new(false);
    for mode in MODES {
        let bc = mode.codec() / 4;
        let blocks = 4096;
        for (seed, frag) in [(1, 1 << 16), (2, 700), (3, 40)] {
            let (src, _) = encode::synthetic(mode, seed, blocks, frag, &pair.fast);
            let mut held = 0;
            for at in 0..src.len().min(600) {
                // A state built from these four bytes is the bound; which bytes a lane takes is the schedule's.
                let mut bad = src.clone();
                bad[at..][..4].copy_from_slice(&[1, 0, 0, 0]);
                held += usize::from(!pair.check(bc, &bad, blocks * mode.block_bytes()).fast);
            }
            assert!(held != 0, "BC{bc}");
        }
        // Every lane's first state at once.
        let lanes = super::super::layout(bc).0.len();
        let mut bad = [vec![0x30; lanes], vec![0xff; lanes], vec![0xff; lanes], vec![1; lanes]].concat();
        bad.resize(1 << 16, 0);
        assert_eq!(pair.check(bc, &bad, blocks * mode.block_bytes()), Took { fast: false, ours: false });
        // And one lane's alone, the others' as they come.
        for lane in 0..lanes {
            let mut some = bad.clone();
            some[lanes * 3..][..lanes].fill(0x5a);
            some[lanes * 3 + lane] = 1;
            for row in 4..7 {
                some[lanes * row..][..lanes].fill(0x3c);
                some[lanes * row + lane] = 0;
            }
            pair.check(bc, &some, blocks * mode.block_bytes());
        }
    }
}

/// The sizes of a title's requests, as the mean of its reads is 76 KiB.
const REQUESTS: [usize; 8] = [4, 16, 32, 64, 64, 128, 256, 512];

/// Streams of every format and of [`REQUESTS`], no two the same.
fn requests(pair: &Pair, count: usize) -> Vec<(u8, usize, Vec<u8>)> {
    (0..)
        .map(|i: u64| {
            let mode = [Mode::Bc7, Mode::Bc1, Mode::Bc5, Mode::Bc7, Mode::Bc3, Mode::Bc4, Mode::Bc6h][i as usize % 7];
            let len = REQUESTS[(i * 5 + i / 7) as usize % REQUESTS.len()] << 10;
            (mode.codec() / 4, len, encode::synthetic(mode, i * 97 + 13, len / mode.block_bytes(), 1 << 16, &pair.fast).0)
        })
        .filter(|(bc, len, src)| decode_plain(*bc, src, &mut vec![0; *len], &pair.original).is_ok())
        .take(count)
        .collect()
}

const COMPARED: [Decoder; 4] = [Decoder::Original, Decoder::Burst, Decoder::Words, Decoder::Vectors];

fn by(decoder: Decoder, bc: u8, src: &[u8], out: &mut [u8], t: &Tables) {
    match decoder {
        Decoder::Original => decode_plain(bc, src, out, t).unwrap(),
        _ => assert!(burst(bc, src, out, t, decoder)),
    }
}

/// The same requests by 1 to 10 workers at once, as DirectStorage's: the
/// time that passes, and the processors' time.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "a timing"]
fn workers_side_by_side() {
    unsafe extern "C" {
        /// The process's processor time, in microseconds on macOS.
        safe fn clock() -> u64;
    }
    let pair = Pair::new(false);
    let requests = requests(&pair, 400);
    let total = requests.iter().map(|r| r.1).sum::<usize>() as f64 / 1e6;
    eprintln!("{} requests, {total:.0} MB", requests.len());
    for workers in [1usize, 2, 4, 6, 10] {
        let mut times = [const { Vec::new() }; 4];
        for round in 0..28 {
            let decoder = COMPARED[round % 4];
            let next = std::sync::atomic::AtomicUsize::new(0);
            let (started, cpu) = (std::time::Instant::now(), clock());
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| {
                        let mut out = vec![0; 512 << 10];
                        while let Some((bc, len, src)) = requests.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                            by(decoder, *bc, src, &mut out[..*len], &pair.original);
                        }
                    });
                }
            });
            times[round % 4].push((started.elapsed().as_secs_f64() * 1e3, (clock() - cpu) as f64 / 1e3));
        }
        for (decoder, mut v) in COMPARED.into_iter().zip(times) {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut cpu: Vec<f64> = v.iter().map(|v| v.1).collect();
            cpu.sort_by(f64::total_cmp);
            eprintln!(
                "{workers:2} workers, {:8}: {:7.1} ms [{:.1}-{:.1}] = {:6.1} MB/s; {:7.1} ms of processor time, {:.2} a MB",
                format!("{decoder:?}"), v[3].0, v[0].0, v[6].0, total * 1e3 / v[3].0, cpu[3], cpu[3] / total
            );
        }
    }
}

/// One request after another, each timed: the usual one and the slow ones.
#[test]
#[ignore = "a timing"]
fn one_request_at_a_time() {
    let pair = Pair::new(false);
    let requests = requests(&pair, 700);
    let mut out = vec![0; 512 << 10];
    for kib in [4usize, 16, 64, 256, 512] {
        let of_size: Vec<_> = requests.iter().filter(|r| r.1 == kib << 10).collect();
        let mut us = [const { Vec::new() }; 4];
        for round in 0..5 {
            for k in 0..4 {
                let k = (k + round) % 4;
                for (bc, len, src) in &of_size {
                    let started = std::time::Instant::now();
                    by(COMPARED[k], *bc, src, &mut out[..*len], &pair.original);
                    us[k].push(started.elapsed().as_nanos() as f64 / 1e3);
                }
            }
        }
        for (decoder, mut v) in COMPARED.into_iter().zip(us) {
            v.sort_by(f64::total_cmp);
            let at = |p: usize| v[(v.len() - 1) * p / 100];
            eprintln!("{kib:3} KiB, {:8}: median {:7.1} us, 95 % {:7.1}, 99 % {:7.1}, worst {:7.1} ({} requests)", format!("{decoder:?}"), at(50), at(95), at(99), at(100), v.len());
        }
    }
}

/// The lanes alone, stream by stream: the median stream and the slowest,
/// for the loop [`burst`] has, the steady one and that in vectors.
#[test]
#[ignore = "a timing"]
fn lanes_stream_by_stream() {
    use super::super::layout;
    let pair = Pair::new(false);
    for mode in [Mode::Bc1, Mode::Bc3, Mode::Bc6h, Mode::Bc7] {
        let bc = mode.codec() / 4;
        let (widths, per) = layout(bc);
        for kib in [16usize, 64, 256] {
            let blocks = (kib << 10) / mode.block_bytes();
            let mut records = vec![0; blocks * widths.len() * per];
            let mut ns = [const { Vec::new() }; 3];
            for seed in 0..96u64 {
                let src = encode::synthetic(mode, seed * 131 + 5, blocks, 1 << 16, &pair.fast).0;
                let mut best = [f64::MAX; 3];
                // Other streams' tables in between, as a worker's streams follow one another.
                for round in 0..9 {
                    let k = (round + seed as usize) % 3;
                    let started = std::time::Instant::now();
                    let t = &pair.original;
                    let done = match (k, per) {
                        (0, 1) => lanes_of::<1, false, Table>(t, widths, &src, &mut records),
                        (0, _) => lanes_of::<2, false, Table>(t, widths, &src, &mut records),
                        // Two rows of a symbol a lane for a block with two.
                        (1, _) => lanes_of::<1, false, Small>(t, widths, &src, &mut records),
                        _ => lanes_of::<1, true, Small>(t, widths, &src, &mut records),
                    };
                    done.unwrap();
                    best[k] = best[k].min(started.elapsed().as_nanos() as f64 / blocks as f64);
                }
                (0..3).for_each(|k| ns[k].push(best[k]));
            }
            let [was, now, vectors] = ns.map(|mut v| {
                v.sort_by(f64::total_cmp);
                (v[4], v[48], v[91], v[95])
            });
            eprintln!(
                "BC{bc} {kib:3} KiB: burst median {:6.1} [5 % {:.1}, 95 % {:.1}, worst {:.1}], steady {:6.1} [{:.1}, {:.1}, {:.1}], vectors {:6.1} [{:.1}, {:.1}, {:.1}] ns a block",
                was.1, was.0, was.2, was.3, now.1, now.0, now.2, now.3, vectors.1, vectors.0, vectors.2, vectors.3
            );
        }
    }
}

// Regression fixtures covered by `NOTICE`'s note on earlier GPL-3.0-or-later projects.
fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

struct Case {
    bc: u8,
    name: &'static str,
    size: usize,
    hash: u64,
    packed: &'static str,
}

/// Synthetic BCPack regression streams (covered by `NOTICE`'s note on earlier
/// GPL-3.0-or-later projects), each with the
/// length and FNV-1a hash of GDK `BCPackDecompress` output.
const GDK_CASES: &[Case] = &[
    Case {
        bc: 3,
        name: "bc3-ep1-ix92",
        size: 16,
        hash: 0x6959c6af874abaa5,
        packed: concat!(
            "101010101010101004040404040404040101011010101004000002080808080170e0000000000000",
            "c0200309090909020000021111111105101010100404040410040101080102020000000009020303",
            "11050202",
        ),
    },
    Case {
        bc: 3,
        name: "bc3-gdk-roundtrip-4",
        size: 4112,
        hash: 0x6de54e5a044a2261,
        packed: concat!(
            "dbdbdedddddddddc0303030303030303010101010101010104044810101010080c0ceb8d8d8d8d26",
            "2626a2e2e2e2e2aedddcdede0303030301010101100848488d26ebebe2aea2a2",
        ),
    },
    Case {
        bc: 3,
        name: "bc3-request",
        size: 1024,
        hash: 0x5de0ab2efdefac25,
        packed: concat!(
            "1f1f1f1f1f1f1f1f03830303030303030101010101010101083fa622222222101dff2e0a0a0a0a7c",
            "20f180c0c0c0c060131f1f1f1fe203030303010101012210a6a60a7c2e2ec060808013d213c213b2",
            "13a2139213821372136213521342133213221312130212f212e212d212c212b212a2129212821272",
            "126212521242123212221212120211f211e211d211c211b211a21192118211721162115211421132",
            "11221112110210f210e210d210c210b210a210921082107210621052104210321022101210021001",
        ),
    },
    Case {
        bc: 5,
        name: "bc5-ep1-ix92",
        size: 16,
        hash: 0x6d9df9ccaf4ea152,
        packed: concat!(
            "101010101010101004040404040404040101010110101010000002020808080870e0000000000000",
            "c0200303090909090000020211111111101010100404040410101010080808080000000009090909",
            "11111111",
        ),
    },
    Case {
        bc: 5,
        name: "bc5-gdk-roundtrip-1",
        size: 1024,
        hash: 0x8dd45b4f75066d25,
        packed: concat!(
            "90dbdededddddddd03030303030303030401010101010101000110100404040480007c7c06060606",
            "00826060a0a0a0a0ddddddddd003030303120101010180040404042d0606060601a0a0a0a0cfa1a1",
            "a1a1a1a1a1a1a1a1a1a01ff31e",
        ),
    },
    Case {
        bc: 5,
        name: "bc5-request",
        size: 1024,
        hash: 0x2d402e6ba5d6aea5,
        packed: concat!(
            "1f1f1f1f1f1f1f1f03830303030303030101010101010101083fa6a6222222221dff2e2e0a0a0a0a",
            "20f18080c0c0c0c0131f1f1f1fe20303030301010101222222220a0a0a0ac0c0c0c013d213c213b2",
            "13a2139213821372136213521342133213221312130212f212e212d212c212b212a2129212821272",
            "126212521242123212221212120211f211e211d211c211b211a21192118211721162115211421132",
            "11221112110210f210e210d210c210b210a210921082107210621052104210321022101210021001",
        ),
    },
    Case {
        bc: 6,
        name: "bc6-ep1-ix92",
        size: 16,
        hash: 0x0ea79b2452348c89,
        packed: concat!(
            "101010101010101004040404040404040101010101040404000002020201010170e0000000000000",
            "c0200303030202020000020202050505101010101010101004040404040404041010100101010104",
            "0808080202020201000000000000000009090903030303021111110202020205",
        ),
    },
    Case {
        bc: 6,
        name: "bc6-gdk-roundtrip-0",
        size: 512,
        hash: 0x5f48fa889a752ea5,
        packed: concat!(
            "1c11dedededcdcdc060303030303030344fe010101010101232e080808010101ffdb1d1d1d000000",
            "f835404040444444ffdddddddede9fdeec030303030305030101010101010111020202080810082a",
            "0101011d1dff1d165050504040ea40bb39187fb297276fd00a402c84237eaa2098847e5e8afad82f",
            "7e0c355329f27a82e4d89df1ba68702b5da49f5025d596e92060acc67e6c6f231a",
        ),
    },
    Case {
        bc: 6,
        name: "bc6-request",
        size: 1024,
        hash: 0x1f1924f92f74a325,
        packed: concat!(
            "1f1f1f1f1f1f1f1f03830303030303030101010101010101083fa6a6a61010101dff2e2e2e7c7c7c",
            "20f1808080606060131f1f1f1f1f1f1fe203030303030303010101010101011f222222a6a6a6a603",
            "0a0a0a2e2e2e2e01c0c0c080808080107c6013d213c213b213a21392138213721362135213421332",
            "13221312130212f212e212d212c212b212a2129212821272126212521242123212221212120211f2",
            "11e211d211c211b211a2119211821172116211521142113211221112110210f210e210d210c210b2",
            "10a210921082107210621052104210321022101210021001",
        ),
    },
    Case {
        bc: 6,
        name: "bc6-mode1-partition1",
        size: 16,
        hash: 0xdb8765aac1b58ce8,
        packed: concat!(
            "101010101010101004040404040404040101010101040404000002020201010102e0000000000000",
            "01200303030202020200020202050505101010101010101004040404040404041010100101010104",
            "0808080202020200000000000000000409090903030303091111110202020200",
        ),
    },
    Case {
        bc: 6,
        name: "bc6-mode11-partition0",
        size: 16,
        hash: 0x7f13062333c576ce,
        packed: concat!(
            "1010101010101010040404040404040401010101010404040000020202010101c050000000000000",
            "50100303030202020000020202050505101010101010101004040404040404041010100101010104",
            "0808080202020200000000000000005409090903030303001111110202020205",
        ),
    },
    Case {
        bc: 7,
        name: "bc7-ep1-ix92",
        size: 16,
        hash: 0x294124880dfc9244,
        packed: concat!(
            "101010101010101004040404040404040101010101010140000002020202024070e0000000000000",
            "c0200303030303410000020202020241101010101010101004040404040404044004100101010104",
            "4001080202020201000000000000000041020903030303024105110202020205",
        ),
    },
    Case {
        bc: 7,
        name: "bc7-gdk-roundtrip-0",
        size: 512,
        hash: 0xf645543ef6cbd325,
        packed: concat!(
            "1c10dededededede060303030303030301100101010101010c00080808080804ffc01d1d1d1d1d06",
            "f900404040404080fcdedcdddededede50d00303030303030a010101010101038004010208080801",
            "590600011d1d1d08848044504040401d23405023010077a7a7277ea7a7a7a77ea7a7a7a77ea7a7a7",
            "a77aa7a7a7a7baa7a7a7a79fa7a7a7a720a7a7a7a7a0a000",
        ),
    },
    Case {
        bc: 7,
        name: "bc7-request",
        size: 1024,
        hash: 0x774fba5eb1b54b25,
        packed: concat!(
            "1e1e1e1e1e1e1e1e03830a0a0a0a0a040101101010101070083f67676767671e1dff222222222248",
            "20f10e0e0e0e0ea2130202020202051ee2041e1e1e1e1e1e7003030a0a0a0a1e1e01021010101003",
            "4810256767676701a27c0322222222100560840e0e0e0e7c020202026013d213c213b213a2e3e3e3",
            "e3e3e3e313e3e3921382137213621352134213321322134d4d4d4d4d4d4d4d124d130212f212e212",
            "d212c212b212a2129229292929292929122929821272126212521242123212221212121f1f1f1f1f",
            "1f1f1f021f11f211e211d211c211b211a211921182a4a4a4a4a4a4a411a4a4721162115211421132",
            "112211121102109d9d9d9d9d9d9d9df29d10e210d210c210b210a210921082107210621052104210",
            "321022101210021001",
        ),
    },
    Case {
        bc: 7,
        name: "bc7-control100",
        size: 16,
        hash: 0x4d52b523c970c4f6,
        packed: concat!(
            "1010101010101010040404040404040401010101010101400000020202020240e070000000000000",
            "40900303030303410000020202020241101010101010101004040404040404044004100101010104",
            "4001080202020200000000000000002041020903030303184105110202020200",
        ),
    },
];

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
