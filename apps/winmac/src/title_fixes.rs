//! Two fixes of the title's own races, for the supported build
//! only, ported from earlier GPL-3.0-or-later projects (see NOTICE):
//!
//! - The range allocator (first by vMohammad24 in
//!   Victory-xmem PR #466). Its slot ensure reads a slot's two sizes outside
//!   the allocator's lock, so two workers can both pass the size test and
//!   overwrite a live node: the free lists take a cycle (a walker spins, the
//!   game hangs) or a link becomes -1, which `is_free_node` accepts and the
//!   merge scales into a write far outside the array (a crash). The slot
//!   ensure is wrapped whole in the allocator's own recursive lock, and the
//!   free-node head check's `je` becomes `jbe`, so -1 is never free.
//!   `WINMAC_RANGE_FIX=0` leaves both out.
//! - The rain height range. In rain the height-map build reads the rain
//!   volume's top and bottom when the render thread records it, by when the
//!   next tick may have written the next frame's, so the ground fog jumps
//!   for a frame whenever the range changes. The pair is copied at the rain
//!   phase's prepare, with the view it belongs to, and the build's two
//!   reads are pointed at the copy. `WINMAC_RAIN_RANGE_FIX=0` leaves it out.
//!
//! Every site is compared byte for byte before anything is written, and
//! nothing is placed on another build.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};


/// `slot_ensure(this, size, slot) -> usize`: push rsi, rdi, rbp, rbx ; sub
/// rsp, 28h ; mov ebp, [r8+4] ; mov rdi, r8.
const SLOT_ENSURE: usize = 0xBC_0380;
const SLOT_ENSURE_ENTRY: [u8; 15] =
    [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x41, 0x8B, 0x68, 0x04, 0x4C, 0x89, 0xC7];
/// The allocator's recursive critical section, its lock and its unlock.
const ALLOCATOR_LOCK_OBJECT: usize = 0x76B_8E70;
const LOCK: usize = 0x4B40;
const UNLOCK: usize = 0x4D9_DAB0;
/// `is_free_node`'s head check: cmp word [head_a], cx ; je short -> jbe.
const FREE_NODE_HEAD: u32 = 0xAD_52DB;
const FREE_NODE_OLD: [u8; 9] = [0x66, 0x39, 0x0D, 0x4E, 0x9D, 0x5B, 0x08, 0x74, 0x0A];
const FREE_NODE_NEW: [u8; 9] = [0x66, 0x39, 0x0D, 0x4E, 0x9D, 0x5B, 0x08, 0x76, 0x0A];

/// `pass_rain_collision_render_prepare_q(phase) -> byte`: push rsi, rdi ;
/// sub rsp, 38h.
const RAIN_PREPARE: usize = 0x200_E050;
const RAIN_PREPARE_ENTRY: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x38];
/// The height-map build's two calls of the rain phase's getter, each
/// followed by a load of `[rax+RANGE_AT]` (the top), then `+4` (the bottom).
const RAIN_READS: [(usize, [u8; 5]); 2] =
    [(0x359_DEFD, [0xE8, 0x2E, 0xB5, 0xC0, 0xFD]), (0x359_DF10, [0xE8, 0x1B, 0xB5, 0xC0, 0xFD])];
/// The top and the bottom in the rain phase object.
const RANGE_AT: usize = 0xF50;

static SLOT_ENSURE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LOCK_AT: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static RAIN_PREPARE_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// The top and bottom as the phase had them at its last prepare (bits).
static RANGE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

fn wanted(var: &str) -> bool {
    !matches!(std::env::var(var).ok().as_deref().map(str::trim), Some("0" | "off" | "false" | "no"))
}

/// Places both fixes in the image at `base` where the bytes they replace
/// match. On by default; `WINMAC_RANGE_FIX=0` and
/// `WINMAC_RAIN_RANGE_FIX=0` leave each out.
///
/// # Safety
/// `base` is the mapped title image; no title thread runs yet.
#[cfg(windows)]
pub unsafe fn install(base: usize) {
    if wanted("WINMAC_RANGE_FIX") {
        // SAFETY: the caller's promise.
        let line = match unsafe { range_allocator(base) } {
            Ok(()) => "on (slot ensure under its lock, -1 never a free node)".to_owned(),
            Err(why) => format!("left out: {why}"),
        };
        println!("range fix      {line}");
    }
    if wanted("WINMAC_RAIN_RANGE_FIX") {
        // SAFETY: the caller's promise.
        let line = match unsafe { rain_range(base) } {
            Ok(()) => "on (height range copied with the rain view)".to_owned(),
            Err(why) => format!("left out: {why}"),
        };
        println!("rain fix       {line}");
    }
    if wanted("WINMAC_CHILD_GUARD") {
        // SAFETY: the caller's promise.
        let line = match unsafe { child_guard(base) } {
            Ok(()) => "on (a child entity already gone is passed by)".to_owned(),
            Err(why) => format!("left out: {why}"),
        };
        println!("child guard    {line}");
    }
    if wanted("WINMAC_TITLE_GUARDS") {
        // SAFETY: the caller's promise.
        let line = match unsafe { guards(base) } {
            Ok(()) => "on (an object, a path region, a model or the constants' ring that is not there)".to_owned(),
            Err(why) => format!("left out: {why}"),
        };
        println!("title guards   {line}");
    }
    if wanted("WINMAC_AT_POOL_GROW") {
        // SAFETY: the caller's promise.
        let line = match unsafe { crate::title_pools::grow(base) } {
            Ok(entries) => format!("on ({entries} entries instead of the title's 20000)"),
            Err(why) => format!("left out: {why}"),
        };
        println!("entry pool     {line}");
    }
    if wanted("WINMAC_TITLE_POOLS") {
        crate::title_pools::watch(base);
    }
}

#[cfg(not(windows))]
pub unsafe fn install(_base: usize) {}

/// The title's composite entity passes its state on to each child (`mov rax, [r15]; call [rax+28h]`) and later asks
/// each what it is (`mov edx, 1D458290h`, then `call [rax+90h]`). A child whose object is gone and whose memory was
/// cleared has a null first word: both calls read through it and the title faults (`0xC0000005`, read of 0x28). The
/// console never shows it, since freed memory keeps its contents there. The stand-ins pass such a child by (to the
/// loop's test at +0xDAB11F, to the next child at +0xDAB196) and do the title's own instructions for any other. From
/// VIctory Bogdy (`crashguard.rs`, GPL-3.0), checked here against the disassembly of the supported build.
const PASS_ON: usize = 0xDA_B0EE;
const PASS_ON_OLD: [u8; 6] = [0x49, 0x8B, 0x07, 0xFF, 0x50, 0x28];
/// `mov rax, [r15]; test rax, rax; jz skip; jmp [rax+28h]; skip: add qword [rsp], 2Ch; ret`
const PASS_ON_STUB: [u8; 17] =
    [0x49, 0x8B, 0x07, 0x48, 0x85, 0xC0, 0x74, 0x03, 0xFF, 0x60, 0x28, 0x48, 0x83, 0x04, 0x24, 0x2C, 0xC3];
const ASK: usize = 0xDA_B157;
const ASK_OLD: [u8; 5] = [0xBA, 0x90, 0x82, 0x45, 0x1D];
/// `cmp qword [rdi], 0; je skip; mov edx, 1D458290h; ret; skip: add qword [rsp], 3Ah; ret`
const ASK_STUB: [u8; 18] =
    [0x48, 0x83, 0x3F, 0x00, 0x74, 0x06, 0xBA, 0x90, 0x82, 0x45, 0x1D, 0xC3, 0x48, 0x83, 0x04, 0x24, 0x3A, 0xC3];

/// # Safety
/// As [`install`].
#[cfg(windows)]
unsafe fn child_guard(base: usize) -> Result<(), String> {
    // Both sites compared before either is written.
    // SAFETY: inside the mapped image.
    let same = |at: usize, want: &[u8]| unsafe { std::slice::from_raw_parts((base + at) as *const u8, want.len()) == want };
    if !same(PASS_ON, &PASS_ON_OLD) || !same(ASK, &ASK_OLD) {
        return Err("the title's code is not as expected".to_owned());
    }
    // SAFETY: whole instructions that no branch enters but at their first; no title thread runs.
    unsafe {
        winmac_loader::detour::call_stub(base + PASS_ON, &PASS_ON_OLD, &PASS_ON_STUB)
            .and_then(|()| winmac_loader::detour::call_stub(base + ASK, &ASK_OLD, &ASK_STUB))
    }
    .map_err(|e| format!("not placed: {e}"))
}

/// Four places where the title goes on with something that is not there. From Florida Driving Sim
/// (`apps/fds-run/src/title_guards.rs`, GPL-3.0-or-later; see NOTICE), each checked against the disassembly of the
/// supported build; the reads that only a fault shows are in `winmac_loader::pass_null_reads`.
///
/// The entity scan asks an object for its box (`lea rax, [rcx+70h]`) and an object can be null: the box is then at
/// 0x70 and its first read faults. The stand-in gives a null object a box whose low corner lies above its high one,
/// which the scan's own next test passes over.
const BOX_CALL: usize = 0x50E_7329;
const BOX_CALL_OLD: [u8; 5] = [0xE8, 0xE2, 0x02, 0x00, 0x00];
const BOX_OF: usize = 0x50E_7610;
const BOX_OF_CODE: [u8; 5] = [0x48, 0x8D, 0x41, 0x70, 0xC3];
/// Low corner, high corner; read with aligned moves.
#[repr(align(16))]
struct Corners([f32; 8]);
static NO_BOX: Corners = Corners([f32::MAX, f32::MAX, f32::MAX, 0.0, f32::MIN, f32::MIN, f32::MIN, 0.0]);

/// `lea rax, [rcx+70h]; test rcx, rcx; jnz out; mov rax, <no box>; out: ret`. Nothing but rax and the flags changes,
/// as in the title's.
fn box_stub(no_box: usize) -> [u8; 20] {
    let mut stub = [0x48, 0x8D, 0x41, 0x70, 0x48, 0x85, 0xC9, 0x75, 0x0A, 0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xC3];
    stub[11..19].copy_from_slice(&(no_box as u64).to_le_bytes());
    stub
}

/// The path search follows a link to a second region: the first link's region number is tested (none, past the table,
/// not loaded, past its nodes) and the second's, three lines on, is not. The first's test takes the same registers and
/// ends the same way, so the second's now jumps to it: `movzx eax, dx` -> `jmp -52h; nop`.
const LINK: usize = 0x51B_69B6;
const LINK_OLD: [u8; 3] = [0x0F, 0xB7, 0xC2];
const LINK_NEW: [u8; 3] = [0xEB, 0xAE, 0x90];
const LINK_TEST: usize = 0x51B_6966;
const LINK_TEST_CODE: [u8; 20] = [
    0x0F, 0xB7, 0xC2, 0x48, 0x3D, 0xFF, 0xFF, 0x00, 0x00, 0x74, 0x62, 0x3D, 0xBF, 0x12, 0x00, 0x00, 0x77, 0x5B, 0x48,
    0x8B,
];
/// The constants' upload (`push r14, rsi, rdi, rbp, rbx; sub rsp, 70h`) takes room in a ring that is made later than
/// its first possible call. Until the ring's base and state are there the upload is left for the next call: the title
/// clears a block's "changed" mark only after writing it.
const UPLOAD: usize = 0x4E3_10F0;
const UPLOAD_ENTRY: [u8; 10] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x70];
const RING: [usize; 2] = [0x77A_E318, 0x77A_E348];
static UPLOAD_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static RING_AT: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// # Safety
/// As [`install`].
#[cfg(windows)]
unsafe fn guards(base: usize) -> Result<(), String> {
    // All compared before any is written.
    // SAFETY: inside the mapped image.
    let same = |at: usize, want: &[u8]| unsafe { std::slice::from_raw_parts((base + at) as *const u8, want.len()) == want };
    if !same(BOX_CALL, &BOX_CALL_OLD)
        || !same(BOX_OF, &BOX_OF_CODE)
        || !same(LINK, &LINK_OLD)
        || !same(LINK_TEST, &LINK_TEST_CODE)
        || !same(UPLOAD, &UPLOAD_ENTRY)
    {
        return Err("the title's code is not as expected".to_owned());
    }
    let scripts = matches!(std::env::var("WINMAC_SCRIPT_NULL_GUARD").ok().as_deref().map(str::trim), Some("1" | "on"));
    // SAFETY: the mapped title.
    if !unsafe { winmac_loader::pass_null_reads(base, scripts) } {
        return Err("the title's code is not as expected".to_owned());
    }
    for (at, rva) in RING_AT.iter().zip(RING) {
        at.store(base + rva, Ordering::Relaxed);
    }
    // SAFETY: whole instructions, compared above, that no branch enters but at their first; no title thread runs.
    unsafe {
        winmac_loader::detour::patch(base + LINK, &LINK_OLD, &LINK_NEW)
            .and_then(|()| {
                let stub = box_stub(NO_BOX.0.as_ptr() as usize);
                winmac_loader::detour::call_stub(base + BOX_CALL, &BOX_CALL_OLD, &stub)
            })
            .and_then(|()| {
                let hook = upload_with_a_ring as *const () as usize;
                winmac_loader::detour::detour(base + UPLOAD, &UPLOAD_ENTRY, &[], hook, &UPLOAD_ORIGINAL)
            })
    }
    .map_err(|e| format!("not placed: {e}"))
}

type UploadFn = unsafe extern "system" fn(usize, usize, usize) -> usize;

/// In place of the constants' upload. With a buffer given it takes no room in the ring; with no context it does nothing.
#[cfg(windows)]
unsafe extern "system" fn upload_with_a_ring(context: usize, list: usize, buffer: usize) -> usize {
    static MADE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if list != 0 && buffer == 0 && !MADE.load(Ordering::Relaxed) {
        // SAFETY: two aligned words of the mapped title's data.
        if RING_AT.iter().any(|at| unsafe { std::ptr::read_volatile(at.load(Ordering::Relaxed) as *const u64) } == 0) {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| println!("title guards   a constants' upload before its ring was made, left for the next"));
            return 0;
        }
        MADE.store(true, Ordering::Relaxed);
    }
    // SAFETY: stored before the detour's jump was written; the title's own function and arguments.
    unsafe {
        let original: UploadFn = std::mem::transmute(UPLOAD_ORIGINAL.load(Ordering::Acquire));
        original(context, list, buffer)
    }
}

type LockFn = unsafe extern "system" fn(usize);
type SlotEnsureFn = unsafe extern "system" fn(usize, u32, usize) -> usize;

/// In place of the slot ensure: the body as it was, under the allocator's
/// own lock (recursive, so the helpers' own locking nests).
#[cfg(windows)]
unsafe extern "system" fn slot_ensure_locked(this: usize, size: u32, slot: usize) -> usize {
    // SAFETY: stored before the detour was placed, never changed after.
    unsafe {
        let [object, lock, unlock] = [0, 1, 2].map(|i| LOCK_AT[i].load(Ordering::Relaxed));
        let lock: LockFn = std::mem::transmute(lock);
        let unlock: LockFn = std::mem::transmute(unlock);
        let original: SlotEnsureFn = std::mem::transmute(SLOT_ENSURE_ORIGINAL.load(Ordering::Acquire));
        lock(object);
        let out = original(this, size, slot);
        unlock(object);
        out
    }
}

/// # Safety
/// As [`install`].
#[cfg(windows)]
unsafe fn range_allocator(base: usize) -> Result<(), String> {
    // Both sites compared before either is written.
    // SAFETY: inside the mapped image.
    let head = unsafe { std::slice::from_raw_parts((base + FREE_NODE_HEAD as usize) as *const u8, 9) };
    if head != FREE_NODE_OLD {
        return Err(format!("the free-node check at title+{FREE_NODE_HEAD:#x} is not as expected"));
    }
    LOCK_AT[0].store(base + ALLOCATOR_LOCK_OBJECT, Ordering::Relaxed);
    LOCK_AT[1].store(base + LOCK, Ordering::Relaxed);
    LOCK_AT[2].store(base + UNLOCK, Ordering::Relaxed);
    // SAFETY: the image's slot ensure, its prologue compared by `detour`
    // (whole instructions, no RIP-relative operand); no title thread runs.
    unsafe {
        winmac_loader::detour::detour(
            base + SLOT_ENSURE,
            &SLOT_ENSURE_ENTRY,
            &[],
            slot_ensure_locked as *const () as usize,
            &SLOT_ENSURE_ORIGINAL,
        )
    }
    .map_err(|e| format!("slot ensure not hooked: {e}"))?;
    if !winmac_loader::patch_code(base as u64, FREE_NODE_HEAD, &FREE_NODE_OLD, &FREE_NODE_NEW) {
        return Err("slot ensure locked, but the free-node check not patched".to_owned());
    }
    Ok(())
}

/// In place of the rain phase's prepare: as it was, then the height range
/// that goes with the view it copied.
#[cfg(windows)]
extern "system" fn rain_prepared(phase: usize) -> u64 {
    // SAFETY: the function as it was, with its own argument.
    let original: extern "system" fn(usize) -> u64 =
        unsafe { std::mem::transmute(RAIN_PREPARE_ORIGINAL.load(Ordering::Acquire)) };
    let result = original(phase);
    if phase != 0 {
        // SAFETY: two floats of the rain phase object, read as bits.
        let pair = unsafe { ((phase + RANGE_AT) as *const [u32; 2]).read_unaligned() };
        RANGE[0].store(pair[0], Ordering::Relaxed);
        RANGE[1].store(pair[1], Ordering::Relaxed);
    }
    result
}

/// In place of the rain phase's getter at the height-map build's two calls:
/// an address whose `RANGE_AT` is the copy.
#[cfg(windows)]
extern "system" fn rain_range_read() -> usize {
    (RANGE.as_ptr() as usize).wrapping_sub(RANGE_AT)
}

/// # Safety
/// As [`install`].
#[cfg(windows)]
unsafe fn rain_range(base: usize) -> Result<(), String> {
    for (rva, bytes) in RAIN_READS {
        // SAFETY: inside the mapped image.
        if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, 5) } != bytes {
            return Err(format!("the height-map build's call at title+{rva:#x} is not as expected"));
        }
    }
    // SAFETY: the image's rain prepare, its prologue compared by `detour`.
    unsafe {
        winmac_loader::detour::detour(
            base + RAIN_PREPARE,
            &RAIN_PREPARE_ENTRY,
            &[],
            rain_prepared as *const () as usize,
            &RAIN_PREPARE_ORIGINAL,
        )
    }
    .map_err(|e| format!("rain prepare not hooked: {e}"))?;
    for (rva, bytes) in RAIN_READS {
        // SAFETY: a direct call of this image, compared above; the hook has
        // the getter's signature; no title thread runs.
        unsafe {
            winmac_loader::detour::call_site(base + rva, &bytes, rain_range_read as *const () as usize)
        }
        // The first call already changed: both reads must agree.
        .unwrap_or_else(|e| panic!("rain fix: call at title+{rva:#x} not changed after it was compared: {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_node_patch_is_one_byte_je_to_jbe() {
        assert_eq!(FREE_NODE_OLD[..7], FREE_NODE_NEW[..7]);
        assert_eq!((FREE_NODE_OLD[7], FREE_NODE_NEW[7]), (0x74, 0x76));
        assert_eq!(FREE_NODE_OLD[8], FREE_NODE_NEW[8]);
    }

    #[test]
    fn the_rain_reads_are_calls_of_one_getter() {
        let target = |(rva, b): (usize, [u8; 5])| {
            assert_eq!(b[0], 0xE8);
            (rva as i64 + 5 + i64::from(i32::from_le_bytes([b[1], b[2], b[3], b[4]]))) as usize
        };
        assert_eq!(target(RAIN_READS[0]), target(RAIN_READS[1]));
    }

    #[test]
    fn a_gone_child_is_passed_by_and_any_other_gets_the_titles_instructions() {
        // A call over each site returns to its fifth byte.
        assert_eq!(PASS_ON + 5 + usize::from(PASS_ON_STUB[15]), 0xDA_B11F);
        assert_eq!(ASK + 5 + usize::from(ASK_STUB[16]), 0xDA_B196);
        // The same load, and a jump through the slot the title calls.
        assert_eq!(PASS_ON_STUB[..3], PASS_ON_OLD[..3]);
        assert_eq!((PASS_ON_STUB[8..11].to_vec(), PASS_ON_OLD[3..].to_vec()), (vec![0xFF, 0x60, 0x28], vec![0xFF, 0x50, 0x28]));
        assert_eq!(ASK_STUB[6..11], ASK_OLD);
        assert!(PASS_ON_STUB.ends_with(&[0xC3]) && ASK_STUB.ends_with(&[0xC3]));
    }

    #[test]
    fn the_box_calls_getter_is_the_one_replaced() {
        let to = i32::from_le_bytes(BOX_CALL_OLD[1..].try_into().unwrap());
        assert_eq!(BOX_CALL as i64 + 5 + i64::from(to), BOX_OF as i64);
        let stub = box_stub(0x1122_3344_5566_7788);
        assert_eq!(stub[..4], BOX_OF_CODE[..4]);
        assert_eq!(9 + usize::from(stub[8]), stub.len() - 1, "a real object leaves at the ret");
        assert_eq!(stub[11..19], 0x1122_3344_5566_7788u64.to_le_bytes());
        // The scan passes over a box with any low corner above its high one.
        assert!((0..3).all(|i| NO_BOX.0[i] > NO_BOX.0[i + 4]));
        assert_eq!(NO_BOX.0.as_ptr() as usize % 16, 0);
    }

    /// The stub as the title runs it: a call in executable memory, with a null object and with a real one.
    #[cfg(windows)]
    #[test]
    fn the_box_stub_answers_for_a_null_object_and_leaves_a_real_ones_alone() {
        unsafe extern "system" {
            fn VirtualAlloc(at: *const u8, len: usize, kind: u32, protect: u32) -> *mut u8;
        }
        // SAFETY: fresh memory of ours, holding `sub rsp, 28h; call <getter>; add rsp, 28h; ret`, which is a function.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, 0x3000, 0x40);
            let code = [0x48, 0x83, 0xEC, 0x28, 0xE8, 0xE2, 0x02, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3];
            std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len());
            let stub = box_stub(NO_BOX.0.as_ptr() as usize);
            winmac_loader::detour::call_stub(page as usize + 4, &BOX_CALL_OLD, &stub).expect("placed");
            let ask: extern "system" fn(usize) -> usize = std::mem::transmute(page);
            assert_eq!(ask(0x5000), 0x5070);
            assert_eq!(ask(0), NO_BOX.0.as_ptr() as usize);
        }
    }

    #[test]
    fn the_second_link_takes_the_first_ones_test() {
        assert_eq!(LINK_NEW[0], 0xEB);
        assert_eq!(LINK + 2 - usize::from(LINK_NEW[1].wrapping_neg()), LINK_TEST);
        // It lands on the instruction it stands in for.
        assert_eq!(LINK_TEST_CODE[..3], LINK_OLD);
    }

    #[test]
    fn prologues_fit_a_detour() {
        assert!((5..=19).contains(&UPLOAD_ENTRY.len()));
        assert!((5..=19).contains(&SLOT_ENSURE_ENTRY.len()));
        assert!((5..=19).contains(&RAIN_PREPARE_ENTRY.len()));
    }
}
