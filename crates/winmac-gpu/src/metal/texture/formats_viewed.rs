//! mac, diagnostics: which render targets are ever viewed in a format other
//! than their own (`WINMAC_METAL_VIEW_CENSUS=1`; off unless set, and it
//! changes nothing).
//!
//! Every texture is made with `MTLTextureUsagePixelFormatView`, and an Apple
//! family 10 GPU compresses no render target made so: on an M5 a pass that
//! writes an RGBA16F target and one that reads it back take 34 % longer with
//! it (RG16F 25 to 30 %, 32-bit formats about 4 %), while shader write costs
//! nothing there. A target no view needs it for could do without. But a
//! texture's usage is fixed when it is made, and one made again loses what
//! was drawn into it, so which those are has to be known first: that is what
//! this says.

use super::super::format;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(60);

/// What targets are told apart by: Metal's format, the title's, the usage
/// and the size.
type Kind = (u64, u32, u64, u32, u32);

#[derive(Default)]
struct Census {
    /// Per kind of target how many were made, and the other formats views of them were in.
    kinds: BTreeMap<Kind, (u64, BTreeSet<u64>)>,
    changed: bool,
    said: Option<Instant>,
}

static CENSUS: Mutex<Census> = Mutex::new(Census { kinds: BTreeMap::new(), changed: false, said: None });

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("WINMAC_METAL_VIEW_CENSUS"))
}

/// A target was made.
pub(super) fn made(kind: Kind) {
    if on() {
        let mut c = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
        c.kinds.entry(kind).or_default().0 += 1;
        c.changed = true;
    }
}

/// A view in `view` of a target was made.
pub(super) fn viewed(kind: Kind, view: u64) {
    if on() && view != kind.0 {
        let mut c = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
        c.changed |= c.kinds.entry(kind).or_default().1.insert(view);
    }
}

/// The report, once a minute and only when something is new.
pub(crate) fn line() -> Option<String> {
    if !on() {
        return None;
    }
    let mut c = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    if !c.changed || c.said.is_some_and(|at| at.elapsed() < EVERY) {
        return None;
    }
    (c.changed, c.said) = (false, Some(Instant::now()));
    Some(text(&c.kinds))
}

fn text(kinds: &BTreeMap<Kind, (u64, BTreeSet<u64>)>) -> String {
    use std::fmt::Write;
    let name = |&(metal, title, usage, width, height): &Kind| format!("{width}x{height} f{metal} (dxgi {title}, usage {usage:#x})");
    let mib = |&(metal, _, _, width, height): &Kind| {
        format::texel_bytes(metal).unwrap_or(4) as f64 * f64::from(width) * f64::from(height) / 1048576.0
    };
    let (other, own): (Vec<_>, Vec<_>) = kinds.iter().partition(|(_, v)| !v.1.is_empty());
    let sum = |of: &[(&Kind, &(u64, BTreeSet<u64>))]| of.iter().map(|(k, _)| mib(k)).sum::<f64>();
    let mut s = format!(
        "metal view census (WINMAC_METAL_VIEW_CENSUS): {} kinds of render target only ever viewed in their own format ({:.0} MiB, one of each), {} in others too ({:.0} MiB)",
        own.len(),
        sum(&own),
        other.len(),
        sum(&other)
    );
    for (k, v) in own {
        let _ = write!(s, "; own: {} x{}", name(k), v.0);
    }
    for (k, v) in other {
        let _ = write!(s, "; others: {} x{} as {:?}", name(k), v.0, v.1);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_told_apart_by_whether_another_format_views_them() {
        let (a, b): (Kind, Kind) = ((115, 10, 0x15, 864, 480), (70, 28, 0x17, 1920, 1080));
        let kinds = BTreeMap::from([(a, (2, BTreeSet::new())), (b, (1, BTreeSet::from([71, 53])))]);
        let s = text(&kinds);
        assert!(s.contains("1 kinds of render target only ever viewed in their own format (3 MiB"), "{s}");
        assert!(s.contains("own: 864x480 f115 (dxgi 10, usage 0x15) x2"), "{s}");
        assert!(s.contains("others: 1920x1080 f70 (dxgi 28, usage 0x17) x1 as {53, 71}"), "{s}");
    }
}
