//! macOS port (`WINMAC_SLEEP_DIRECT`; off in the code, the Mac launcher sets `1`): the title's `Sleep`
//! without Wine's yield.
//!
//! Wine's `NtDelayExecution` calls `sched_yield` before every sleep, and for
//! `Sleep(0)` does nothing else. On macOS a yield with every core busy
//! depresses the thread's priority for up to a scheduler quantum (10 ms),
//! real-time threads included. The title's mixer paces its 5.33 ms blocks
//! with `Sleep(2)` and its output thread calls `Sleep(0)` between the 10 ms
//! periods it writes: under CPU load those calls were measured
//! (`WINMAC_FRAME_WAITS=1`) at exactly 10.0 ms again and again, the mixer
//! fell from 187.5 to 155-176 blocks a second and the sound stuttered.
//!
//! With the switch a timed sleep is a wait with a time limit on an event
//! nobody sets (no yield on the way), and `Sleep(0)` on an audio thread
//! returns at once. `audio`: the title's audio threads only. `1`: timed
//! sleeps of every thread; `Sleep(0)` still only on audio threads, since
//! other threads spin on it and would hold a core.
//!
//! `WINMAC_FENCE_WAIT` (off unless set; needs the switch above): the title waits for the GPU at the end of a frame by
//! reading the fence's memory in a loop, with `monitorx`/`mwaitx` in it, where a console's core rests, and a `Sleep(0)`
//! at its end. No Mac has those instructions and Rosetta gives them no rest: the loop held a whole core for as long as
//! the GPU was behind (97 % of one in the two four-second stalls of the log of 2026-12-21), and on a Mac whose CPU and
//! GPU share one small heat budget that is taken from the GPU's clock. With the switch the `Sleep(0)` of such a loop
//! sleeps until the completion thread has written fence values (`winmac_gpu::paid`), a millisecond at most, and the
//! loop then looks again as it always did. `1`; or `sides:<turn>,<start>,<length>[,on]` in seconds, to compare.
#![allow(non_snake_case)]

use std::cell::Cell;
use std::sync::OnceLock;

#[cfg(windows)]
use crate::{HleExport, HleModule};

/// The switch.
pub(crate) const SWITCH: &str = "WINMAC_SLEEP_DIRECT";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Audio,
    All,
}

pub(crate) fn parse(value: Option<&str>) -> Mode {
    match value {
        Some("audio") => Mode::Audio,
        Some("1") | Some("all") => Mode::All,
        _ => Mode::Off,
    }
}

pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = parse(std::env::var(SWITCH).ok().as_deref());
        if mode != Mode::Off {
            tracing::info!(?mode, "{SWITCH}: the title's Sleep waits without Wine's yield");
        }
        mode
    })
}

pub(crate) fn on() -> bool {
    mode() != Mode::Off
}

thread_local! {
    static AUDIO: Cell<bool> = const { Cell::new(false) };
}

/// The calling thread mixes, decodes or writes the title's sound.
pub(crate) fn mark_audio_thread() {
    AUDIO.with(|a| a.set(true));
}

/// What a `Sleep(ms)` on this thread does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    Host,
    Return,
    Wait,
}

pub(crate) fn action(mode: Mode, audio: bool, ms: u32) -> Action {
    match (mode, audio, ms) {
        (Mode::Off, ..) | (Mode::Audio, false, _) | (Mode::All, false, 0) => Action::Host,
        // INFINITE: a thread parking itself for good.
        (_, _, u32::MAX) => Action::Host,
        (_, true, 0) => Action::Return,
        _ => Action::Wait,
    }
}

/// `Sleep(ms)` for the title: the host's, or the one without the yield.
#[cfg(windows)]
pub(crate) fn sleep(ms: u32) {
    use windows_sys::Win32::System::Threading::{CreateEventW, Sleep, WaitForSingleObject};
    match action(mode(), AUDIO.with(Cell::get), ms) {
        // SAFETY: the title's call, passed on.
        Action::Host => unsafe { Sleep(ms) },
        Action::Return => std::hint::spin_loop(),
        Action::Wait => {
            static NEVER: OnceLock<usize> = OnceLock::new();
            // SAFETY: an unnamed manual-reset event that nothing sets, kept for the life of the process.
            let event = *NEVER.get_or_init(|| unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) } as usize);
            if event == 0 {
                // SAFETY: as above.
                unsafe { Sleep(ms) }
            } else {
                // SAFETY: a wait on our own live handle; it ends at the time limit.
                unsafe { WaitForSingleObject(event as _, ms) };
            }
        }
    }
}

/// Whether the code that ends in a call whose return address is behind `code` is the title's timed wait on a monitored
/// address: `mov ecx, 2; xor eax, eax; mwaitx` (`mwaitx` as it is, or as `winmac_loader::rewrite` leaves it: `pause; nop`).
pub(crate) fn waits_on_monitor(code: &[u8]) -> bool {
    const TIMED: [u8; 7] = [0xb9, 2, 0, 0, 0, 0x31, 0xc0];
    code.windows(10).any(|w| w[..7] == TIMED && (w[7..] == [0x0f, 0x01, 0xfb] || w[7..] == [0xf3, 0x90, 0x90]))
}

/// Bytes before a return address that [`waits_on_monitor`] is given: the title's `mwaitx` is 0x27 before it.
#[cfg(any(windows, test))]
const BEFORE: usize = 0x40;

// `Sleep(ms)`: the return address tells the wait for the GPU, and it is on the stack only here, before any frame of ours.
#[cfg(windows)]
winmac_loader::x64_routines! {
    "../x64/sleep.s";
    routines winmac_title_sleep;
    calls sleep_from: extern "system" fn(u32, usize);
}

#[cfg(windows)]
pub(crate) extern "system" fn sleep_from(ms: u32, caller: usize) {
    if ms != 0 || !winmac_gpu::paid::on() || !is_gpu_wait(caller) || !winmac_gpu::paid::title_waits() {
        sleep(ms);
    }
}

/// Whether `caller` is the return address of the `Sleep(0)` in the title's wait for the GPU.
#[cfg(windows)]
fn is_gpu_wait(caller: usize) -> bool {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    /// The wait's return address once met.
    static SITE: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        /// The last caller that was not the wait.
        static OTHER: Cell<usize> = const { Cell::new(0) };
    }
    if caller != 0 && caller == SITE.load(Relaxed) {
        return true;
    }
    // Past the image's headers, so that the bytes before are its code.
    if OTHER.get() == caller || crate::runtime::main_image().is_none_or(|base| caller < base + 0x1000 + BEFORE) {
        return false;
    }
    // SAFETY: the code before a return address, in the image that made the call: mapped and readable.
    let code = unsafe { std::slice::from_raw_parts((caller - BEFORE) as *const u8, BEFORE) };
    if waits_on_monitor(code) {
        tracing::info!("WINMAC_FENCE_WAIT: found the title's wait for the GPU");
        SITE.store(caller, Relaxed);
        return true;
    }
    OTHER.set(caller);
    false
}

#[cfg(windows)]
pub(crate) fn module() -> HleModule {
    HleModule {
        name: "sleep_direct",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports: vec![HleExport { name: "Sleep", address: winmac_title_sleep() }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_values() {
        assert_eq!(parse(None), Mode::Off);
        assert_eq!(parse(Some("0")), Mode::Off);
        assert_eq!(parse(Some("audio")), Mode::Audio);
        assert_eq!(parse(Some("1")), Mode::All);
    }

    #[test]
    fn the_wait_for_the_gpu_is_told_by_its_code() {
        // mov ecx, 2; xor eax, eax; mwaitx; mov rdx, [rdi]; cmp rdx, -1; ...; call: as it is and as rewritten.
        let mut code = vec![0x90u8; BEFORE];
        code[20..30].copy_from_slice(&[0xb9, 2, 0, 0, 0, 0x31, 0xc0, 0x0f, 0x01, 0xfb]);
        assert!(waits_on_monitor(&code));
        code[27..30].copy_from_slice(&[0xf3, 0x90, 0x90]);
        assert!(waits_on_monitor(&code));
        // Another pause loop, and a wait without a time limit.
        code[21] = 0;
        assert!(!waits_on_monitor(&code));
        assert!(!waits_on_monitor(&[0xf3, 0x90, 0x90]) && !waits_on_monitor(&[]));
    }

    #[test]
    fn only_asked_for_sleeps_change() {
        for ms in [0, 1, 2, 10, u32::MAX] {
            assert_eq!(action(Mode::Off, true, ms), Action::Host);
            assert_eq!(action(Mode::Audio, false, ms), Action::Host);
        }
        assert_eq!(action(Mode::Audio, true, 0), Action::Return);
        assert_eq!(action(Mode::Audio, true, 2), Action::Wait);
        assert_eq!(action(Mode::All, false, 2), Action::Wait);
        // Other threads spin on Sleep(0): it stays the host's yield.
        assert_eq!(action(Mode::All, false, 0), Action::Host);
        assert_eq!(action(Mode::All, true, 0), Action::Return);
        assert_eq!(action(Mode::All, true, u32::MAX), Action::Host);
        assert_eq!(action(Mode::All, false, u32::MAX), Action::Host);
    }
}
