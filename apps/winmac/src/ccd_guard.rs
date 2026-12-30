//! The physics' continuous-collision workers walk a list that other threads take pairs out of, and read what is no
//! longer there: a crash at any time, most often a read of 0x156 at `+0x51C3516`. For the supported build only.
//!
//! - The walk (`+0x5737D0`) counts pairs beforehand and follows the links with no look at them: a shortened list leads
//!   it onto pair 0, which is no pair. The guard ends the walk there.
//! - The test (`+0x2FEAC0`) and what takes its answer (`+0x51C3480`) turn two handles into objects: they compare a
//!   generation or do not, and test neither the index nor the object. The guards do all three, and a pair with an
//!   object gone counts as one that does not touch, which is the test's own answer for a stale handle.
//!
//! A pair whose objects are both there takes the title's way unchanged. `WINMAC_CCD_GUARD=1` places the four guards;
//! off by default: the fault was never seen on a Mac, and no game was played with them here.
//!
//! From PengVIn (`ccd_pair_lookup.rs`, GPL-3.0; see NOTICE); every address was checked against the supported build.

use winmac_loader::detour::{self, absolute_jump};

/// Global `phLevelNew*` pointer RVA.
const PH_LEVEL_RVA: usize = 0xABB_F348;

// --- 1. Active-pair list walker (`+0x573_7D0`) -------------------------------------------------

/// `mov ecx, eax; sub ecx, r14d; jbe +0x573_839`.
const WALKER_ADVANCE_AT: usize = 0x573_81C;
const WALKER_ADVANCE: [u8; 7] = [0x89, 0xC1, 0x44, 0x29, 0xF1, 0x76, 0x16];

/// Inner advance loop `+0x573_823..+0x573_839`.
const WALKER_LOOP_AT: usize = 0x573_823;
const WALKER_LOOP: [u8; 22] = [
    0x0F, 0xB7, 0xD5, 0x48, 0x8D, 0x14, 0xD2, 0xC1, 0xE2, 0x04, 0xFF, 0xC9, 0x0F, 0xB7, 0x6C, 0x13,
    0x4E, 0x75, 0xED, 0x41, 0x89, 0xC6,
];

/// Pair pointer calculation and `call +0x51C_3480`.
const WALKER_CALL_AT: usize = 0x573_839;
const WALKER_CALL: [u8; 21] = [
    0x0F, 0xB7, 0xC5, 0x48, 0x89, 0xF2, 0x48, 0x8D, 0x0C, 0xC0, 0xC1, 0xE1, 0x04, 0x48, 0x01, 0xD9,
    0xE8, 0x32, 0xFC, 0xC4, 0x04,
];

/// Clean epilogue of `+0x573_7D0`: `add rsp, 0x20; pop rbx..r14; ret`.
const WALKER_EPILOGUE_AT: usize = 0x573_86C;
const WALKER_EPILOGUE: [u8; 11] = [
    0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3,
];

// --- 2. CCD test (`+0x2FE_AC0`) ----------------------------------------------------------------

/// Entry setup before `instTable` lookup (`mov r10, rdx .. mov rbx, r9`).
const CCD_HEAD_AT: usize = 0x2FE_B2D;
const CCD_HEAD: [u8; 27] = [
    0x49, 0x89, 0xD2, 0x8B, 0x41, 0x04, 0x48, 0x8B, 0x15, 0x0E, 0x08, 0x8C, 0x0A, 0x4C, 0x89, 0x84,
    0x24, 0xA8, 0x00, 0x00, 0x00, 0x49, 0x89, 0xCE, 0x4C, 0x89, 0xCB,
];

/// `movzx ecx, ax; mov r8d, eax` (displaced by stub 2).
const CCD_LOOKUP_1_AT: usize = 0x2FE_B48;
const CCD_LOOKUP_1: [u8; 6] = [0x0F, 0xB7, 0xC8, 0x41, 0x89, 0xC0];

/// `test byte ptr [r14 + 0x68], 0x4; je +0x2FF_167`.
const CCD_FLAG_TEST_AT: usize = 0x2FE_BA5;
const CCD_FLAG_TEST: [u8; 11] = [
    0x41, 0xF6, 0x46, 0x68, 0x04, 0x0F, 0x84, 0xB7, 0x05, 0x00, 0x00,
];

/// Continuation after both instances and CCD flag are validated.
const CCD_CONT_AT: usize = 0x2FE_BB0;
const CCD_CONT: [u8; 11] = [
    0x41, 0x0F, 0xB7, 0x76, 0x5C, 0x81, 0xFE, 0xFF, 0xFF, 0x00, 0x00,
];

/// Zero-return epilogue: `xor r12d, r12d; vmovaps xmm6, [rsp + 0x410]`.
const CCD_EXIT_ZERO_AT: usize = 0x2FF_164;
const CCD_EXIT_ZERO: [u8; 12] = [
    0x45, 0x31, 0xE4, 0xC5, 0xF8, 0x28, 0xB4, 0x24, 0x10, 0x04, 0x00, 0x00,
];

// --- 3. CCD pair processor (`+0x51C_3480`) -----------------------------------------------------

/// `call +0x2FE_AC0`.
const PROCESS_CALL_CCD_AT: usize = 0x51C_34D7;
const PROCESS_CALL_CCD: [u8; 5] = [0xE8, 0xE4, 0xB5, 0x13, 0xFB];

/// `mov edx, [rsi + 0x4]; mov rcx, rsi` (displaced by stub 3).
const PROCESS_LOOKUP_AT: usize = 0x51C_34DC;
const PROCESS_LOOKUP: [u8; 6] = [0x8B, 0x56, 0x04, 0x48, 0x89, 0xF1];

/// `mov rsi, qword ptr [rip + 0x59FBE5F]` (`PH_LEVEL_RVA`).
const PROCESS_LEVEL_LOAD_AT: usize = 0x51C_34E2;
const PROCESS_LEVEL_LOAD: [u8; 7] = [0x48, 0x8B, 0x35, 0x5F, 0xBE, 0x9F, 0x05];

/// Unguarded `handle0` lookup and `cmp byte ptr [rdx + 0x156], 0x3` through `mov r8b, 0x1`.
const PROCESS_FAULT_SITE_AT: usize = 0x51C_350A;
const PROCESS_FAULT_SITE: [u8; 38] = [
    0x44, 0x0F, 0xB7, 0x09, 0x41, 0xC1, 0xE1, 0x04, 0x4A, 0x8B, 0x14, 0x0A, 0x80, 0xBA, 0x56, 0x01,
    0x00, 0x00, 0x03, 0x74, 0x26, 0x41, 0x80, 0xB8, 0x56, 0x01, 0x00, 0x00, 0x03, 0x75, 0x21, 0x48,
    0x8B, 0x52, 0x20, 0x41, 0xB0, 0x01,
];

/// `call +0x51C_3650` (clear CCD slot) followed by the clean epilogue at `+0x51C_3539`.
const PROCESS_CLEAR_CALL_AT: usize = 0x51C_3534;
const PROCESS_CLEAR_CALL: [u8; 17] = [
    0xE8, 0x17, 0x01, 0x00, 0x00, 0x90, 0x48, 0x81, 0xC4, 0xB0, 0x00, 0x00, 0x00, 0x5B, 0x5F, 0x5E,
    0xC3,
];
const PROCESS_EPILOGUE_AT: usize = 0x51C_3539;

/// Continuation after fixed-vs-dynamic collider selection (`eax != 0`).
const PROCESS_HIT_CONT_AT: usize = 0x51C_3556;
const PROCESS_HIT_CONT: [u8; 13] = [
    0x48, 0x85, 0xD2, 0x41, 0x0F, 0x95, 0xC1, 0x45, 0x20, 0xC8, 0x83, 0xF8, 0x01,
];

// --- 4. Tail instance lookup in `+0x51C_3480` (`+0x51C_3608`) ----------------------------------

/// `movzx eax, cx; mov edx, ecx` (displaced by stub 4).
const PROCESS_TAIL_IDX_AT: usize = 0x51C_3608;
const PROCESS_TAIL_IDX: [u8; 5] = [0x0F, 0xB7, 0xC1, 0x89, 0xCA];

/// `mov rcx, [rsi + 0x28]; shr edx, 0x10; shl eax, 0x4; cmp word ptr [rcx + rax + 0x8], dx`.
const PROCESS_TAIL_TABLE_AT: usize = 0x51C_360D;
const PROCESS_TAIL_TABLE: [u8; 15] = [
    0x48, 0x8B, 0x4E, 0x28, 0xC1, 0xEA, 0x10, 0xC1, 0xE0, 0x04, 0x66, 0x39, 0x54, 0x01, 0x08,
];

const ANCHORS: [(usize, &[u8]); 17] = [
    (WALKER_ADVANCE_AT, &WALKER_ADVANCE),
    (WALKER_LOOP_AT, &WALKER_LOOP),
    (WALKER_CALL_AT, &WALKER_CALL),
    (WALKER_EPILOGUE_AT, &WALKER_EPILOGUE),
    (CCD_HEAD_AT, &CCD_HEAD),
    (CCD_LOOKUP_1_AT, &CCD_LOOKUP_1),
    (CCD_FLAG_TEST_AT, &CCD_FLAG_TEST),
    (CCD_CONT_AT, &CCD_CONT),
    (CCD_EXIT_ZERO_AT, &CCD_EXIT_ZERO),
    (PROCESS_CALL_CCD_AT, &PROCESS_CALL_CCD),
    (PROCESS_LOOKUP_AT, &PROCESS_LOOKUP),
    (PROCESS_LEVEL_LOAD_AT, &PROCESS_LEVEL_LOAD),
    (PROCESS_FAULT_SITE_AT, &PROCESS_FAULT_SITE),
    (PROCESS_CLEAR_CALL_AT, &PROCESS_CLEAR_CALL),
    (PROCESS_HIT_CONT_AT, &PROCESS_HIT_CONT),
    (PROCESS_TAIL_IDX_AT, &PROCESS_TAIL_IDX),
    (PROCESS_TAIL_TABLE_AT, &PROCESS_TAIL_TABLE),
];

fn patch_rel8(code: &mut [u8], pos: usize, target: usize) {
    let rel = isize::try_from(target)
        .expect("target fits isize")
        .checked_sub(isize::try_from(pos + 1).expect("pos fits isize"))
        .expect("rel8 diff fits isize");
    code[pos] = i8::try_from(rel).expect("rel8 in range") as u8;
}

fn patch_rel32(code: &mut [u8], pos: usize, target: usize) {
    let rel = isize::try_from(target)
        .expect("target fits isize")
        .checked_sub(isize::try_from(pos + 4).expect("pos fits isize"))
        .expect("rel32 diff fits isize");
    let bytes = i32::try_from(rel).expect("rel32 in range").to_le_bytes();
    code[pos..pos + 4].copy_from_slice(&bytes);
}

/// Guards `+0x573_7D0`'s active-pair linked-list advance loop against reaching sentinel `pair[0]`.
fn walker_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(80);
    // test bp, bp; je epilogue
    code.extend_from_slice(&[0x66, 0x85, 0xED, 0x74, 0x00]);
    let je_ep1 = code.len() - 1;
    // mov ecx, eax; sub ecx, r14d; jbe done
    code.extend_from_slice(&[0x89, 0xC1, 0x44, 0x29, 0xF1, 0x76, 0x00]);
    let jbe_done = code.len() - 1;
    let loop_top = code.len();
    // movzx edx, bp; lea rdx, [rdx + rdx*8]; shl edx, 4; movzx ebp, word ptr [rbx + rdx + 0x4E]
    code.extend_from_slice(&[
        0x0F, 0xB7, 0xD5, 0x48, 0x8D, 0x14, 0xD2, 0xC1, 0xE2, 0x04, 0x0F, 0xB7, 0x6C, 0x13, 0x4E,
    ]);
    // test bp, bp; je epilogue
    code.extend_from_slice(&[0x66, 0x85, 0xED, 0x74, 0x00]);
    let je_ep2 = code.len() - 1;
    // dec ecx; jne loop_top; mov r14d, eax
    code.extend_from_slice(&[0xFF, 0xC9, 0x75, 0x00]);
    let jne_loop = code.len() - 1;
    code.extend_from_slice(&[0x41, 0x89, 0xC6]);
    let done = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(WALKER_CALL_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(WALKER_EPILOGUE_AT)));
    patch_rel8(&mut code, je_ep1, epilogue);
    patch_rel8(&mut code, jbe_done, done);
    patch_rel8(&mut code, je_ep2, epilogue);
    patch_rel8(&mut code, jne_loop, loop_top);
    code
}

/// Checks the CCD flag first, then bounds-, generation-, and null-checks both `instTable` lookups
/// in `+0x2FE_AC0`, returning `0` via `+0x2FF_164` if either object is missing.
fn ccd_lookup_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(200);
    let mut to_zero = Vec::new();
    let emit_jcc_zero = |code: &mut Vec<u8>, to_zero: &mut Vec<usize>, op: [u8; 2]| {
        code.extend_from_slice(&op);
        to_zero.push(code.len());
        code.extend_from_slice(&[0; 4]);
    };

    // test byte ptr [r14 + 0x68], 4; je exit_zero
    code.extend_from_slice(&[0x41, 0xF6, 0x46, 0x68, 0x04]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);
    // test rdx, rdx; je exit_zero
    code.extend_from_slice(&[0x48, 0x85, 0xD2]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);
    // mov r9d, [rdx + 0x24]; mov r11, [rdx + 0x28]; test r11, r11; je exit_zero
    code.extend_from_slice(&[
        0x44, 0x8B, 0x4A, 0x24, 0x4C, 0x8B, 0x5A, 0x28, 0x4D, 0x85, 0xDB,
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]);

    // handle1 (eax) -> r15
    code.extend_from_slice(&[0x0F, 0xB7, 0xC8, 0x44, 0x39, 0xC9]); // movzx ecx, ax; cmp ecx, r9d
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x83]); // jae exit_zero
    code.extend_from_slice(&[
        0x41, 0x89, 0xC0, // mov r8d, eax
        0x41, 0xC1, 0xE8, 0x10, // shr r8d, 0x10
        0xC1, 0xE1, 0x04, // shl ecx, 4
        0x66, 0x45, 0x39, 0x44, 0x0B, 0x08, // cmp word ptr [r11 + rcx + 8], r8w
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x85]); // jne exit_zero
    code.extend_from_slice(&[0x4D, 0x8B, 0x3C, 0x0B, 0x4D, 0x85, 0xFF]); // mov r15, [r11+rcx]; test r15, r15
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]); // je exit_zero

    // handle0 ([r14]) -> r13
    code.extend_from_slice(&[
        0x41, 0x8B, 0x16, // mov edx, dword ptr [r14]
        0x0F, 0xB7, 0xCA, // movzx ecx, dx
        0x44, 0x39, 0xC9, // cmp ecx, r9d
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x83]); // jae exit_zero
    code.extend_from_slice(&[
        0xC1, 0xEA, 0x10, // shr edx, 0x10
        0xC1, 0xE1, 0x04, // shl ecx, 4
        0x66, 0x41, 0x39, 0x54, 0x0B, 0x08, // cmp word ptr [r11 + rcx + 8], dx
    ]);
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x85]); // jne exit_zero
    code.extend_from_slice(&[0x4D, 0x8B, 0x2C, 0x0B, 0x4D, 0x85, 0xED]); // mov r13, [r11+rcx]; test r13, r13
    emit_jcc_zero(&mut code, &mut to_zero, [0x0F, 0x84]); // je exit_zero

    // Complete register and stack state expected at CCD_CONT_AT.
    code.extend_from_slice(&[
        0x45, 0x31, 0xE4, // xor r12d, r12d
        0x4C, 0x89, 0x94, 0x24, 0xF0, 0x00, 0x00, 0x00, // mov [rsp + 0xF0], r10
        0x4C, 0x89, 0xAC, 0x24, 0x88, 0x00, 0x00, 0x00, // mov [rsp + 0x88], r13
        0x4C, 0x89, 0xBC, 0x24, 0x90, 0x00, 0x00, 0x00, // mov [rsp + 0x90], r15
    ]);
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CCD_CONT_AT)));
    let exit_zero = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(CCD_EXIT_ZERO_AT)));
    for pos in to_zero {
        patch_rel32(&mut code, pos, exit_zero);
    }
    code
}

/// Skips unused `instTable` lookups in `+0x51C_3480` when `+0x2FE_AC0` returned `0`, and guards
/// both handle lookups with bounds, generation, and null checks on the hit path.
fn process_lookup_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(256);
    let mut to_epilogue = Vec::new();
    let emit_jcc_ep = |code: &mut Vec<u8>, to_epilogue: &mut Vec<usize>, op: [u8; 2]| {
        code.extend_from_slice(&op);
        to_epilogue.push(code.len());
        code.extend_from_slice(&[0; 4]);
    };

    // mov rcx, rsi; test eax, eax; je call_clear
    code.extend_from_slice(&[0x48, 0x89, 0xF1, 0x85, 0xC0, 0x0F, 0x84, 0, 0, 0, 0]);
    let je_clear = code.len() - 4;

    // movabs rsi, base + PH_LEVEL_RVA; mov rsi, [rsi]; test rsi, rsi; je epilogue
    code.extend_from_slice(&[0x48, 0xBE]);
    code.extend_from_slice(&(base.wrapping_add(PH_LEVEL_RVA) as u64).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x8B, 0x36, 0x48, 0x85, 0xF6]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);
    // mov r10d, [rsi + 0x24]; mov r11, [rsi + 0x28]; test r11, r11; je epilogue
    code.extend_from_slice(&[
        0x44, 0x8B, 0x56, 0x24, 0x4C, 0x8B, 0x5E, 0x28, 0x4D, 0x85, 0xDB,
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]);

    // handle1 ([rcx + 4]) -> r8
    code.extend_from_slice(&[
        0x8B, 0x51, 0x04, // mov edx, dword ptr [rcx + 4]
        0x44, 0x0F, 0xB7, 0xC2, // movzx r8d, dx
        0x45, 0x39, 0xD0, // cmp r8d, r10d
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x83]); // jae epilogue
    code.extend_from_slice(&[
        0x41, 0x89, 0xD1, // mov r9d, edx
        0x41, 0xC1, 0xE9, 0x10, // shr r9d, 0x10
        0x41, 0xC1, 0xE0, 0x04, // shl r8d, 4
        0x66, 0x47, 0x39, 0x4C, 0x03, 0x08, // cmp word ptr [r11 + r8 + 8], r9w
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x85]); // jne epilogue
    code.extend_from_slice(&[0x4F, 0x8B, 0x04, 0x03, 0x4D, 0x85, 0xC0]); // mov r8, [r11+r8]; test r8, r8
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]); // je epilogue

    // handle0 ([rcx]) -> rdx
    code.extend_from_slice(&[
        0x44, 0x8B, 0x09, // mov r9d, dword ptr [rcx]
        0x41, 0x0F, 0xB7, 0xD1, // movzx edx, r9w
        0x44, 0x39, 0xD2, // cmp edx, r10d
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x83]); // jae epilogue
    code.extend_from_slice(&[
        0x41, 0xC1, 0xE9, 0x10, // shr r9d, 0x10
        0xC1, 0xE2, 0x04, // shl edx, 4
        0x66, 0x45, 0x39, 0x4C, 0x13, 0x08, // cmp word ptr [r11 + rdx + 8], r9w
    ]);
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x85]); // jne epilogue
    code.extend_from_slice(&[0x49, 0x8B, 0x14, 0x13, 0x48, 0x85, 0xD2]); // mov rdx, [r11+rdx]; test rdx, rdx
    emit_jcc_ep(&mut code, &mut to_epilogue, [0x0F, 0x84]); // je epilogue

    // Fixed-vs-dynamic collider selection (identical to retail +0x51C_3516..+0x51C_3550).
    code.extend_from_slice(&[0x80, 0xBA, 0x56, 0x01, 0x00, 0x00, 0x03, 0x74, 0x00]);
    let je_inst0 = code.len() - 1;
    code.extend_from_slice(&[0x41, 0x80, 0xB8, 0x56, 0x01, 0x00, 0x00, 0x03, 0x75, 0x00]);
    let jne_none = code.len() - 1;
    code.extend_from_slice(&[0x48, 0x8B, 0x52, 0x20, 0x41, 0xB0, 0x01, 0xEB, 0x00]);
    let jmp_hit1 = code.len() - 1;

    let inst0_fixed = code.len();
    code.extend_from_slice(&[0x49, 0x8B, 0x50, 0x20, 0x41, 0xB0, 0x01, 0xEB, 0x00]);
    let jmp_hit2 = code.len() - 1;

    let no_fixed = code.len();
    code.extend_from_slice(&[0x45, 0x31, 0xC0, 0x31, 0xD2]); // xor r8d, r8d; xor edx, edx

    let hit_cont = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_HIT_CONT_AT)));
    let call_clear = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_CLEAR_CALL_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_EPILOGUE_AT)));

    patch_rel32(&mut code, je_clear, call_clear);
    for pos in to_epilogue {
        patch_rel32(&mut code, pos, epilogue);
    }
    patch_rel8(&mut code, je_inst0, inst0_fixed);
    patch_rel8(&mut code, jne_none, no_fixed);
    patch_rel8(&mut code, jmp_hit1, hit_cont);
    patch_rel8(&mut code, jmp_hit2, hit_cont);
    code
}

/// Bounds-checks the tail `instTable` index at `+0x51C_3608` against `[g_phLevel + 0x24]`.
fn process_tail_guard_stub(base: usize) -> Vec<u8> {
    let mut code = Vec::with_capacity(48);
    // movzx eax, cx; mov edx, ecx; cmp eax, dword ptr [rsi + 0x24]; jae epilogue
    code.extend_from_slice(&[0x0F, 0xB7, 0xC1, 0x89, 0xCA, 0x3B, 0x46, 0x24, 0x73, 0x00]);
    let jae_ep = code.len() - 1;
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_TAIL_TABLE_AT)));
    let epilogue = code.len();
    code.extend_from_slice(&absolute_jump(base.wrapping_add(PROCESS_EPILOGUE_AT)));
    patch_rel8(&mut code, jae_ep, epilogue);
    code
}

/// The four places, the bytes each jump covers, and what goes there.
fn sites(base: usize) -> [(usize, &'static [u8], Vec<u8>); 4] {
    [
        (WALKER_ADVANCE_AT, &WALKER_ADVANCE, walker_guard_stub(base)),
        (CCD_LOOKUP_1_AT, &CCD_LOOKUP_1, ccd_lookup_guard_stub(base)),
        (PROCESS_LOOKUP_AT, &PROCESS_LOOKUP, process_lookup_guard_stub(base)),
        (PROCESS_TAIL_IDX_AT, &PROCESS_TAIL_IDX, process_tail_guard_stub(base)),
    ]
}

/// `WINMAC_CCD_GUARD=1` places them.
///
/// # Safety
/// As [`install`].
pub(crate) unsafe fn install_if_asked(base: usize, size: usize) {
    if matches!(std::env::var("WINMAC_CCD_GUARD").ok().as_deref().map(str::trim), Some("1" | "on")) {
        // SAFETY: the caller's promise.
        match unsafe { install(base, size) } {
            Ok(()) => println!("physics guard  on (a contact pair whose object is gone is passed by)"),
            Err(why) => println!("physics guard  left out: {why}"),
        }
    }
}

/// Places the four guards, all or none; `size` is the mapped image's.
///
/// # Safety
/// `base` is the mapped title image; no title thread runs yet.
unsafe fn install(base: usize, size: usize) -> Result<(), String> {
    let same = |&(at, want): &(usize, &[u8])| {
        // SAFETY: inside the mapped image, by the test before it.
        at + want.len() <= size && unsafe { std::slice::from_raw_parts((base + at) as *const u8, want.len()) } == want
    };
    if !ANCHORS.iter().all(same) {
        return Err("the title's code is not as expected".to_owned());
    }
    let sites = sites(base);
    for (n, (at, old, stub)) in sites.iter().enumerate() {
        // SAFETY: whole instructions, compared above, that no branch enters but at their first; the stubs go on only
        // at places compared above; no title thread runs.
        if let Err(e) = unsafe { detour::jump_stub(base + at, old, stub) } {
            for (at, old, _) in &sites[..n] {
                // SAFETY: as above: the jump that was just written there.
                unsafe {
                    let now = std::slice::from_raw_parts((base + at) as *const u8, old.len()).to_vec();
                    let _ = detour::patch(base + at, &now, old);
                }
            }
            return Err(format!("not placed: {e}"));
        }
    }
    Ok(())
}

/// The guards run as code: entered with the title's registers at their site, they leave at one of its addresses, where
/// the test catches them.
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *const core::ffi::c_void, size: usize, kind: u32, protect: u32) -> *mut core::ffi::c_void;
    }

    /// rax, rcx, rdx, rbx, rbp, rsi, rdi, r8 to r15, then where the guard left.
    #[unsafe(no_mangle)]
    static mut WINMAC_CCD_TEST_REGS: [u64; 16] = [0; 16];
    #[unsafe(no_mangle)]
    static mut WINMAC_CCD_TEST_STACK: u64 = 0;
    const NAMES: [&str; 15] =
        ["rax", "rcx", "rdx", "rbx", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15"];
    std::arch::global_asm!(
        ".globl winmac_ccd_test_enter",
        "winmac_ccd_test_enter:",
        "push rbx; push rbp; push rsi; push rdi; push r12; push r13; push r14; push r15",
        "mov [rip + WINMAC_CCD_TEST_STACK], rsp",
        "sub rsp, 0x508",
        "push rcx",
        "lea rax, [rip + WINMAC_CCD_TEST_REGS]",
        "mov rcx, [rax + 8]; mov rdx, [rax + 16]; mov rbx, [rax + 24]; mov rbp, [rax + 32]; mov rsi, [rax + 40]",
        "mov rdi, [rax + 48]; mov r8, [rax + 56]; mov r9, [rax + 64]; mov r10, [rax + 72]; mov r11, [rax + 80]",
        "mov r12, [rax + 88]; mov r13, [rax + 96]; mov r14, [rax + 104]; mov r15, [rax + 112]; mov rax, [rax]",
        "ret",
        ".globl winmac_ccd_test_leave",
        "winmac_ccd_test_leave:", // the place's number is on the stack
        "pop qword ptr [rip + WINMAC_CCD_TEST_REGS + 120]",
        "mov [rip + WINMAC_CCD_TEST_REGS], rax",
        "lea rax, [rip + WINMAC_CCD_TEST_REGS]",
        "mov [rax + 8], rcx; mov [rax + 16], rdx; mov [rax + 24], rbx; mov [rax + 32], rbp; mov [rax + 40], rsi",
        "mov [rax + 48], rdi; mov [rax + 56], r8; mov [rax + 64], r9; mov [rax + 72], r10; mov [rax + 80], r11",
        "mov [rax + 88], r12; mov [rax + 96], r13; mov [rax + 104], r14; mov [rax + 112], r15",
        "mov rsp, [rip + WINMAC_CCD_TEST_STACK]",
        "pop r15; pop r14; pop r13; pop r12; pop rdi; pop rsi; pop rbp; pop rbx",
        "ret",
    );
    unsafe extern "system" {
        fn winmac_ccd_test_enter(to: usize);
        fn winmac_ccd_test_leave();
    }

    /// The title's address space with nothing in it but the places the guards leave to and its physics level.
    struct Title {
        base: usize,
        guards: Vec<(usize, usize)>,
    }
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const LEAVE: [usize; 8] = [
        WALKER_CALL_AT,
        WALKER_EPILOGUE_AT,
        CCD_CONT_AT,
        CCD_EXIT_ZERO_AT,
        PROCESS_HIT_CONT_AT,
        PROCESS_CLEAR_CALL_AT,
        PROCESS_EPILOGUE_AT,
        PROCESS_TAIL_TABLE_AT,
    ];

    fn room(at: usize, size: usize, kind: u32) -> usize {
        // SAFETY: new memory, or a page of our own reservation.
        let got = unsafe { VirtualAlloc(at as *const _, size, kind, 0x40) } as usize;
        assert_ne!(got, 0);
        got
    }

    impl Title {
        fn new(level: usize) -> Self {
            let base = room(0, 0xAC0_0000, 0x2000);
            let page = |rva: usize| room((base + rva) & !0xFFF, 0x1000, 0x1000);
            // Far pieces: `push number; jmp leave`.
            let far = page(0x1000);
            for (n, at) in LEAVE.into_iter().enumerate() {
                page(at);
                let piece = far + n * 32;
                let mut code = vec![0x6A, n as u8];
                code.extend_from_slice(&absolute_jump(winmac_ccd_test_leave as *const () as usize));
                let mut near = vec![0xE9];
                near.extend_from_slice(&((piece as i64 - (base + at + 5) as i64) as i32).to_le_bytes());
                // SAFETY: the pages just made.
                unsafe {
                    std::ptr::copy_nonoverlapping(code.as_ptr(), piece as *mut u8, code.len());
                    std::ptr::copy_nonoverlapping(near.as_ptr(), (base + at) as *mut u8, near.len());
                }
            }
            page(PH_LEVEL_RVA);
            // SAFETY: as above.
            unsafe { ((base + PH_LEVEL_RVA) as *mut u64).write_unaligned(level as u64) };
            let guards = sites(base)
                .into_iter()
                .map(|(site, _, stub)| {
                    let at = room(0, 0x1000, 0x3000);
                    // SAFETY: as above.
                    unsafe { std::ptr::copy_nonoverlapping(stub.as_ptr(), at as *mut u8, stub.len()) };
                    (site, at)
                })
                .collect();
            Self { base, guards }
        }

        /// Runs the guard of `site` with these registers; the place it leaves to and the registers then.
        fn run(&self, site: usize, given: &[(&str, u64)]) -> (usize, impl Fn(&str) -> u64 + use<>) {
            let mut regs = [0xDEAD_BEEF_0000_0000u64; 16];
            let index = |name: &str| NAMES.iter().position(|n| *n == name).expect("a register");
            given.iter().for_each(|(name, value)| regs[index(name)] = *value);
            let at = self.guards.iter().find(|(s, _)| *s == site).expect("a guard").1;
            // SAFETY: one test at a time; the guard changes only registers, which `enter` saves, and its own stack.
            let after = unsafe {
                (&raw mut WINMAC_CCD_TEST_REGS).write(regs);
                winmac_ccd_test_enter(at);
                (&raw const WINMAC_CCD_TEST_REGS).read()
            };
            (LEAVE[after[15] as usize], move |name: &str| after[index(name)])
        }
    }

    /// Objects: a type at +0x156 (3 fixed) and a collider at +0x20.
    fn object(kind: u8, collider: u64) -> Vec<u8> {
        let mut o = vec![0u8; 0x200];
        o[0x156] = kind;
        o[0x20..0x28].copy_from_slice(&collider.to_le_bytes());
        o
    }

    struct Level {
        _objects: Vec<Vec<u8>>,
        _table: Vec<[u64; 2]>,
        head: Vec<u8>,
        at: Vec<u64>,
    }
    /// Slots: 0 and 1 movable, 2 fixed, 3 empty; generation 7 each.
    fn level() -> Level {
        let objects = vec![object(1, 0xA0), object(1, 0xA1), object(3, 0xA2)];
        let mut at: Vec<u64> = objects.iter().map(|o| o.as_ptr() as u64).collect();
        at.push(0);
        let table: Vec<[u64; 2]> = at.iter().map(|&o| [o, 7]).collect();
        let mut head = vec![0u8; 0x40];
        head[0x24..0x28].copy_from_slice(&(table.len() as u32).to_le_bytes());
        head[0x28..0x30].copy_from_slice(&(table.as_ptr() as u64).to_le_bytes());
        Level { _objects: objects, _table: table, head, at }
    }
    const fn handle(slot: u32) -> u32 {
        7 << 16 | slot
    }
    /// Handles whose object is not there: emptied, used again since, past the table.
    const GONE: [u32; 3] = [handle(3), 6 << 16 | 1, handle(4)];
    fn pair(one: u32, two: u32, flags: u8) -> Vec<u8> {
        let mut p = vec![0u8; 0x90];
        p[..4].copy_from_slice(&one.to_le_bytes());
        p[4..8].copy_from_slice(&two.to_le_bytes());
        p[0x68] = flags;
        p
    }

    #[test]
    fn the_walk_ends_where_the_list_does() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let title = Title::new(0);
        // Pairs of 0x90 bytes, the next one's number at +0x4E: 1 -> 2 -> 5 -> 0.
        let mut pairs = vec![0u8; 0x90 * 8];
        for (from, to) in [(1usize, 2u16), (2, 5), (5, 0)] {
            pairs[from * 0x90 + 0x4E..][..2].copy_from_slice(&to.to_le_bytes());
        }
        let walk = |now: u64, have: u64, want: u64| {
            title.run(WALKER_ADVANCE_AT, &[("rbx", pairs.as_ptr() as u64), ("rbp", now), ("r14", have), ("rax", want)])
        };
        for (now, have, want, found) in [(1, 0, 0, 1), (1, 0, 1, 2), (1, 0, 2, 5), (2, 1, 2, 5), (5, 2, 2, 5)] {
            let (to, reg) = walk(now, have, want);
            assert_eq!((to, reg("rbp") as u16, reg("r14")), (WALKER_CALL_AT, found, want), "{now} {have} {want}");
        }
        for (now, have, want) in [(1, 0, 3), (1, 0, 900), (5, 2, 3), (0, 0, 0), (0, 3, 9)] {
            assert_eq!(walk(now, have, want).0, WALKER_EPILOGUE_AT, "{now} {have} {want}");
        }
    }

    #[test]
    fn a_pair_with_an_object_gone_does_not_touch() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let level = level();
        let at = level.head.as_ptr() as u64;
        let title = Title::new(at as usize);
        let test = |one: u32, two: u32, flags: u8, level: u64| {
            let p = pair(one, two, flags);
            title.run(CCD_LOOKUP_1_AT, &[("r14", p.as_ptr() as u64), ("rax", u64::from(two)), ("rdx", level), ("r10", 0x55)])
        };
        for (one, two) in [(0u32, 1u32), (1, 0), (2, 1), (0, 2)] {
            let (to, reg) = test(handle(one), handle(two), 4, at);
            assert_eq!(to, CCD_CONT_AT);
            assert_eq!((reg("r13"), reg("r15"), reg("r12")), (level.at[one as usize], level.at[two as usize], 0));
            assert_eq!((reg("r10"), reg("rbx"), reg("rsi")), (0x55, 0xDEAD_BEEF_0000_0000, 0xDEAD_BEEF_0000_0000));
        }
        for gone in GONE {
            assert_eq!(test(gone, handle(1), 4, at).0, CCD_EXIT_ZERO_AT, "{gone:#x}");
            assert_eq!(test(handle(1), gone, 4, at).0, CCD_EXIT_ZERO_AT, "{gone:#x}");
        }
        assert_eq!(test(handle(0), handle(1), 0xFB, at).0, CCD_EXIT_ZERO_AT, "not a pair to test");
        assert_eq!(test(handle(0), handle(1), 4, 0).0, CCD_EXIT_ZERO_AT, "no level");
    }

    #[test]
    fn the_answer_is_used_only_with_both_objects_there() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let level = level();
        let title = Title::new(level.head.as_ptr() as usize);
        let take = |one: u32, two: u32, touched: u64| {
            let p = pair(one, two, 4);
            let (to, reg) = title.run(PROCESS_LOOKUP_AT, &[("rsi", p.as_ptr() as u64), ("rax", touched)]);
            (to, reg("rcx") == p.as_ptr() as u64, reg("rax") == touched, reg("rdx"), reg("r8") as u8)
        };
        // As the title's own code (+0x51C3516): beside a fixed one the other's collider and 1; none fixed gives 0 and 0.
        for (one, two, collider, fixed) in [(0, 1, 0, 0), (2, 1, 0xA1, 1), (1, 0, 0, 0), (0, 2, 0xA0, 1), (2, 2, 0xA2, 1)] {
            assert_eq!(take(handle(one), handle(two), 1), (PROCESS_HIT_CONT_AT, true, true, collider, fixed), "{one} {two}");
        }
        for gone in GONE {
            for pair in [(gone, handle(1)), (handle(1), gone)] {
                assert_eq!(take(pair.0, pair.1, 1).0, PROCESS_EPILOGUE_AT, "{gone:#x}");
                let (to, same, ..) = take(pair.0, pair.1, 0);
                assert_eq!((to, same), (PROCESS_CLEAR_CALL_AT, true), "no touch: neither object is looked at");
            }
        }
    }

    #[test]
    fn the_last_lookup_stays_in_the_table() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let level = level();
        let title = Title::new(0);
        for (h, to) in [(handle(0), PROCESS_TAIL_TABLE_AT), (handle(3), PROCESS_TAIL_TABLE_AT), (handle(4), PROCESS_EPILOGUE_AT), (u32::MAX, PROCESS_EPILOGUE_AT)] {
            let (went, reg) = title.run(PROCESS_TAIL_IDX_AT, &[("rcx", u64::from(h)), ("rsi", level.head.as_ptr() as u64)]);
            assert_eq!(went, to, "{h:#x}");
            assert_eq!((reg("rax"), reg("rdx")), (u64::from(h & 0xFFFF), u64::from(h)));
        }
    }
}
