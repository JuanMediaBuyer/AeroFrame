//! mac: the title's streaming budget against the device's memory
//! (`WINMAC_PAGER_ELASTIC`, [`crate::pager`]).
//!
//! **The rule before** (1): with the device's use over the governor's target,
//! by however little, 64 MiB less every five frames, down to half the title's
//! budget; back up only with 256 MiB free under the target. In a session of 46
//! minutes on a 16 GB M5 the use went about 30 MiB over in the 29th minute. The
//! budget fell from 3,785 to 1,988 MB, which gave nothing back (the title used
//! 1,786), and never rose again: the use stood 5 to 117 MiB under the target
//! from then on. From the 39th minute the title wanted more. It stood at the
//! budget with 35 to 42 hand-outs refused a frame, and all eight of the
//! session's stalls of 0.4 to 1.0 s in which it submitted nothing fell there.
//!
//! **This one** (2, [`Steady`]):
//!
//! * A use a little over the target changes nothing: the governor's own passes
//!   are for that, and the target lies well below the limit. "A little" is a
//!   quarter of what is between the target and the limit ([`band`]).
//! * Past that for a second, the part of the budget the title does not use
//!   goes first, but for [`SLACK`]: the pool then grows no further. If the use
//!   stays there, the budget falls by what is over. Past twice the band it
//!   falls at once. Never below half the title's own, as before.
//! * Under the target it rises again by half the room there is, a little at a
//!   time, so that it comes to rest at the target and not over it.
//!
//! **Rule 3** ([`Guarded`], the launcher's): rule 2 failed in play. In two sessions of 20 December it took the
//! budget under what the title held (2,454 MB with 2,736 in use, 2,014 with 2,268), the device's use 200 to 400
//! MiB over the target and still 330 MiB under the limit. The title's allocator holds that its use never passes its
//! budget (the pager's own `used == budget` test is its rule): it could not make room, stood still for 0.8 and 1.1 s
//! and stopped at its own breakpoint, `TileHeap: used (2218Mb) - total (2198Mb)` in its report. The session of 19
//! December with rule 1 ended there the same way at 1,988 of 1,988. The replay that passed rule 2 had the title give
//! back at once whatever the budget no longer covered. So:
//!
//! * A cut never goes under the most the title held in the last minute and [`RESERVE`] more: the device's memory
//!   gets only room the title is not using. It is never under the title's count and [`MARGIN`].
//! * Refused while within [`RESERVE`] of the budget, the title gets [`STEP`] more every [`CALM`] frames (every
//!   [`HURRY`] at the budget), up to its own, unless the device is past its limit.
//! * Under the target it rises as in rule 2.
//!
//! **Rule 4** ([`Guarded::lifting`], to ask for): rule 3, and with less than [`LIFT`] between the budget and what the
//! title holds the budget goes up at once, before anything is refused, to the count and [`RESERVE`]; not past the
//! device's limit. In the session of 20 December 18:41 the title climbed from 2,633 to 3,003 MB in four minutes and
//! stood at its budget of 3,003 with 79 hand-outs refused until rule 3 gave it more. After upstream's rule
//! (WinMac #336), which does the same at 128 MiB. Not played.

const MIB: u64 = 1 << 20;
/// The pager counts in its pages.
const PAGE: u64 = 64 << 10;
/// What a cut to the title's use leaves it for blocks that come and go.
const SLACK: u64 = 64 * MIB;
/// Frames between two changes, and how long the use has to be past the band.
const CALM: u64 = 30;
/// The same past twice the band.
const HURRY: u64 = 5;
const STEP: u64 = 64 * MIB;
const RISE: u64 = 32 * MIB;
/// Less room than this is none.
const ROOM: u64 = 8 * MIB;

/// A streaming category at or under this keeps the title's own budget when the pool's falls (upstream #3895, as AMER
/// 43caa0d carries it: small categories such as the world map must never starve or the title hangs). Larger ones
/// fall in the pool's ratio, in 64 KiB pages.
pub(crate) const KEEP_CATEGORY_AT_OR_UNDER: u64 = 16 * MIB;

/// A category's budget for a pool budget of `pool` against `own` (`WINMAC_KEEP_SMALL_CATEGORIES=0`: every category
/// in the ratio, as before).
pub(crate) fn category_budget(category: u64, pool: u64, own: u64, keep_small: bool) -> u64 {
    if own == 0 || pool >= own || (keep_small && category <= KEEP_CATEGORY_AT_OR_UNDER) {
        return category;
    }
    ((u128::from(category) * u128::from(pool) / u128::from(own)) as u64) & !0xFFFF
}

/// What the rule looks at, in bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Now {
    pub(crate) frame: u64,
    /// The title's budget as it is, its own, and what its pool holds.
    pub(crate) budget: u64,
    pub(crate) own: u64,
    pub(crate) pool: u64,
    /// The device's use, the governor's target and its limit.
    pub(crate) used: u64,
    pub(crate) target: u64,
    pub(crate) limit: u64,
    /// The hand-outs refused for the budget since the start (rule 3 only).
    pub(crate) refused: u64,
}

/// The least the budget falls to.
pub(crate) fn floor(own: u64) -> u64 {
    (512 * MIB).min(own).max(own / 2) & !(PAGE - 1)
}

/// How far over the target the use may stand.
pub(crate) fn band(target: u64, limit: u64) -> u64 {
    limit.saturating_sub(target) / 4
}

#[derive(Debug, Default)]
pub(crate) struct Steady {
    changed: u64,
    over_since: Option<u64>,
}

impl Steady {
    pub(crate) const fn new() -> Self {
        Self { changed: 0, over_since: None }
    }

    /// The budget to set, where it changes.
    pub(crate) fn next(&mut self, n: Now) -> Option<u64> {
        let band = band(n.target, n.limit);
        let past = n.used.saturating_sub(n.target.saturating_add(band));
        if past == 0 {
            self.over_since = None;
            let room = n.target.saturating_sub(n.used);
            if room < ROOM || n.budget >= n.own || n.frame < self.changed.saturating_add(CALM) {
                return None;
            }
            return self.set(n, n.budget.saturating_add((room / 2).min(RISE)).min(n.own));
        }
        let since = *self.over_since.get_or_insert(n.frame);
        let wait = if past > band { HURRY } else { CALM };
        if n.frame < since.saturating_add(wait) || n.frame < self.changed.saturating_add(wait) {
            return None;
        }
        let in_use = n.pool.saturating_add(SLACK);
        let next = if n.budget > in_use { in_use } else { n.budget.saturating_sub(past.clamp(ROOM, STEP)) };
        self.set(n, next.max(floor(n.own)))
    }

    fn set(&mut self, n: Now, to: u64) -> Option<u64> {
        let to = to & !(PAGE - 1);
        if to == n.budget & !(PAGE - 1) {
            return None;
        }
        self.changed = n.frame;
        Some(to)
    }
}

/// What a cut of rule 3 leaves above the most the title held in the last minute.
const RESERVE: u64 = 256 * MIB;
/// What it leaves above its count at the least, when it comes to that.
const MARGIN: u64 = 64 * MIB;
/// Rule 4: less room than this is made up for at once.
const LIFT: u64 = 128 * MIB;
/// A minute at 25 frames a second.
const WINDOW: u64 = 1500;

/// Rule 3: see the module's notes.
#[derive(Debug, Default)]
pub(crate) struct Guarded {
    changed: u64,
    over_since: Option<u64>,
    /// The refusals counted at the last look, and the frame they last grew.
    refused: u64,
    refused_at: Option<u64>,
    /// The most the title held in this window and in the one before: (window, MiB-free bytes).
    peaks: [(u64, u64); 2],
    /// Rule 4.
    lift: bool,
}

impl Guarded {
    pub(crate) const fn new() -> Self {
        Self { changed: 0, over_since: None, refused: 0, refused_at: None, peaks: [(0, 0); 2], lift: false }
    }

    /// Rule 4.
    pub(crate) const fn lifting() -> Self {
        let mut rule = Self::new();
        rule.lift = true;
        rule
    }

    /// The most the title held in this minute and the one before.
    fn peak(&mut self, n: Now) -> u64 {
        let window = n.frame / WINDOW;
        if self.peaks[1].0 != window {
            self.peaks = [if self.peaks[1].0 + 1 == window { self.peaks[1] } else { (0, 0) }, (window, 0)];
        }
        self.peaks[1].1 = self.peaks[1].1.max(n.pool);
        self.peaks[0].1.max(self.peaks[1].1)
    }

    /// The least a cut may leave.
    pub(crate) fn least(peak: u64, n: Now) -> u64 {
        peak.saturating_add(RESERVE).max(n.pool.saturating_add(MARGIN)).min(n.own).max(floor(n.own))
    }

    /// The budget to set, where it changes.
    pub(crate) fn next(&mut self, n: Now) -> Option<u64> {
        let peak = self.peak(n);
        if n.refused != self.refused {
            self.refused = n.refused;
            self.refused_at = Some(n.frame);
        }
        let room = n.budget.saturating_sub(n.pool);
        let hard = n.used > n.limit;
        if self.lift && !hard && room < LIFT && n.budget < n.own {
            return self.set(n, n.pool.saturating_add(RESERVE).min(n.own));
        }
        // Refused near its budget: more, paced, up to its own; past the device's limit, not.
        if let Some(at) = self.refused_at {
            let wait = if room < MARGIN { HURRY } else { CALM };
            if !hard && room < RESERVE && n.budget < n.own && n.frame < at.saturating_add(CALM) {
                if n.frame < self.changed.saturating_add(wait) {
                    return None;
                }
                return self.set(n, n.budget.saturating_add(STEP).min(n.own));
            }
        }
        let band = band(n.target, n.limit);
        if n.used > n.target.saturating_add(band) {
            let since = *self.over_since.get_or_insert(n.frame);
            if n.frame < since.saturating_add(CALM) || n.frame < self.changed.saturating_add(CALM) {
                return None;
            }
            // Only room it has not used: never under what it held of late.
            let least = Self::least(peak, n);
            return if n.budget > least { self.set(n, least) } else { None };
        }
        self.over_since = None;
        let free = n.target.saturating_sub(n.used);
        if free < ROOM || n.budget >= n.own || n.frame < self.changed.saturating_add(CALM) {
            return None;
        }
        self.set(n, n.budget.saturating_add((free / 2).min(RISE)).min(n.own))
    }

    fn set(&mut self, n: Now, to: u64) -> Option<u64> {
        let to = to & !(PAGE - 1);
        if to == n.budget & !(PAGE - 1) {
            return None;
        }
        self.changed = n.frame;
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: u64 = 3977 * MIB;
    const LIMIT: u64 = 11_776 * MIB; // 11.5 GiB
    const TARGET: u64 = LIMIT - LIMIT / 16;

    fn now(frame: u64, budget: u64, pool: u64, used: u64) -> Now {
        Now { frame, budget, own: OWN, pool, used, target: TARGET, limit: LIMIT, refused: 0 }
    }

    /// The rule before, as `crate::pager` has it.
    struct Old(u64);
    impl Old {
        fn next(&mut self, n: Now) -> Option<u64> {
            let over = n.used > n.target;
            if n.frame < self.0 + if over { 5 } else { 30 } {
                return None;
            }
            let next = if over {
                n.budget.saturating_sub(64 * MIB).max(floor(n.own))
            } else if n.used + 256 * MIB <= n.target {
                (n.budget + 32 * MIB).min(n.own)
            } else {
                return None;
            };
            (next != n.budget).then(|| {
                self.0 = n.frame;
                next
            })
        }
    }

    /// 46 minutes at 25 frames a second: what the title wants in its pool, and the rest of the device's memory, as the
    /// session had them; the pool takes what the budget allows. Returns what it was short of on average from the
    /// 39th minute on, the peak of the device's use and the seconds it was over the target, over the band and over the
    /// limit.
    fn replay(mut rule: impl FnMut(Now) -> Option<u64>, wants: impl Fn(u64) -> u64, rest: impl Fn(u64) -> u64) -> (u64, u64, [u64; 3]) {
        let (mut budget, mut pool) = (OWN, 1500 * MIB);
        let (mut short, mut peak, mut over) = (0, 0, [0; 3]);
        for frame in 0..46 * 60 * 25 {
            let minute = frame / 1500;
            let want = wants(minute);
            // 6 MiB a frame at most (150 MB/s).
            let room = want.min(budget);
            pool = if room > pool { (pool + 6 * MIB).min(room) } else { room };
            let used = rest(frame) + pool;
            peak = peak.max(used);
            for (n, line) in [TARGET, TARGET + band(TARGET, LIMIT), LIMIT].into_iter().enumerate() {
                over[n] += u64::from(used > line);
            }
            if minute >= 39 {
                short += want.saturating_sub(budget);
            }
            if let Some(next) = rule(now(frame, budget, pool, used)) {
                budget = next;
            }
        }
        (short / (7 * 1500), peak, over.map(|f| f / 25))
    }

    /// What the session's log has of the pool by the minute (MB, the title's count), and after the 39th, where it stood at
    /// the budget, what it held when it last had room (2,200).
    fn session_wants(minute: u64) -> u64 {
        MIB * match minute {
            0..=3 => 2300,
            4..=5 => 1750,
            6..=9 => 2200,
            10..=17 => 1500,
            18..=19 => 1850,
            20..=23 => 2150,
            24..=27 => 1600,
            28..=29 => 1786,
            30..=38 => 1650,
            _ => 2200,
        }
    }

    /// The rest so that the sum is the log's use; the 30 MiB over for a few seconds in minute 28.
    fn session_rest(frame: u64) -> u64 {
        let minute = frame / 1500;
        let held = session_wants(minute).min(if minute >= 39 { 1988 * MIB } else { u64::MAX });
        let used = match minute {
            0..=27 => 10_850 * MIB,
            28 => if frame % 1500 < 200 { TARGET + 30 * MIB } else { TARGET - 40 * MIB },
            29..=38 => TARGET - 30 * MIB,
            _ => TARGET - 20 * MIB,
        };
        used - held
    }

    #[test]
    fn the_session_is_replayed_without_the_budget_falling_for_good() {
        let mut old = Old(0);
        let (short, peak, over) = replay(|n| old.next(n), session_wants, session_rest);
        // As it was: 212 MB short from the 39th minute to the end.
        assert!(short > 205 * MIB, "{short}");
        assert!(peak < TARGET + 40 * MIB);
        let mut new = Steady::default();
        let (steady, high, above) = replay(|n| new.next(n), session_wants, session_rest);
        println!("short of {} MiB, now {}; peak {} then {} MiB over the target; seconds over target, band, limit {over:?} then {above:?}",
            short / MIB, steady / MIB, (peak - TARGET) / MIB, (high as i64 - TARGET as i64) / MIB as i64);
        assert!(steady < 24 * MIB, "{steady}");
        // It costs memory, most of the 212 MB the title was refused: within twice the band, never the limit.
        assert!(high < TARGET + 2 * band(TARGET, LIMIT), "{high}");
        assert_eq!(above[2], 0);
        // With 250 MiB less in the rest of the memory nothing is short, and the target holds.
        let mut new = Steady::default();
        let (none, high, above) = replay(|n| new.next(n), session_wants, |f| session_rest(f) - 250 * MIB);
        assert_eq!((none, above[0]), (0, 0), "{high}");
    }

    #[test]
    fn a_title_that_wants_too_much_is_held_below_the_limit() {
        // The pool wants its whole budget, the rest grows until half of that would be too much.
        for grown in [0, 200, 400, 600] {
            let mut new = Steady::default();
            let rest = |frame: u64| 8_900 * MIB + grown * MIB * frame / (46 * 1500);
            let (_, peak, over) = replay(|n| new.next(n), |_| 3_900 * MIB, rest);
            assert!(peak < LIMIT, "{grown}: {peak}");
            assert_eq!(over[2], 0, "{grown}");
        }
        // Where the rest alone leaves no room, the budget goes to the floor and stays.
        let mut new = Steady::default();
        let mut budget = OWN;
        for frame in 0..5000 {
            if let Some(b) = new.next(now(frame, budget, budget.min(2500 * MIB), LIMIT)) {
                assert!(b < budget && b >= floor(OWN));
                budget = b;
            }
        }
        assert_eq!(budget, floor(OWN));
    }

    #[test]
    fn a_moment_over_changes_nothing_and_the_unused_part_goes_first() {
        let mut s = Steady::default();
        let far = TARGET + band(TARGET, LIMIT) + 10 * MIB;
        for frame in 0..1000 {
            // Over the target inside the band for good, and past it for a moment now and then.
            let used = if frame % 60 < 20 { far } else { TARGET + 30 * MIB };
            assert_eq!(s.next(now(frame, OWN, 1786 * MIB, used)), None);
        }
        let mut s = Steady::default();
        assert!((0..30).all(|f| s.next(now(f, OWN, 2500 * MIB, far)).is_none()));
        assert_eq!(s.next(now(30, OWN, 2500 * MIB, far)), Some(2564 * MIB));
        // Then by what is over, a second later.
        assert_eq!(s.next(now(59, 2564 * MIB, 2564 * MIB, far)), None);
        assert_eq!(s.next(now(60, 2564 * MIB, 2564 * MIB, far)), Some(2554 * MIB));
        // Far over: at once.
        let mut s = Steady::default();
        let worse = TARGET + 2 * band(TARGET, LIMIT) + MIB;
        assert_eq!(s.next(now(0, 2564 * MIB, 2564 * MIB, worse)), None);
        assert_eq!(s.next(now(5, 2564 * MIB, 2564 * MIB, worse)), Some(2500 * MIB));
    }


    use super::super::pool_budget_sessions::{Session, EVAL_1341, EVAL_1409, SOLO_1219};

    /// Every change rule 2 logged in the two sessions of 20 December, given it again: it makes the same change, and
    /// the last ones took the budget under the title's count. Rule 3, given the same, never does.
    #[test]
    fn rule_2_is_the_logs_and_rule_3_never_cuts_under_the_title() {
        let (mut under, mut seen) = (0, 0);
        for s in [&EVAL_1341, &EVAL_1409] {
            for &(_, before, after, pool, over) in s.cuts {
                let used = (TARGET as i64 + i64::from(over) * MIB as i64) as u64;
                let n = Now { frame: 1_000_000, budget: u64::from(before) * MIB, pool: u64::from(pool) * MIB, used, ..now(0, 0, 0, 0) };
                // Past the band as long as the log had it, and the last change long ago.
                let mut rule = Steady::default();
                rule.next(Now { frame: 0, ..n });
                let got = rule.next(n).map(|b| b / MIB);
                // The log prints whole MB of budgets in 64 KiB pages: within one.
                assert!(got.is_some_and(|g| g.abs_diff(u64::from(after)) <= 1), "{before} -> {after} (in use {pool}, {over} over): {got:?}");
                under += u32::from(after < pool);
                seen += 1;
                let mut guarded = Guarded::default();
                guarded.next(Now { frame: 0, ..n });
                if let Some(b) = guarded.next(n) {
                    assert!(b >= n.pool + MARGIN && b >= n.pool.min(OWN - RESERVE) + RESERVE, "{before}: {b}");
                }
            }
        }
        println!("rule 2: {seen} changes as logged, {under} of them under the title's count");
        assert!(under >= 10, "{under}");
    }

    /// What a replay of a session found under one rule.
    #[derive(Debug, Default)]
    struct Found {
        /// Seconds the budget stood under the title's count (the breakpoint's state), and at it while refused.
        under: u64,
        at: u64,
        /// The least budget, the least room over the count (MiB), the device's peak with the pool counted in it, and
        /// the seconds that was past the limit.
        least: u64,
        room: i64,
        peak: u64,
        past: u64,
    }

    /// The session again, a frame at a time at 25 a second. The device's use is the log's: each minute's highest
    /// for the share of its frames the governor found over the target, its use for the rest, and the exact use
    /// rule 2 logged at each change. The title wants its logged count, 128 MiB more while it was refused, and gives
    /// back only down to what it wants: it never goes under its logged count because a budget fell. The pool counts
    /// in the device's use as well (the worse case for a rule that leaves it more).
    fn replay_session(s: &Session, mut rule: impl FnMut(Now) -> Option<u64>) -> Found {
        let frames = u64::from(s.crash) * 25;
        let at = |t: u64, pts: &[(u32, u32, u32, u32)]| pts.iter().rev().find(|p| u64::from(p.0) * 25 <= t).copied();
        let used_at = |f: u64| -> u64 {
            if let Some(c) = s.cuts.iter().rev().find(|c| u64::from(c.0) * 25 / 10 <= f && f < u64::from(c.0) * 25 / 10 + 32) {
                return (TARGET as i64 + i64::from(c.4) * MIB as i64) as u64;
            }
            // The governor's line after this frame speaks for the minute before it.
            match s.governor.iter().find(|g| u64::from(g.0) * 25 >= f) {
                Some(g) => {
                    let into = (f + 1500).saturating_sub(u64::from(g.0) * 25);
                    u64::from(if into * 1000 < u64::from(g.3) * 1500 { g.2 } else { g.1 }) * MIB
                }
                None => u64::from(s.governor.last().map_or(0, |g| g.1)) * MIB,
            }
        };
        let (mut budget, mut pool, mut refused) = (OWN, 0, 0u64);
        let mut f = Found { least: OWN, room: i64::MAX, ..Found::default() };
        for frame in 0..frames {
            let Some(p) = at(frame, s.pager) else { continue };
            let logged = u64::from(p.1) * MIB;
            let wants = logged + if p.2 > 0 { 128 * MIB } else { 0 };
            let grown = (pool + 6 * MIB).min(wants);
            pool = if wants <= pool { wants } else { grown.min(budget).max(pool.min(logged)) };
            if wants > budget && pool + MIB >= budget {
                refused += 1;
                f.at += 1;
            }
            f.under += u64::from(pool > budget);
            f.room = f.room.min(budget as i64 / MIB as i64 - pool as i64 / MIB as i64);
            let device = used_at(frame).saturating_sub(logged) + pool;
            f.peak = f.peak.max(device);
            f.past += u64::from(device > LIMIT);
            if let Some(next) = rule(Now { frame, budget, pool, used: device, refused, ..now(0, 0, 0, 0) }) {
                budget = next;
                f.least = f.least.min(budget);
            }
        }
        f.under /= 25;
        f.at /= 25;
        f.past /= 25;
        f
    }

    /// Upstream's rule from v0.1.15 (WinMac #336, `next_elastic_budget`), for comparison: never under the title's count
    /// and 128 MiB, 64 MiB down every 5 frames over the target, 32 MiB up every 30 with 256 MiB of room under it.
    #[derive(Default)]
    struct Upstream {
        last: u64,
        changes: u64,
    }

    impl Upstream {
        fn next(&mut self, n: Now) -> Option<u64> {
            let live = (n.pool + 128 * MIB).min(n.own) & !(PAGE - 1);
            let floor = floor(n.own).max(live);
            let next = if n.budget < floor {
                floor
            } else if n.used > n.target {
                n.budget.saturating_sub(64 * MIB).max(floor) & !(PAGE - 1)
            } else if n.used + 256 * MIB <= n.target && n.budget < n.own {
                (n.budget + 32 * MIB).min(n.own) & !(PAGE - 1)
            } else {
                n.budget
            };
            let every = if n.used > n.target { 5 } else { 30 };
            if next == n.budget || n.budget >= live && n.frame < self.last + every {
                return None;
            }
            (self.last, self.changes) = (n.frame, self.changes + 1);
            Some(next)
        }
    }

    /// Both rules keep the budget over what the title holds. Upstream's leaves it 128 MiB of room where rule 3 leaves
    /// what the title used at most in the last minute and 256, and moves the budget many times as often.
    #[test]
    fn upstreams_rule_leaves_the_title_less_room_than_rule_3() {
        for (name, s) in [("19 Dec", &SOLO_1219), ("20 Dec 13:41", &EVAL_1341), ("20 Dec 14:09", &EVAL_1409)] {
            let mut upstream = Upstream::default();
            let theirs = replay_session(s, |n| upstream.next(n));
            let (mut guarded, mut changes) = (Guarded::default(), 0u64);
            let ours = replay_session(s, |n| {
                let to = guarded.next(n);
                changes += u64::from(to.is_some());
                to
            });
            let (mut lifting, mut lifts) = (Guarded::lifting(), 0u64);
            let four = replay_session(s, |n| {
                let to = lifting.next(n);
                if let Some(to) = to {
                    assert!(to >= n.pool || to >= n.budget, "{name}: a cut under the title's count");
                    lifts += 1;
                }
                to
            });
            for (rule, f, changes) in [("upstream's", &theirs, upstream.changes), ("rule 3", &ours, changes), ("rule 4", &four, lifts)] {
                println!(
                    "{name}, {rule}: {} s under the title's count, {} s at it refused, {changes} changes; budget down to {} MiB, room at least {} MiB; the device's peak {} MiB, {} s past the limit",
                    f.under, f.at, f.least / MIB, f.room, f.peak / MIB, f.past
                );
            }
            assert_eq!((ours.under, theirs.under), (0, 0), "{name}");
            assert!(ours.at <= theirs.at && ours.least >= theirs.least && ours.past <= theirs.past, "{name}");
            // Rule 4 is rule 3 with room always there: as little past the limit, the budget nowhere lower.
            assert!(four.room >= 100 && four.under == 0 && four.past == 0 && four.least >= ours.least, "{name}: {four:?}");
        }
    }

    #[test]
    fn the_three_sessions_are_replayed_and_rule_3_keeps_the_title_whole() {
        for (name, s) in [("19 Dec (rule 1)", &SOLO_1219), ("20 Dec 13:41 (rule 2)", &EVAL_1341), ("20 Dec 14:09 (rule 2)", &EVAL_1409)] {
            let mut old = Old(0);
            let one = replay_session(s, |n| old.next(n));
            let mut steady = Steady::default();
            let two = replay_session(s, |n| steady.next(n));
            let mut guarded = Guarded::default();
            let three = replay_session(s, |n| guarded.next(n));
            // Rule 0: the title's own budget, never changed.
            let zero = replay_session(s, |_| None);
            for (rule, f) in [(0, &zero), (1, &one), (2, &two), (3, &three)] {
                println!(
                    "{name}, rule {rule}: {} s under the title's count, {} s at it refused; budget down to {} MiB, room at least {} MiB; the device's peak {} MiB ({} MiB to the limit), {} s past it",
                    f.under, f.at, f.least / MIB, f.room, f.peak / MIB, (LIMIT as i64 - f.peak as i64) / MIB as i64, f.past
                );
            }
            assert_eq!(three.under, 0, "{name}");
            assert!(three.room >= 0, "{name}");
            // Rule 2 failed both of its sessions; the replay finds that again.
            if rule_2_played(s) {
                assert!(two.under > 0 && two.room < 0, "{name}");
            }
            assert_eq!(three.past, 0, "{name}");
        }
    }

    #[test]
    fn small_categories_keep_the_titles_own_budget() {
        // The title's ten categories as AMER's test has them (MiB).
        let own_cats = [1029, 96, 100, 80, 100, 16, 8, 16, 1, 0].map(|m: u64| m * MIB);
        let at = |pool, keep| own_cats.map(|c| category_budget(c, pool, OWN, keep));
        let kept = at(2372 * MIB, true);
        assert_eq!(&kept[5..], &own_cats[5..]);
        assert!(kept[0] < own_cats[0] && kept[0] & 0xFFFF == 0 && kept[1] < own_cats[1]);
        // As before without it: the 1 MiB one falls to 0.56, the 16 MiB ones to 9.5.
        let all = at(2372 * MIB, false);
        assert!(all[8] < MIB && all[5] < 10 * MIB);
        // At or over the title's own, everything is the title's.
        assert_eq!(at(OWN, true), own_cats);
        assert_eq!(at(OWN + MIB, false), own_cats);
    }

    fn rule_2_played(s: &Session) -> bool {
        !s.cuts.is_empty()
    }

    #[test]
    fn rule_3_cuts_only_unused_room_and_gives_room_when_refused() {
        let far = TARGET + band(TARGET, LIMIT) + 100 * MIB;
        let n = |frame, budget, pool, used, refused| Now { frame, budget, pool, used, refused, ..now(0, 0, 0, 0) };
        let mut g = Guarded::default();
        // Over the band: after a second, down to the most held in the minute and the reserve.
        assert_eq!(g.next(n(0, OWN, 2800 * MIB, far, 0)), None);
        assert_eq!(g.next(n(10, OWN, 2500 * MIB, far, 0)), None);
        assert_eq!(g.next(n(30, OWN, 2500 * MIB, far, 0)), Some((2800 + 256) * MIB));
        // Its use falls for a moment: the budget stays.
        assert_eq!(g.next(n(90, 3056 * MIB, 2300 * MIB, far, 0)), None);
        // Refused near it: 64 MiB more each second, not each frame.
        assert_eq!(g.next(n(120, 3056 * MIB, 2900 * MIB, far, 1)), Some(3120 * MIB));
        assert_eq!(g.next(n(130, 3120 * MIB, 2950 * MIB, far, 2)), None);
        assert_eq!(g.next(n(150, 3120 * MIB, 3000 * MIB, far, 3)), Some(3184 * MIB));
        // Past the device's limit: no more, and still never under its count and the margin.
        assert_eq!(g.next(n(200, 3184 * MIB, 3150 * MIB, LIMIT + MIB, 4)), None);
        let mut g = Guarded::default();
        for frame in 0..5000 {
            let budget = 3200 * MIB;
            if let Some(b) = g.next(n(frame, budget, 3150 * MIB, LIMIT + 500 * MIB, 0)) {
                assert!(b >= 3150 * MIB + MARGIN, "{b}");
            }
        }
        // Under the target it rises as rule 2 does, to the title's own.
        let mut g = Guarded::default();
        assert_eq!(g.next(n(100, 3000 * MIB, 2000 * MIB, TARGET - 20 * MIB, 0)), Some(3010 * MIB));
        assert_eq!(g.next(n(200, OWN - MIB, 2000 * MIB, 0, 0)), Some(OWN));
    }

    /// The climb of the session of 20 December 18:41 (its budget lines): 2,633 to 3,003 MB in four minutes, then on to
    /// 3,031, the device 201 to 329 MiB over the target. Rule 3 was refused there; rule 4 is not.
    #[test]
    fn a_climb_into_the_budget_is_met_before_it_is_refused() {
        let climb = |mut rule: Guarded| {
            let (mut budget, mut pool, mut refused, mut least) = (3003 * MIB, 2633 * MIB, 0u64, u64::MAX);
            for frame in 0..7000u64 {
                let wants = (2633 + frame * 400 / 6200).min(3031) * MIB;
                if wants > budget { refused += 1 } else { pool = pool.max(wants) }
                least = least.min(budget - pool);
                if let Some(next) = rule.next(Now { frame: frame + 10_000, refused, used: TARGET + 329 * MIB, ..now(0, budget, pool, 0) }) {
                    budget = next;
                }
            }
            (refused, least / MIB, budget / MIB)
        };
        let (three, four) = (climb(Guarded::new()), climb(Guarded::lifting()));
        println!("(refused, least room, budget at the end): rule 3 {three:?}, rule 4 {four:?}");
        assert!(three.0 > 0 && three.1 == 0);
        assert!(four.0 == 0 && four.1 >= 120, "{four:?}");
        // Past the device's limit rule 4 gives nothing either.
        let mut rule = Guarded::lifting();
        assert_eq!(rule.next(Now { used: LIMIT + MIB, ..now(10_000, 3003 * MIB, 3000 * MIB, 0) }), None);
    }

    #[test]
    fn it_rises_with_little_room_and_stops_at_the_titles_own() {
        let mut s = Steady::default();
        assert_eq!(s.next(now(100, 2000 * MIB, 2000 * MIB, TARGET - 7 * MIB)), None);
        assert_eq!(s.next(now(100, 2000 * MIB, 2000 * MIB, TARGET - 20 * MIB)), Some(2010 * MIB));
        assert_eq!(s.next(now(129, 2010 * MIB, 2000 * MIB, TARGET - 900 * MIB)), None);
        assert_eq!(s.next(now(130, 2010 * MIB, 2000 * MIB, TARGET - 900 * MIB)), Some(2042 * MIB));
        assert_eq!(s.next(now(160, OWN - MIB, 2000 * MIB, 0)), Some(OWN));
        assert_eq!(s.next(now(190, OWN, 2000 * MIB, 0)), None);
    }
}
