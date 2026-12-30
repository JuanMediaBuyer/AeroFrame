//! macOS port, diagnostics (`WINMAC_FRAME_WAITS=1`; off unless set): where
//! The title's threads stand still, by the place in the title that called.
//!
//! Counts the title's `Sleep` calls by their return address: the title polls with
//! `Sleep` where its render thread ends a frame (a spin on the GPU fence of
//! the frame before) and where one of its pools has run out, and only the
//! place tells those apart. Here the same is done for the title's other
//! waits too (`WaitForSingleObject`, `WaitForSingleObjectEx`,
//! `WaitForMultipleObjects`, `SleepConditionVariableCS`), which are how its
//! threads wait for each other: a sampled profile of a slow stretch showed
//! no thread and not the GPU at its limit, every thread waiting for more
//! than half of each frame, and not for what.
//!
//! With the switch the five imports are bound here instead of to the host;
//! each call is passed on as it is and timed. Every five seconds a line
//! names the places that stood longest: calls, milliseconds a second (of
//! all threads together), the longest call, and how many threads called.
//! Places are offsets in the title's image; nothing of the title is kept.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::{HleExport, HleModule, runtime};

/// The switch.
pub(crate) const SWITCH: &str = "WINMAC_FRAME_WAITS";

/// Whether the title's waits are counted.
pub(crate) fn on() -> bool {
    std::env::var_os(SWITCH).is_some_and(|v| v != "0")
}

/// The calls counted, by their number in a place's key.
const NAMES: [&str; 5] = ["Sleep", "WaitForSingleObject", "WaitForSingleObjectEx", "WaitForMultipleObjects", "SleepConditionVariableCS"];

/// Places counted apart; the rest share one.
const PLACES: usize = 96;

struct Place {
    /// The call's number in the top byte, the return address's offset in the
    /// title's image below it, plus one (0: free).
    key: AtomicUsize,
    calls: AtomicU64,
    nanos: AtomicU64,
    longest: AtomicU64,
    /// The milliseconds asked for (calls with a time limit), and the longest a call ran past its limit.
    asked: AtomicU64,
    late: AtomicU64,
    /// A bit a thread, by its id's low six bits: how many threads called.
    threads: AtomicU64,
}

static COUNTED: [Place; PLACES + 1] = [const {
    Place { key: AtomicUsize::new(0), calls: AtomicU64::new(0), nanos: AtomicU64::new(0), longest: AtomicU64::new(0), asked: AtomicU64::new(0), late: AtomicU64::new(0), threads: AtomicU64::new(0) }
}; PLACES + 1];

fn place(key: usize) -> &'static Place {
    for place in &COUNTED[..PLACES] {
        let at = match place.key.load(Relaxed) {
            0 => place.key.compare_exchange(0, key, Relaxed, Relaxed).err().unwrap_or(key),
            at => at,
        };
        if at == key {
            return place;
        }
    }
    &COUNTED[PLACES]
}

/// Call `call` (its number in [`NAMES`]) made from `caller` took `wait`; `ms` is the time limit it asked for.
fn counted<R>(call: usize, caller: usize, ms: u32, wait: impl FnOnce() -> R) -> R {
    // An address outside the image is a caller above the title, and reads as one.
    let offset = runtime::main_image().and_then(|base| caller.checked_sub(base)).filter(|&o| o < 1 << 40).unwrap_or(0);
    let place = place((call << 56 | offset) + 1);
    let began = Instant::now();
    let result = wait();
    let nanos = began.elapsed().as_nanos() as u64;
    place.calls.fetch_add(1, Relaxed);
    place.nanos.fetch_add(nanos, Relaxed);
    place.longest.fetch_max(nanos, Relaxed);
    if ms != u32::MAX {
        place.asked.fetch_add(ms as u64, Relaxed);
        place.late.fetch_max(nanos.saturating_sub(ms as u64 * 1_000_000), Relaxed);
    }
    // SAFETY: no arguments.
    let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    place.threads.fetch_or(1 << ((thread >> 2) & 63), Relaxed);
    result
}

/// The line for the last `seconds`, longest standing first.
fn report(seconds: f64) {
    let mut places: Vec<(usize, u64, u64, u64, u32, u64, u64)> = COUNTED
        .iter()
        .filter_map(|p| {
            let calls = p.calls.swap(0, Relaxed);
            let (nanos, longest, threads) = (p.nanos.swap(0, Relaxed), p.longest.swap(0, Relaxed), p.threads.swap(0, Relaxed));
            let (asked, late) = (p.asked.swap(0, Relaxed), p.late.swap(0, Relaxed));
            (calls > 0).then(|| (p.key.load(Relaxed), calls, nanos, longest, threads.count_ones(), asked, late))
        })
        .collect();
    if places.is_empty() {
        return;
    }
    places.sort_by_key(|p| std::cmp::Reverse(p.2));
    let text: Vec<String> = places
        .iter()
        .take(18)
        .map(|&(key, calls, nanos, longest, threads, asked, late)| {
            let (call, offset) = (key.wrapping_sub(1) >> 56, key.wrapping_sub(1) & ((1 << 56) - 1));
            let name = NAMES.get(call).copied().unwrap_or("?");
            let at = if key == 0 { "further places".to_owned() } else if offset == 0 { format!("{name} outside the title") } else { format!("{name} +{offset:#x}") };
            // Where a time limit was asked for: its sum, and the longest a call ran past it (a late wake).
            let limit = if asked > 0 || late > 0 {
                format!(", asked {:.1} ms/s, latest {:.1} ms over", asked as f64 / seconds, late as f64 / 1e6)
            } else {
                String::new()
            };
            format!(
                "{at}: {:.0} calls/s, {:.1} ms/s, longest {:.1} ms, {threads} threads{limit}",
                calls as f64 / seconds,
                nanos as f64 / 1e6 / seconds,
                longest as f64 / 1e6
            )
        })
        .collect();
    tracing::info!("title waits, last {seconds:.0} s ({SWITCH}): {}", text.join("; "));
}

// The return address is the place, and it is on the stack only in these routines, before any frame of ours.
winmac_loader::x64_routines! {
    "../x64/waits.s";
    routines winmac_counted_sleep, winmac_counted_wait_one, winmac_counted_wait_one_ex, winmac_counted_wait_many, winmac_counted_sleep_condition;
    calls counted_sleep_from: extern "system" fn(u32, usize), wait_one_from: extern "system" fn(isize, u32, usize) -> u32,
        wait_one_ex_from: extern "system" fn(isize, u32, i32, usize) -> u32,
        wait_many_from: extern "system" fn(u32, *const isize, i32, u32, usize) -> u32,
        sleep_condition_from: extern "system" fn(*mut core::ffi::c_void, *mut core::ffi::c_void, u32, usize) -> i32;
}

extern "system" fn counted_sleep_from(ms: u32, caller: usize) {
    // The title's call, passed on (through `WINMAC_SLEEP_DIRECT` where that is on).
    counted(0, caller, ms, || super::sleep_direct::sleep_from(ms, caller));
}

extern "system" fn wait_one_from(handle: isize, ms: u32, caller: usize) -> u32 {
    // SAFETY: the title's call, passed on.
    counted(1, caller, ms, || unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(handle as _, ms) })
}

extern "system" fn wait_one_ex_from(handle: isize, ms: u32, alertable: i32, caller: usize) -> u32 {
    // SAFETY: the title's call, passed on.
    counted(2, caller, ms, || unsafe { windows_sys::Win32::System::Threading::WaitForSingleObjectEx(handle as _, ms, alertable) })
}

extern "system" fn wait_many_from(count: u32, handles: *const isize, all: i32, ms: u32, caller: usize) -> u32 {
    // SAFETY: the title's call, passed on.
    counted(3, caller, ms, || unsafe { windows_sys::Win32::System::Threading::WaitForMultipleObjects(count, handles.cast(), all, ms) })
}

extern "system" fn sleep_condition_from(variable: *mut core::ffi::c_void, section: *mut core::ffi::c_void, ms: u32, caller: usize) -> i32 {
    // SAFETY: the title's call, passed on.
    counted(4, caller, ms, || unsafe { windows_sys::Win32::System::Threading::SleepConditionVariableCS(variable.cast(), section.cast(), ms) })
}

pub(crate) fn module() -> HleModule {
    // The report's thread, for the life of the process.
    let _ = std::thread::Builder::new().name("winmac frame waits".into()).spawn(|| {
        let mut last = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = Instant::now();
            report(now.duration_since(last).as_secs_f64());
            last = now;
        }
    });
    HleModule {
        name: "frame_waits",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports: vec![
            HleExport { name: "Sleep", address: winmac_counted_sleep() },
            HleExport { name: "WaitForSingleObject", address: winmac_counted_wait_one() },
            HleExport { name: "WaitForSingleObjectEx", address: winmac_counted_wait_one_ex() },
            HleExport { name: "WaitForMultipleObjects", address: winmac_counted_wait_many() },
            HleExport { name: "SleepConditionVariableCS", address: winmac_counted_sleep_condition() },
        ],
    }
}
