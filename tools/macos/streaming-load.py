#!/usr/bin/env python3
"""Frame times at like loads of streaming, for one played session or two: what cannot take turns within a session
(WINMAC_PAGER_PACKED, a build) is told apart from a drive that streamed more.

    python3 tools/macos/streaming-load.py bench-logs/<name>.log [bench-logs/<other>.log]

Every five seconds of minutes 5 to 36 go by the MB/s read from the title's packages into the same six classes for both.
For each: the seconds, the frame, the GPU's part, the streamed memory in use and committed for it, and the pages a second macOS
took out of its compressor (from the .sys file beside the log). With two sessions, the second minus the first over the
classes both have, weighed alike, with a 95 % interval from drawing minutes of play anew. Two drives are never the same: an interval
that leaves zero out says the sessions differ, not that the switch did it.
"""
import datetime, os, random, re, statistics as st, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sides

EDGES = [30, 70, 110, 150, 200]
FIELDS = (("frame", "frame ms"), ("gpu", "GPU ms"), ("used", "in use MB"), ("all", "committed MB"), ("pages", "decompressed/s"))


def read(path, begin=300.0, end=2160.0):
    """The five-second windows: when (seconds from the first), MB/s and FIELDS, those the log has."""
    colour, out, first, now, near = re.compile(r"\x1b\[[0-9;]*m"), [], None, None, {}
    lines = [colour.sub("", line) for line in open(path, errors="replace")]
    spans, _, _ = sides.switched(lines)
    for line in lines:
        at = sides.stamp(line)
        now = at if at is not None else now
        if "dstorage: last" in line and (m := re.search(r"\bmb_per_s=([\d.]+)", line)):
            near["rate"] = (now, float(m[1]))
        elif "streamed memory per frame" in line and (m := re.search(r"now in use ([\d.]+) MB by its.*?, ([\d.]+) MB in all", line)):
            near["used"], near["all"] = (now, float(m[1])), (now, float(m[2]))
        elif "metal frame summary" in line and at is not None:
            first = at if first is None else first
            v = dict(re.findall(r"(\w+)=([\d.]+)", line))
            if begin <= at - first < end and not sides.touches(spans, at - 5, at):
                out.append({"at": at - first, "clock": at, "frame": float(v["frame_ms"]), "gpu": float(v["gpu_ms"])})
        # The lines of one five seconds come within a second or two of each other, in any order.
        if out:
            for k, (t, x) in near.items():
                if abs(out[-1]["clock"] - t) <= 3:
                    out[-1].setdefault(k, x)
    pages = {}
    sys_file = re.sub(r"\.log$", ".sys", path)
    if os.path.exists(sys_file):
        for m in re.finditer(r"^-- (\d+):(\d+):(\d+) .*\bdecompressed=(\d+)", open(sys_file, errors="replace").read(), re.M):
            # A reading of over 100,000 is the total since the start, which the sampler gives now and then.
            if int(m[4]) < 100_000:
                pages[int(m[1]) * 3600 + int(m[2]) * 60 + int(m[3])] = int(m[4])
    for w in out:
        clock = datetime.datetime.fromtimestamp(w["clock"])
        s = clock.hour * 3600 + clock.minute * 60 + clock.second
        near_by = [pages[t % 86400] for t in range(s - 4, s + 1) if t % 86400 in pages]
        if near_by:
            w["pages"] = st.mean(near_by)
    return [w for w in out if "rate" in w]


def by_class(windows):
    kept = [[] for _ in range(len(EDGES) + 1)]
    for w in windows:
        kept[sum(w["rate"] >= e for e in EDGES)].append(w)
    return kept


def mean(windows, field):
    v = [w[field] for w in windows if field in w]
    return st.mean(v) if v else None


def between(a, b, field, least=4):
    """The second's mean minus the first's over the classes both have `least` windows of, weighed alike."""
    d = [mean(y, field) - mean(x, field) for x, y in zip(by_class(a), by_class(b)) if min(len(x), len(y)) >= least and mean(x, field) is not None and mean(y, field) is not None]
    return st.mean(d) if d else None


def again(windows, rng):
    """As many whole minutes, drawn anew: windows beside each other are alike, minutes much less."""
    minutes = {}
    for w in windows:
        minutes.setdefault(int(w["at"] // 60), []).append(w)
    keys = list(minutes)
    return [w for k in rng.choices(keys, k=len(keys)) for w in minutes[k]]


def main(paths):
    sessions = [read(p) for p in paths]
    for path, windows in zip(paths, sessions):
        print(f"{os.path.basename(path)}: {len(windows)} times 5 s")
        print("  MB/s read " + "".join(f"{name:>16}" for _, name in (("", "seconds"),) + FIELDS))
        for i, c in enumerate(by_class(windows)):
            label = f"{EDGES[i - 1] if i else 0} to {EDGES[i]}" if i < len(EDGES) else f"{EDGES[-1]} and more"
            cells = [mean(c, f) for f, _ in FIELDS]
            print(f"  {label:<12}{5 * len(c):>14}" + "".join(f"{'' if x is None else f'{x:.1f}':>16}" for x in cells))
    if len(sessions) == 2 and all(sessions):
        rng = random.Random(1)
        print("the second minus the first at like loads:")
        for field, name in FIELDS:
            d = between(*sessions, field)
            if d is None:
                continue
            draws = sorted(x for x in (between(again(sessions[0], rng), again(sessions[1], rng), field) for _ in range(400)) if x is not None)
            print(f"  {name:<15} {d:+8.1f}   95 % {draws[int(len(draws) * .025)]:+.1f} to {draws[int(len(draws) * .975) - 1]:+.1f}")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    main(sys.argv[1:])
