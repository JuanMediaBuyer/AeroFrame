#!/usr/bin/env python3
"""The in-session comparisons: of the compute barriers (WINMAC_METAL_SIDES, tools/metal/bridge/sides.h) and, with
--release, of who releases done Metal objects (WINMAC_METAL_REAP_THREAD=sides:..., metal/letgo.rs), with --heap of who
mirrors descriptor slots (WINMAC_METAL_HEAP_EARLY=sides:..., descriptor/early.rs), with --fence of how the title waits for the
GPU (WINMAC_FENCE_WAIT=sides:..., paid.rs), with --helper of the priority of the threads a submission waits for
(WINMAC_METAL_HELPER_PRIORITY=sides:..., helper_rank.rs), with --recorder of the recording threads' (WINMAC_RECORD_PRIORITY=sides:..., recorders.rs), with --record of how many recording threads work at once (WINMAC_RECORD_LIMIT=
<n>:sides:..., record_gate.rs), with --fast of how slots of plain buffer views are made (WINMAC_METAL_FAST_BUFFERS=
sides:2x64,..., descriptor/metal/fast.rs), with --submit of the encoding thread's priority (WINMAC_METAL_SUBMIT_PRIORITY=
critical:sides:..., metal/queue.rs), with --idle of when done Metal objects are released (WINMAC_METAL_REAP_IDLE=sides:...,
metal/letgo.rs), with --walk of how the texture table is looked through (WINMAC_METAL_EVICT_WALK=sides:..., metal/texture.rs), with
--spare of whether a new texture is made of one let go before (WINMAC_METAL_SPARE_TEXTURES=sides:..., metal/spare.rs), with
--nocache of whether streamed files are read past macOS's file cache (WINMAC_DSTORAGE_NOCACHE=sides:..., metal/nocache.rs),
--arena of whether the next step of streamed memory is made ahead (WINMAC_ARENA_AHEAD=sides:..., pager/ahead.rs), with
--near of whether the submitting thread reads changed textures too (WINMAC_METAL_UPLOAD_NEAR=sides:..., metal/texture/near.rs), with
--residency, --alias, --compute and --fault of the bridge's (WINMAC_METAL_LIVE_AB=residency|alias|ahead|fault:<seconds>, tools/metal/bridge/live-ab.h), with
--behind of whether streamed files are inflated behind the title's threads (WINMAC_DSTORAGE_BEHIND=sides:..., metal/behind.rs), with
--ahead of when changed textures are read (WINMAC_METAL_UPLOAD_AHEAD=sides:..., metal/texture/ahead.rs), with --gather of whether the
probes' final gather runs (WINMAC_SKIP_FINAL_GATHER=sides:..., list/metal.rs), with --lean of whether the threads that mirror
descriptor slots share locks (WINMAC_METAL_LEAN_SYNC=sides:..., descriptor/metal/uses.rs) and with --split of when a submission is committed
(WINMAC_MTL4_DRY_SPLIT=sides:..., tools/metal/bridge/dry-split.h).

    python3 tools/macos/sides.py [--release|--heap|--fence|--helper|--recorder|--record|--fast|--submit|--idle|--walk|--spare|--near|--residency|--alias|--compute|--fault|--behind|--ahead|--gather|--lean|--split|--pair] bench-logs/eval-....log

Takes the turns in blocks of A B B A, so a steady drift of the scene cancels, and gives B minus A with the 95 % interval
over the blocks. A block at the 30 fps cap (its four turns under 34 ms a frame on average) is left out: there every switch
looks alike, and enough of them hide a difference (a session of 30 minutes had ten such). A block with a turn more than 40 % off its others is left out and counted (a loading screen, a freeze).
So is a block in which frame generation was not as for most of the session, or something was changed in the menu.
--fast's turns are as long as --helper's and trade sides every other 64 s (B A A B), so each block of one holds the other's
effect too, with one sign in half the blocks and the other in the rest. Both are told as the mean of the two halves.
"""
import datetime
import re
import statistics as st
import sys

T = {1: 12.71, 2: 4.30, 3: 3.18, 4: 2.78, 5: 2.57, 6: 2.45, 7: 2.36, 8: 2.31, 9: 2.26, 10: 2.23, 12: 2.18, 15: 2.13, 20: 2.09, 30: 2.04}


BARRIERS = r"winmac_metal: sides: turn (\d+) side ([AB]): (\d+) frames in [\d.]+ s, GPU ([\d.]+) ms a frame, ([\d.]+) ms"
RELEASE = r"release sides: turn (\d+) side ([AB]): (\d+) frames in [\d.]+ s, ([\d.]+) ms a frame, P95 ([\d.]+) ms"
HEAP = RELEASE.replace("release", "heap")
FENCE = RELEASE.replace("release", "fence")
SPLIT = RELEASE.replace("release", "split")
RECORD = RELEASE.replace("release", "record")
HELPER = RELEASE.replace("release", "helper")
FAST = RELEASE.replace("release", "fast")
SUBMIT = RELEASE.replace("release", "submit")
IDLE = RELEASE.replace("release", "idle")
WALK = RELEASE.replace("release", "walk")
SPARE = RELEASE.replace("release", "spare")
NOCACHE = RELEASE.replace("release", "nocache")
ARENA = RELEASE.replace("release", "arena")
AHEAD = RELEASE.replace("release", "ahead")
NEAR = RELEASE.replace("release", "near")
BEHIND = RELEASE.replace("release", "behind")
GATHER = RELEASE.replace("release", "gather")
LEAN = RELEASE.replace("release", "lean")
RECORDER = RELEASE.replace("release", "recorder")
# Of the bridge (WINMAC_METAL_LIVE_AB, tools/metal/bridge/live-ab.h).
RESIDENCY = RELEASE.replace("release", "residency")
ALIAS = RELEASE.replace("release", "alias")
COMPUTE = RELEASE.replace("release", "compute")
FAULT = RELEASE.replace("release", "fault")
UPLOADS = (r"near uploads: turn (\d+) side ([AB]): (\d+) frames, ([\d.]+) ms of uploads a frame; (\d+) with \d+ textures to read or more, "
           r"([\d.]+) ms of uploads, ([\d.]+) ms a frame")
CAP = 34.0
WAYS = {"--residency": RESIDENCY, "--alias": ALIAS, "--compute": COMPUTE, "--fault": FAULT, "--nocache": NOCACHE, "--arena": ARENA, "--submit": SUBMIT, "--idle": IDLE, "--walk": WALK, "--spare": SPARE, "--near": NEAR, "--behind": BEHIND, "--ahead": AHEAD, "--gather": GATHER, "--lean": LEAN, "--helper": HELPER, "--recorder": RECORDER, "--release": RELEASE, "--heap": HEAP, "--fence": FENCE, "--split": SPLIT, "--record": RECORD, "--fast": FAST}


STAMP = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")


def stamp(line):
    """The time in front of a log line, seconds; None without one."""
    m = STAMP.search(line)
    return datetime.datetime.fromisoformat(m[1]).timestamp() if m else None


def switched(lines):
    """The times something else than the switches changed the picture: [from, to] with frame generation the other way than
    for most of the session, a moment around every other change made in the menu, and a crowd's profile. Also whether it was
    on for most, and for how long it was the other way."""
    now = first = None
    on, since, spans, moments = False, None, {True: [], False: []}, []
    for line in lines:
        at = stamp(line)
        if at is not None:
            now = at
            first = at if first is None else first
        elif now is not None and "MetalFX frame interpolation o" in line:
            to = "interpolation on" in line
            if to != on:
                spans[on].append((since if since is not None else first, now))
                on, since = to, now
        elif now is not None and re.search(r"settings +menu: .* -> ", line):
            moments.append((now - 1, now + 2))
        elif now is not None and "a heavy scene (" in line:
            # The profile opened for a crowd (WINMAC_METAL_GPU_TIMES_HEAVY): its frames are the profiler's. The last line
            # with a time is up to five seconds older than this one.
            m = re.search(r"starts again for (\d+) s", line)
            moments.append((now - 1, now + 7 + (int(m[1]) if m else 60)))
    if now is None:
        return [], False, 0.0
    spans[on].append((since if since is not None else first, now))
    total = {k: sum(b - a for a, b in v) for k, v in spans.items()}
    most = total[True] > total[False]
    # The pictures under way at a change are of neither kind.
    return [(a - 1, b + 2) for a, b in spans[not most]] + moments, most, total[not most]


def touches(spans, begin, end):
    return any(a < end and begin < b for a, b in spans)


def read(lines, pattern, spans=()):
    """The turns by number: side, the two times, frames; without those that touch `spans` (`switched`)."""
    turns = {}
    for line in lines:
        m = re.search(pattern, line)
        if m:
            end, took = stamp(line), re.search(r"frames in ([\d.]+) s", line)
            if spans and end and took and touches(spans, end - float(took[1]) - 1, end):
                continue
            step = re.search(r", step ([\d.]+) ms", line)
            turns[int(m[1])] = (m[2], float(m[4]), float(m[5]), int(m[3])) + ((float(step[1]),) if step else ())
    return turns


def blocks(turns, frame=1):
    """The whole blocks of four by their first turn, B first ones too, how many were left out, and how many at the cap.
    `frame`: which of a turn's times is the frame's."""
    kept, left, capped = {}, 0, 0
    for first in range(0, max(turns, default=-1) + 1, 4):
        four = [turns.get(first + i) for i in range(4)]
        if None in four or "".join(t[0] for t in four) not in ("ABBA", "BAAB"):
            left += 1
            continue
        gpu = [t[1] for t in four]
        if max(gpu) > 1.4 * min(gpu) or max(t[2] for t in four) > 1.6 * min(t[2] for t in four):
            left += 1
            continue
        if st.mean(t[frame] for t in four) < CAP:
            capped += 1
            continue
        kept[first] = four
    return kept, left, capped


def halves(lines, firsts):
    """Which of the blocks starting at `firsts` have --fast's sides traded; all in one half without its turns."""
    fast = read(lines, FAST)
    return [fast.get(f, "A")[0] for f in firsts]


def mean(d, half):
    """The mean of the halves' means and what to add on both sides for 95 %; one half alone if the other has too few."""
    groups = [g for g in ([x for x, h in zip(d, half) if h == side] for side in "AB") if g]
    if len(groups) == 2 and min(map(len, groups)) < 3:
        groups = [d]
    free = sum(len(g) - 1 for g in groups)
    error = sum(st.variance(g) / len(g) for g in groups) ** 0.5 / len(groups)
    return st.mean(st.mean(g) for g in groups), T[max(k for k in T if k <= free)] * error


def pair(path):
    """The helpers' priority and the recording limit together, from the helpers' turns: the limit's are twice as long
    from the same start, so eight turns hold each of the four combinations twice, balanced against a steady drift."""
    lines = open(path, errors="replace").readlines()
    turns = {t: v[1] for t, v in read(lines, HELPER, switched(lines)[0]).items()}
    rows, firsts = [], []
    for first in range(0, max(turns, default=-1) + 1, 8):
        eight = [turns.get(first + i) for i in range(8)]
        if None in eight or max(eight) > 1.4 * min(eight) or st.mean(eight) < CAP:
            continue
        firsts.append(first)
        rows.append([(eight[i] + eight[j]) / 2 for i, j in ((0, 7), (1, 6), (3, 4), (2, 5))])
    if len(rows) < 3:
        print(f"{len(rows)} whole blocks of eight turns: too few to say anything")
        return 1
    base = st.mean(r[0] for r in rows)
    print(f"neither: {base:.2f} ms a frame in all")
    half = halves(lines, firsts)
    for name, i in (("helpers' priority alone", 1), ("recording limit alone", 2), ("both", 3)):
        d, e = mean([r[i] - r[0] for r in rows], half)
        print(f"{name}: {d:+.2f} ms (95 %: {d - e:+.2f} to {d + e:+.2f})")
    print(f"{len(rows)} blocks")
    return 0


def uploads(lines, spans):
    """What the submitting thread's uploads cost on both sides, and the frames of the streaming stretches by themselves:
    every block counts, at the cap too, for the time of the uploads is no less there."""
    turns = {}
    for line in lines:
        m = re.search(UPLOADS, line)
        if m and not (spans and stamp(line) and touches(spans, stamp(line) - 5, stamp(line))):
            turns[int(m[1])] = (m[2], int(m[3]), float(m[4]), int(m[5]), float(m[6]), float(m[7]))
    for name, count, value in (("uploads ms a frame", 1, 2), ("uploads ms in streaming frames", 3, 4), ("frame ms of streaming frames", 3, 5)):
        found = []
        for first in range(0, max(turns, default=-1) + 1, 4):
            four = [turns.get(first + i) for i in range(4)]
            if None in four or "".join(t[0] for t in four) not in ("ABBA", "BAAB"):
                continue
            n = {s: sum(t[count] for t in four if t[0] == s) for s in "AB"}
            if min(n.values()) < 8:
                continue
            found.append({s: sum(t[count] * t[value] for t in four if t[0] == s) / n[s] for s in "AB"})
        if len(found) < 3:
            print(f"{name}: {len(found)} blocks have them, too few to say anything")
            continue
        a = st.mean(f["A"] for f in found)
        d, e = mean([f["B"] - f["A"] for f in found], ["A"] * len(found))
        say = "no difference shown" if abs(d) <= e else "B is quicker" if d < 0 else "B is slower"
        print(f"{name}: A {a:.2f}, B {a + d:.2f}: {d:+.2f} ms (95 %: {d - e:+.2f} to {d + e:+.2f}), {say}; {len(found)} blocks")


def main(path, pattern=BARRIERS):
    lines = open(path, errors="replace").readlines()
    spans, _, other = switched(lines)
    kept, left, capped = blocks(read(lines, pattern, spans), 2 if pattern == BARRIERS else 1)
    if len(kept) < 3:
        print(f"{len(kept)} whole blocks of A B B A, {left} left out, {capped} at the 30 fps cap: too few to say anything")
        return 1
    half = halves(lines, kept) if pattern in (HELPER, FAST) else ["A"] * len(kept)
    names = ("frame ms in all", "P95 of a turn's frames, ms") if pattern != BARRIERS else ("GPU ms a frame", "frame ms in all")
    told = [(names[0], 1), (names[1], 2)]
    # What is done in one frame of many leaves the mean as it is; the step from each frame to the next has it.
    if all(len(t) > 4 for b in kept.values() for t in b):
        told.append(("step from frame to frame, ms", 4))
    for name, i in told:
        side = lambda b, which: st.mean(t[i] for t in b if t[0] == which)
        a = st.mean(side(b, "A") for b in kept.values())
        d, e = mean([side(b, "B") - side(b, "A") for b in kept.values()], half)
        say = "no difference shown" if abs(d) <= e else "B is quicker" if d < 0 else "B is slower"
        print(f"{name}: A {a:.2f}, B {a + d:.2f}: {d:+.2f} ms (95 %: {d - e:+.2f} to {d + e:+.2f}), {say}")
    if pattern == NEAR:
        uploads(lines, spans)
    print(f"{len(kept)} blocks, {left} left out, {capped} at the 30 fps cap" + (f"; without {other:.0f} s in which frame generation was switched" if other else ""))
    return 0


if __name__ == "__main__":
    if "--pair" in sys.argv[1:-1]:
        sys.exit(pair(sys.argv[-1]))
    sys.exit(main(sys.argv[-1], next((WAYS[a] for a in sys.argv[1:-1] if a in WAYS), BARRIERS)))
