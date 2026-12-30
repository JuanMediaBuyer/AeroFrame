//! mac: the 64-bit image `umax` programs that `tools/metal/atomics64` runs on this Mac's GPU, through Apple's converter as
//! the native path does and with no Wine (`valu_tests` checks the same translation on a D3D12 device, on Windows only).
//!
//! Not part of the translator's tree: every file of `winmac-shader` is in the shader cache's key, and one more would have
//! every program translated again. To write the programs anew, copy this to `crates/winmac-shader/src/emit/
//! atomics64_tests.rs` **in another checkout**, name it in `emit/mod.rs` (`#[cfg(test)] mod atomics64_tests;`), and there
//! `ATOMICS64_OUT=<folder> cargo test -p winmac-shader --lib write_umax_programs -- --ignored` writes them. Thread `i` of
//! the dispatch takes the maximum of its key into one texel of a 512 x 512 view: `scatter` a texel of its own, more or
//! less, `strand` one texel for eight threads in a row, `pile` one for all of 32. Each under the locks in rounds, reduced
//! to a representative a texel first (`Options::atomic_umax`), and as the host's own atomic.

use super::{lower, shader};
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{io, ir, resource, structure};

const KEYS: [u32; 4] = [0x9E37_79B1, 0x85EB_CA77, 0x2741_9135, 0xC2B2_AE3D];

/// VOP3 `v_mul_lo_u32 vdst, src0, src1`.
fn mul(vdst: u32, src0: u32, src1: u32) -> [u32; 2] {
    [0x35 << 26 | 0x169 << 16 | vdst, src0 | src1 << 9]
}

/// VOP2 `v_lshrrev_b32 vdst, by, v[src]`.
fn shr(vdst: u32, by: u32, src: u32) -> u32 {
    0x16 << 25 | vdst << 17 | src << 9 | (128 + by)
}

fn program(shift: u32, wave64: bool) -> Vec<u32> {
    let mut w = vec![0xBE80_0000 | 5 << 16 | 0x03 << 8 | 0x80]; // s_mov_b32 s5, 0
    w.extend([0x3D << 26 | 0x03 << 18 | 8 << 6 | 4 >> 1, 125 << 25]); // s_load_dwordx8 s[8:15], s[4:5]: the view
    for (s, x) in (16..).zip(KEYS) {
        w.extend([0xBE80_0000 | s << 16 | 0x03 << 8 | 255, x]); // s_mov_b32 s, x
    }
    w.extend(mul(3, 7, if wave64 { 192 } else { 160 })); // v3 = the group's x * its threads
    w.push(0x25 << 25 | 3 << 17 | (256 + 3)); // v3 = v3 + v0: the thread
    w.push(shr(4, shift, 3));
    w.extend(mul(5, 16, 256 + 4));
    w.push(shr(6, 23, 5)); // x
    w.extend(mul(7, 17, 256 + 5));
    w.push(shr(7, 23, 7)); // y
    w.extend(mul(1, 18, 256 + 3)); // the key's low dword
    w.extend(mul(2, 19, 256 + 3));
    w.push(shr(2, 28, 2)); // its high one, 0 to 15: ties are common
    // image_atomic_umax v[1:2], v[6:7], s[8:15] dmask:3, glc clear: no old value is asked for.
    w.extend([0xF000_0000 | 0x17 << 18 | 1 << 12 | 3 << 8 | 1 << 3, 6 | 1 << 8 | (8 >> 2) << 16]);
    w.push(0xBF81_0000);
    w
}

fn lowered(words: &[u32], wave64: bool, (atomic_locks, atomic_lock_rounds, atomic_umax): (bool, bool, bool), writers: bool) -> lower::Lowered {
    let param = |root, user_data, slot| RootParam { root, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data, slot };
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64,
        vgprs: 32,
        layout: vec![param(RootType::Constants, 0, 0), param(RootType::Table, 4, 1), param(RootType::Table, 6, 2)],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 8,
            user_data: 4,
            slot: 1,
        }],
        // Seven user SGPRs, then the group's x.
        io: StageIo::Cs(ComputeIo { rsrc2: 7 << 1 | 1 << 7, threads: [if wave64 { 64 } else { 32 }, 1, 1] }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("track");
    let io = io::raise(&p, &native).expect("io::raise");
    lower::lower(&lower::Parts {
        native: &native,
        p: &p,
        st: &st,
        io: &io,
        res: &res,
        inputs: Vec::new(),
        outputs: Vec::new(),
        prims: Vec::new(),
        mesh_stride: 0,
        atomic_locks,
        atomic_lock_rounds,
        atomic_umax,
        bias_as_gradients: false,
        host_wave32: true,
        narrow_waves: false,
        halves_local: Default::default(),
        // The game runs with these two on (`WINMAC_ATOMIC_LOCK_WRITERS`).
        mac: lower::Mac { lock_helpers: writers, lock_keys: writers, ..Default::default() },
        view_marks: false,
    })
    .expect("lower")
}

#[test]
#[ignore = "writes programs for tools/metal/atomics64"]
fn write_umax_programs() {
    let Ok(out) = std::env::var("ATOMICS64_OUT") else { return };
    let out = std::path::PathBuf::from(out);
    assert_eq!((shader::USER_DATA_SPACE, shader::MEMORY_SPACE, shader::VIEW_MARKS, shader::VIEW_WRITES), (0, 2, 2, 1));
    let [a, b, c, d] = KEYS;
    let mut facts = format!(
        "{} {} {} {} {a} {b} {c} {d}\n",
        shader::VIEW_WRITES_BYTES, shader::ATOMIC_LOCKS_AT, shader::ATOMIC_LOCKS, shader::ATOMIC_LOCKS_GAVE_UP_AT
    );
    for (name, shift) in [("scatter", 0), ("strand", 3), ("pile", 5)] {
        for wave64 in [false, true] {
            let words = program(shift, wave64);
            for (form, locks, writers) in [
                ("rounds", (true, true, false), false),
                ("played", (true, true, false), true),
                ("reduced", (true, true, true), true),
                ("native", (false, false, false), false),
            ] {
                let l = lowered(&words, wave64, locks, writers);
                assert!(l.root_cbvs.is_empty() && l.root_srvs.is_empty() && l.root_uavs.is_empty() && !l.memory && !l.view_addresses);
                let threads = if wave64 { 64 } else { 32 };
                std::fs::write(out.join(format!("{name}-{threads}-{form}.dxil")), &l.dxil).unwrap();
                let dwords = l.user_data.iter().map(|u| u.index + 1).max().unwrap_or(0).next_multiple_of(4).max(4);
                facts += &format!("{name}-{threads}-{form} {shift} {threads} {dwords} {}\n", u8::from(l.view_marks));
            }
        }
    }
    std::fs::write(out.join("facts.txt"), facts).unwrap();
}
