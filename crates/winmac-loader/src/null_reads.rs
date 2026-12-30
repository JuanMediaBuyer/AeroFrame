//! Reads through a null pointer in the supported build that the title does not test for, and where it goes on.
//!
//! The entity test's loop reads a model's field through a register that is null for an entity whose model is not known,
//! and the path search reads a region's link table through a region that is not loaded. Each of the title's own
//! functions has a way out for "nothing found", which is where these send it. The third, a script's load through a null
//! pointer, has none: the value is taken for zero, which may lead the script anywhere, so it is off unless asked for.
//!
//! The places are from Florida Driving Sim (`crates/fds-loader/src/entity_test.rs` and `builds.rs`, GPL-3.0-or-later,
//! https://codeberg.org/RobinWithoutBatman/florida-driving-sim), checked here against the build's disassembly. Nothing
//! is written into the title: a read that does not fault costs nothing, and any other fault goes to the crash report.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

/// `mov rcx, [r14+8]`, and the way out with "no match": `xor ebp, ebp; mov eax, ebp`.
const MODEL: usize = 0x4AA_D563;
const MODEL_CODE: [u8; 4] = [0x49, 0x8B, 0x4E, 0x08];
const MODEL_OUT: usize = 0x4AA_D5E9;
const MODEL_OUT_CODE: [u8; 4] = [0x31, 0xED, 0x89, 0xE8];
/// `mov rax, [rax+10h]; mov eax, [rax+rcx+4]`, and the function's end: `vmovaps xmm6, [rsp+50h]`.
const REGION: usize = 0x145_6E11;
const REGION_CODE: [u8; 8] = [0x48, 0x8B, 0x40, 0x10, 0x8B, 0x44, 0x08, 0x04];
const REGION_OUT: usize = 0x145_724D;
const REGION_OUT_CODE: [u8; 6] = [0xC5, 0xF8, 0x28, 0x74, 0x24, 0x50];
/// `mov edx, [rdx]`, then a jump.
const SCRIPT: usize = 0x3DE_5030;
const SCRIPT_CODE: [u8; 3] = [0x8B, 0x12, 0xE9];

/// How often one place may be passed: a title that does nothing else is stuck, and its report is worth more.
const MOST: u32 = 100_000;

static BASE: AtomicUsize = AtomicUsize::new(0);
static SCRIPTS: AtomicUsize = AtomicUsize::new(0);
static PASSED: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// Passes such reads in the image at `base`; the scripts' too if `scripts`. False if the code there is another build's.
///
/// # Safety
/// `base` is a mapped image of at least the size of the supported build's code.
pub unsafe fn pass_null_reads(base: usize, scripts: bool) -> bool {
    // SAFETY: by contract.
    let same = |at: usize, want: &[u8]| unsafe { std::slice::from_raw_parts((base + at) as *const u8, want.len()) == want };
    let known = same(MODEL, &MODEL_CODE)
        && same(MODEL_OUT, &MODEL_OUT_CODE)
        && same(REGION, &REGION_CODE)
        && same(REGION_OUT, &REGION_OUT_CODE)
        && same(SCRIPT, &SCRIPT_CODE);
    BASE.store(if known { base } else { 0 }, Ordering::Release);
    SCRIPTS.store(usize::from(known && scripts), Ordering::Release);
    known
}

/// Where the title goes on after a read of `address` at `rva` faulted, and which place it was.
fn way_out(rva: usize, address: usize, ctx: &CONTEXT, scripts: bool) -> Option<(usize, usize)> {
    match rva {
        MODEL if ctx.R14 == 0 && address == 8 => Some((0, MODEL_OUT)),
        REGION if ctx.Rax == 0 && address == 0x10 => Some((1, REGION_OUT)),
        // The region is there and its table is not.
        _ if rva == REGION + 4 && ctx.Rax == 0 && address as u64 == ctx.Rcx.wrapping_add(4) => Some((1, REGION_OUT)),
        SCRIPT if scripts && ctx.Rdx == 0 && address == 0 => Some((2, SCRIPT + 2)),
        _ => None,
    }
}

pub(crate) fn pass(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = BASE.load(Ordering::Acquire);
    if base == 0
        || fault.ExceptionCode != EXCEPTION_ACCESS_VIOLATION
        || fault.NumberParameters < 2
        || fault.ExceptionInformation[0] != 0
    {
        return false;
    }
    let Some(rva) = (ctx.Rip as usize).checked_sub(base) else { return false };
    let scripts = SCRIPTS.load(Ordering::Acquire) != 0;
    let Some((place, to)) = way_out(rva, fault.ExceptionInformation[1], ctx, scripts) else { return false };
    let times = PASSED[place].fetch_add(1, Ordering::Relaxed) + 1;
    if times > MOST {
        return false;
    }
    if times.is_power_of_two() {
        let what = ["an entity without a model", "a path region not loaded", "a script's null pointer"][place];
        tracing::warn!(times, rva = format_args!("{rva:#x}"), "null read passed: {what}");
    }
    ctx.Rip = (base + to) as u64;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image with the build's code at the places, in zeroed pages taken as they are touched.
    fn image() -> Vec<u8> {
        let mut image = vec![0u8; MODEL_OUT + 16];
        for (at, code) in [
            (MODEL, &MODEL_CODE[..]),
            (MODEL_OUT, &MODEL_OUT_CODE),
            (REGION, &REGION_CODE),
            (REGION_OUT, &REGION_OUT_CODE),
            (SCRIPT, &SCRIPT_CODE),
        ] {
            image[at..at + code.len()].copy_from_slice(code);
        }
        image
    }

    fn fault(address: usize) -> EXCEPTION_RECORD {
        // SAFETY: integers and pointers only.
        let mut fault: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        fault.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
        fault.NumberParameters = 2;
        fault.ExceptionInformation[1] = address;
        fault
    }

    // One test, since the places are the process's.
    #[test]
    fn only_a_null_read_at_a_known_place_goes_on_and_nothing_else_changes() {
        let mut image = image();
        let base = image.as_ptr() as usize;
        // (place, faulting address, way out), all with zeroed registers but rcx.
        let known = [(MODEL, 8, MODEL_OUT), (REGION, 0x10, REGION_OUT), (REGION + 4, 0x64, REGION_OUT), (SCRIPT, 0, SCRIPT + 2)];
        let at = |rva: usize| {
            // SAFETY: integers and byte arrays only.
            let mut ctx: CONTEXT = unsafe { std::mem::zeroed() };
            (ctx.Rip, ctx.Rcx, ctx.Rbx) = ((base + rva) as u64, 0x60, 77);
            ctx
        };
        // Off until asked for.
        assert!(!pass(&fault(8), &mut at(MODEL)));
        // SAFETY: the image above.
        assert!(unsafe { pass_null_reads(base, false) });
        assert!(!pass(&fault(0), &mut at(SCRIPT)), "scripts only when asked for");
        // SAFETY: as above.
        assert!(unsafe { pass_null_reads(base, true) });
        for (rva, address, out) in known {
            let mut ctx = at(rva);
            assert!(pass(&fault(address), &mut ctx), "{rva:#x}");
            assert_eq!((ctx.Rip, ctx.Rcx, ctx.Rbx), ((base + out) as u64, 0x60, 77));
            // Another address, a write, another exception, a pointer that is not null, another instruction.
            assert!(!pass(&fault(address + 0x1000), &mut at(rva)));
            let mut other = fault(address);
            other.ExceptionInformation[0] = 1;
            assert!(!pass(&other, &mut at(rva)));
            other = fault(address);
            other.ExceptionCode = 0x8000_0003u32 as i32;
            assert!(!pass(&other, &mut at(rva)));
            let mut held = at(rva);
            (held.R14, held.Rax, held.Rdx) = (1, 1, 1);
            assert!(!pass(&fault(address), &mut held));
            assert!(!pass(&fault(address), &mut at(rva + 1)));
        }
        // One that never ends is left to the crash report.
        PASSED[0].store(MOST, Ordering::Relaxed);
        assert!(!pass(&fault(8), &mut at(MODEL)));
        // Another build's code: nothing.
        image[REGION_OUT] ^= 1;
        // SAFETY: as above.
        assert!(!unsafe { pass_null_reads(base, true) });
        assert!(!pass(&fault(0x10), &mut at(REGION)));
    }
}
