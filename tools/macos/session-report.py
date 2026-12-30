#!/usr/bin/env python3
"""What a played session reached of the goals, from its log: python3 tools/macos/session-report.py bench-logs/<name>.log [from [to]]

from, to: seconds after the first frame summary (300 and 2160: evaluate.sh's minutes 5 to 36, before its profilers). Every
frame of that time counts, menus and loading too, so play through it. The .sys file beside the log gives the swap.
The frame rate is of rendered frames; with frame generation on, the frames it makes are not in these times. Where it was
switched for a while (the menu over the game), those seconds are left out and named: rendered frames are fewer then.
"""
import datetime, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sides

GOALS = {"fps": 30.0, "gpu": 31.0, "p95": 36.0, "p99": 45.0, "minutes": 60.0}


def read(path, begin, end):
    s = {"ft": [], "gpu": [], "gpu_w": [], "upload": [], "idle": [], "errors": 0, "late": 0, "held_out": 0, "ahead": [], "reading": [], "alloc": 0.0, "last": 0.0, "panics": 0, "seen": 0, "windows": [], "long": [], "machine": [], "eviction": [], "pager": [], "spare": "", "sound": [], "asked": [0, 0], "fsr": "", "replaced": 0}
    first = inside = late_at = None
    colour = re.compile(r"\x1b\[[0-9;]*m")
    lines = [colour.sub("", line) for line in open(path, errors="replace")]
    spans, s["fg"], s["other"] = sides.switched(lines)
    for line in lines:
        if "metal frame summary" in line:
            m = re.search(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z", line)
            if not m:
                continue
            t = datetime.datetime.fromisoformat(m[1]).timestamp()
            first = t if first is None else first
            s["last"] = t - first
            # The line is of the five seconds before it.
            inside = begin <= t - first < end and not sides.touches(spans, t - 5, t)
            v = dict(re.findall(r"(\w+)=([\d.]+)", line))
            s["errors"] = max(s["errors"], int(float(v.get("gpu_errors", 0))))
            if inside:
                s["seen"] += 1
                s["gpu"].append(float(v["gpu_ms"])); s["upload"].append(float(v.get("upload_ms", 0)))
                s["idle"].append(max(0.0, float(v["frame_ms"]) - float(v["gpu_ms"])))
                s["windows"].append((t - first, float(v["frame_ms"])))
        elif "metal hitch: " in line and inside:
            v = {k: float(x) for k, x in re.findall(r"(\w+)=(-?[\d.]+)", line)}
            m = re.search(r"new_pipelines=\[([\d, ]+)\]", line)
            v["pipelines"] = sum(int(x) for x in m[1].split(",")) if m else 0
            s["long"].append(v)
        elif "metal machine: " in line and inside:
            s["machine"].append({k: float(x) for k, x in re.findall(r"(\w+)=(-?[\d.]+)", line)})
        elif "metal frame times" in line and inside:
            took = [int(x) / 10 for x in line.rsplit(": ", 1)[-1].split() if x.isdigit()]
            s["ft"] += took
            m = re.search(r"up to frame (\d+)", line)
            if m and took:
                # The frame in which unused textures are looked for, one in 15, against the mean of its five seconds.
                base, usual = int(m[1]) - len(took) + 1, sum(took) / len(took)
                s["eviction"] += [x - usual for i, x in enumerate(took) if (base + i) % 15 == 0]
        elif "first FSR 4 frame encoded" in line:
            s["fsr"] = re.search(r"\d+x\d+ -> \d+x\d+", line)[0]
        elif "FSR 4 replaced by MetalFX" in line:
            s["replaced"] = int(re.search(r": (\d+) frames", line)[1])
        elif "streamed memory per frame" in line and inside:
            m = re.search(r"now in use ([\d.]+) MB by its.*?, ([\d.]+) MB in all", line)
            if m:
                s["pager"].append((float(m[1]), float(m[2])))
        elif "metal spare textures, a frame" in line and inside:
            s["spare"] = line.split("a frame:", 1)[1].strip()
        elif "late command buffer (" in line:
            # One freeze makes a line for every buffer that was behind it.
            m = re.search(r"committed at ([\d.]+) s, done (\d+) ms", line)
            if m and int(m[2]) >= 1000:
                s["late"] += late_at is None or abs(float(m[1]) - late_at) > 10
                late_at = float(m[1])
        elif "did not finish a picture's work" in line:
            s["held_out"] += 1
        elif "uploads ahead, a frame" in line and inside:
            s["ahead"].append([float(x) for x in re.findall(r"([\d.]+) (?:textures read|left to)", line)])
        elif "uploads' reading, a frame" in line and inside:
            s["reading"].append([float(x) for x in re.findall(r"([\d.]+) (?:times|textures|MiB to read|ms together|parts)", line)])
        elif "memory at periodic: device" in line:
            m = re.search(r"device ([\d.]+) GiB allocated of ([\d.]+)", line)
            if m:
                s["alloc"], s["room"] = max(s["alloc"], float(m[1])), float(m[2])
        elif "spatial audio stream opened" in line:
            m = re.search(r"\bopen=(\d+)", line)
            if m:
                s["sound"].append(int(m[1]))
        elif "sound output: the title asks for a new one" in line:
            s["asked"]["kept=true" in line] += 1
        elif "panicked at" in line:
            s["panics"] += 1
    return s


def swap(path):
    """The most swap in use and the last, MB; None without the file."""
    if not os.path.exists(path):
        return None
    used = [float(x) for x in re.findall(r"swap_used=([\d.]+)M", open(path, errors="replace").read())]
    return (max(used), used[-1]) if used else None


def under(windows, fps=20.0):
    """Of the five-second windows (seconds, ms a frame): how many lie under `fps`, the longest run of them in seconds, the
    slowest one's rate and when it was. Two windows are one run if no other lies between."""
    slow = longest = run = 0
    for _, ms in windows:
        run = run + 1 if ms > 1000 / fps else 0
        slow, longest = slow + (run > 0), max(longest, run)
    at, worst = max(windows, key=lambda w: w[1])
    return slow, longest * 5, 1000 / worst, at


def cause(h):
    """What stands out in a long frame's line (metal/mod.rs, "metal hitch")."""
    ms = h["ms"]
    if h["pipelines"]:
        return "new pipelines"
    if h.get("upload_ms", 0) > 25:
        return "uploads"
    if h.get("gpu_ms", 0) > 0.75 * ms:
        return "the GPU"
    if h.get("submit_ms", 0) > 0.5 * ms:
        return "a submission"
    return "no work from the title"


def long_frames(long, machine):
    """The frames over 100 ms by what stands out, and what the Mac gave in those with nothing on our side."""
    long = [h for h in long if h.get("ms", 0) > 100]
    if not long:
        return []
    by = {}
    for h in long:
        by.setdefault(cause(h), []).append(h)
    out = ["  frames over 100 ms by what stands out: " + ", ".join(f"{k} {len(v)}" for k, v in sorted(by.items(), key=lambda x: -len(x[1])))]
    idle = [h for h in by.get("no work from the title", []) if "queued" in h]
    if idle and machine:
        mid = lambda v: sorted(v)[len(v) // 2]
        told = ", ".join(f"{name} {mid([h[k] for h in idle]):.{d}f} ({mid([m[k] for m in machine]):.{d}f})" for k, name, d in (
            ("cores", "cores in use", 1), ("queued", "threads with no core", 1), ("pageins", "faults read from the disk", 0), ("decompressed", "pages out of the compressor", 0)))
        out.append(f"    in those with no work from the title, median and (a usual frame): {told}")
    return out


def report(path, begin=300.0, end=2160.0):
    s = read(path, begin, end)
    ft = sorted(s["ft"])
    if len(ft) < 100:
        return [f"{os.path.basename(path)}: {len(ft)} frames after minute {begin / 60:.0f}{f' and before {end / 60:.0f}' if end < 1e6 else ''}: too few (it needs WINMAC_METAL_STATS=1 and WINMAC_METAL_FRAME_TIMES=1)"]
    q = lambda p: ft[min(len(ft) - 1, int(len(ft) * p))]
    mean = lambda v: sum(v) / max(1, len(v))
    fps, played = 1000 * len(ft) / sum(ft), s["last"] / 60
    freezes = sum(f >= 1000 for f in ft)
    row = lambda ok, what, got, goal: f"  {'reached' if ok else 'NOT    '}  {what:<26} {got:<34} goal {goal}"
    out = [f"{os.path.basename(path)}: {len(ft)} frames, minutes {begin / 60:.0f} to {min(end / 60, played):.0f} of {played:.0f}"]
    out.append(row(fps >= GOALS["fps"] - 0.3, "real frame rate", f"{fps:.1f} fps, median {q(.5):.1f} ms", "30 fps"))
    out.append(row(mean(s["gpu"]) <= GOALS["gpu"], "GPU time a frame", f"{mean(s['gpu']):.1f} ms, {mean(s['idle']):.1f} ms beside it", "30 to 31 ms"))
    out.append(row(q(.95) <= GOALS["p95"], "95th percentile", f"{q(.95):.1f} ms", "36 ms"))
    out.append(row(q(.99) <= GOALS["p99"], "99th percentile", f"{q(.99):.1f} ms, longest {ft[-1]:.0f}", "45 ms"))
    if s["windows"]:
        slow, longest, worst, at = under(s["windows"])
        out.append(row(not slow, "stretches under 20 fps", f"{slow} of {len(s['windows'])} times 5 s, longest {longest} s", "none"))
    out.append(row(not freezes and not s["late"], "freezes over a second", f"{freezes}; GPU stood still {s['late']} times in all", "none"))
    out.append(row(not s["errors"] and not s["panics"], "faults", f"{s['errors']} GPU errors, {s['panics']} crashes caught", "none"))
    out.append(row(played >= GOALS["minutes"], "length", f"{played:.0f} min", "60 min without a crash"))
    more = f"  frames over 100 ms: {sum(f > 100 for f in ft)}; uploads in the submission {mean(s['upload']):.2f} ms a frame"
    if s["fg"]:
        out[0] += ", frame generation on: rendered frames only"
    if s["other"]:
        out[0] += f", without {s['other']:.0f} s with frame generation {'off' if s['fg'] else 'on'}"
    if s["ahead"]:
        a = [x for x in s["ahead"] if len(x) == 2]
        more += f" ({mean([x[0] for x in a]):.1f} textures read ahead, {mean([x[1] for x in a]):.1f} left)"
    out.append(more)
    out += long_frames(s["long"], s["machine"])
    if s["windows"]:
        out.append(f"  slowest five seconds: {worst:.1f} fps at minute {at / 60:.1f}; the slowest hundredth of the frames: {1000 / mean(ft[int(len(ft) * .99):]):.1f} fps")
    if s["eviction"]:
        out.append(f"  the frame that looks for unused textures (one in 15): {mean(s['eviction']):+.1f} ms against the others")
    if s["pager"]:
        out.append(f"  streamed memory: {mean([p[0] for p in s['pager']]):.0f} MB in use, {mean([p[1] for p in s['pager']]):.0f} MB committed for it")
    if s["spare"]:
        out.append(f"  textures used again, a frame, at the end: {s['spare']}")
    if s["alloc"]:
        w = swap(re.sub(r"\.log$", ".sys", path))
        out.append(f"  GPU memory at most {s['alloc']:.1f} of {s['room']:.1f} GiB" + (f"; swap at most {w[0] / 1024:.1f} GiB, {w[1] / 1024:.1f} at the end" if w else ""))
    if s["sound"]:
        made, kept = s["asked"]
        out.append(f"  sound streams opened in the whole session: {len(s['sound'])}, at most {max(s['sound'])} at once" + (f"; requests for a new output: {made} followed, {kept} put off or more" if made + kept else ""))
    if s["fsr"] or s["replaced"]:
        out.append(f"  upscaler: FSR 4{' ' + s['fsr'] if s['fsr'] else ', no frame'}" + (f"; MetalFX in its place in {s['replaced']} frames or more" if s["replaced"] else ""))
    if s["held_out"]:
        out.append(f"  {s['held_out']} pictures were shown after 4 s of waiting for the main queue: the freeze is not the display queue's")
    return out


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    print("\n".join(report(sys.argv[1], *map(float, sys.argv[2:4]))))
