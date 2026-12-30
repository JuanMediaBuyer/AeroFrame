#!/usr/bin/env python3
"""Reads the four runs of `bench.sh <test>` (or any two logs) and compares them.

  ab-report.py <folder> <test> [from-minute to-minute]
  ab-report.py <a.log> <b.log> [from-minute to-minute]

Only windows in the world count: the GPU at 20 ms a frame or more, no pipeline made. Minutes count from the first such
window. A difference is called one only if both B runs are past both A runs, and the two sides drew about as much.
"""
import os
import re
import statistics as st
import sys


def windows(path):
    rows, cur, made, errors = [], None, None, 0
    for line in open(path, errors="replace"):
        line = re.sub(r"\x1b\[[0-9;]*m", "", line)
        if "metal frame summary" in line:
            kv = dict(re.findall(r"(\w+)=([\w.]+)", line))
            h, m, s = map(int, line[11:19].split(":"))
            now = re.search(r"pipelines=\[([\d, ]+)\]", line)
            now = now and now[1]
            cur = {"t": h * 3600 + m * 60 + s, "new": made is not None and now != made, "drawable": kv.get("drawable", "")}
            made = now
            for k in ("fps", "frame_ms", "gpu_ms", "upload_ms", "skipped", "gpu_errors", "worst_ms", "hitches"):
                cur[k] = float(kv.get(k, 0))
            rows.append(cur)
        elif cur is None:
            continue
        elif "metal frame times" in line:
            cur["each"] = [int(x) / 10 for x in line.rsplit(": ", 1)[1].split()]
        elif "metal upload split" in line:
            for k in ("detile_ms", "dirty"):
                m = re.search(k + r"=([\d.]+)", line)
                if m:
                    cur[k] = float(m[1])
        elif "cpu in calls" in line and cur["fps"] > 0:
            frames = 5 * cur["fps"]
            m = re.search(r"gpu busy (\d+) ms idle (\d+) ms.*?before commit (\d+) ms", line)
            if m:
                busy, idle, before = map(float, m.groups())
                cur["busy_pct"], cur["before_ms"] = 100 * busy / max(busy + idle, 1), before / frames
            for k, pat in (("submit_ms", r"submit (\d+) ms"), ("dispatches", r"dispatches (\d+)"), ("passes", r"\| passes (\d+)"), ("barriers", r"barriers sent (\d+)"), ("cbs", r"in (\d+) CBs"), ("encoders", r"encoders: compute (\d+)")):
                m = re.search(pat, line)
                if m:
                    cur[k] = float(m[1]) / frames
        elif "memory at periodic" in line:
            m = re.search(r"device ([\d.]+) GiB", line)
            if m:
                cur["device_gib"] = float(m[1])
    for a, b in zip(rows, rows[1:]):
        if b["t"] < a["t"]:
            b["t"] += 86400
    return rows


def share(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * p))]


MEANS = ("gpu_ms", "busy_pct", "before_ms", "submit_ms", "upload_ms", "detile_ms", "dispatches", "passes", "barriers", "cbs", "encoders", "device_gib")


def run(path, lo, hi):
    rows = [r for r in windows(path) if r["gpu_ms"] >= 20]
    if not rows:
        sys.exit(f"{path}: no time in the world")
    first = rows[0]["t"]
    rows = [r for r in rows if lo * 60 <= r["t"] - first < hi * 60 and not r["new"]]
    if len(rows) < 6:
        sys.exit(f"{path}: fewer than 30 s in the world in those minutes")
    out = {"windows": len(rows)}
    # Frames over the time they took: the mean of windows' rates would count slow ones for less.
    out["fps"] = sum(5 * r["fps"] for r in rows) / sum(5 * r["fps"] * r["frame_ms"] / 1000 for r in rows)
    each = [x for r in rows for x in r.get("each", [])]
    if each:
        slow = sorted(each)[-max(1, len(each) // 100):]
        out.update(low1=1000 / st.mean(slow), p50=share(each, 0.5), p95=share(each, 0.95), p99=share(each, 0.99))
    else:
        out.update(p50=share([r["frame_ms"] for r in rows], 0.5))
    for k in MEANS:
        v = [r[k] for r in rows if k in r]
        if v:
            out[k] = st.mean(v)
    # A frame that left draws out is not the frame: its GPU time tells nothing of the work done.
    whole = [r for r in rows if not r["skipped"]]
    out["skip_pct"] = 100 * (len(rows) - len(whole)) / len(rows)
    if len(whole) >= 6:
        out["gpu_whole"], out["fps_whole"] = st.mean(r["gpu_ms"] for r in whole), st.mean(r["fps"] for r in whole)
    out["hitch_min"] = sum(r["hitches"] for r in rows) / (len(rows) / 12)
    out["skipped"], out["gpu_errors"] = sum(r["skipped"] for r in rows), max(r["gpu_errors"] for r in rows)
    out["drawable"] = max({r["drawable"] for r in rows}, key=[r["drawable"] for r in rows].count)
    system = path[:-4] + ".sys"
    if os.path.exists(system):
        text = open(system).read()
        n = lambda pat: [float(x) for x in re.findall(pat, text)]
        swaps, heat = n(r"swapouts=(\d+)"), n(r"thermal=(\d+)")
        if swaps:
            out["swapouts"] = swaps[-1] - swaps[0]
        if heat:
            out["thermal_min"] = min(heat)
    return out


SHOW = (("fps", "native FPS", 1), ("low1", "1 % low FPS", 1), ("p50", "frame p50 ms", -1), ("p95", "frame p95 ms", -1), ("p99", "frame p99 ms", -1),
        ("hitch_min", "frames over 100 ms a min", -1),
        ("gpu_ms", "GPU ms", -1), ("gpu_whole", "GPU ms, nothing skipped", -1), ("fps_whole", "FPS, nothing skipped", 1), ("skip_pct", "windows with skips %", -1), ("busy_pct", "GPU busy %", 1), ("before_ms", "idle before commit ms", -1), ("submit_ms", "submit ms", -1),
        ("upload_ms", "texture upload ms", -1), ("detile_ms", "detile ms", -1), ("device_gib", "device memory GiB", -1),
        ("skipped", "skipped draws", -1), ("gpu_errors", "GPU errors", -1), ("swapouts", "pages swapped out", -1), ("thermal_min", "CPU speed limit %", 1),
        ("cbs", "command buffers a frame", -1), ("encoders", "compute encoders a frame", 0), ("dispatches", "dispatches a frame", 0), ("passes", "passes a frame", 0), ("windows", "5 s windows", 0))


def main(args):
    minutes = [float(a) for a in args if re.fullmatch(r"[\d.]+", a)]
    names = [a for a in args if not re.fullmatch(r"[\d.]+", a)]
    lo, hi = (minutes + [0, 1e9][len(minutes):])[:2]
    if len(names) == 2 and os.path.isfile(names[0]):
        a, b = [names[0]], [names[1]]
    elif len(names) == 2:
        at = lambda i: os.path.join(names[0], f"ab-{names[1]}-{i}.log")
        a, b = [p for p in map(at, ("1a", "4a")) if os.path.exists(p)], [p for p in map(at, ("2b", "3b")) if os.path.exists(p)]
    else:
        sys.exit(__doc__)
    if not a or not b:
        sys.exit("a run of each side is needed")
    ra, rb = [run(p, lo, hi) for p in a], [run(p, lo, hi) for p in b]
    print(f"{'':24}{'A runs':>20}{'B runs':>20}{'B - A':>10}")
    for k, name, better in SHOW:
        va, vb = [r[k] for r in ra if k in r], [r[k] for r in rb if k in r]
        if not va or not vb:
            continue
        d = st.mean(vb) - st.mean(va)
        mark = ""
        if better and len(va) == len(vb) == 2:
            apart = min(vb) > max(va) if d > 0 else max(vb) < min(va)
            mark = ("better" if d * better > 0 else "worse") if apart and d else "within the runs' spread"
        pct = f"{100 * d / st.mean(va):+.1f} %" if st.mean(va) else f"{d:+.1f}"
        print(f"{name:24}{' / '.join(f'{v:.1f}' for v in va):>20}{' / '.join(f'{v:.1f}' for v in vb):>20}{pct:>10}  {mark}")
    print("drawable: A " + ", ".join(r["drawable"] for r in ra) + "; B " + ", ".join(r["drawable"] for r in rb))
    work = [abs(st.mean(r[k] for r in rb if k in r) / st.mean(r[k] for r in ra if k in r) - 1) for k in ("dispatches", "passes") if all(k in r for r in ra + rb)]
    if work and max(work) > 0.1:
        print(f"NOT COMPARABLE: the two sides' work a frame differs by {100 * max(work):.0f} %. Another route or place: play the same one.")
    if max(r["skip_pct"] for r in ra + rb) > 10:
        print("NOT WARM: draws were skipped in more than 1 window of 10 while pipelines were made. Warm that side and run it again.")
    if len(ra) < 2 or len(rb) < 2:
        print("Fewer than two runs a side: no verdict. Two runs of one setting have differed by 27 % on this Mac.")


if __name__ == "__main__":
    main(sys.argv[1:])
