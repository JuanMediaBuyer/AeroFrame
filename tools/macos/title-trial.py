#!/usr/bin/env python3
"""What each part of WINMAC_TITLE_SET cost in a session with WINMAC_TITLE_TRIAL (crates/winmac-hle/src/title_fields.rs).

    python3 tools/macos/title-trial.py <log>

A part is on (B) for the two middle turns of four. Each block of four gives one difference, B less A, of the GPU's time and
the frame's, from the log's frame lines that lie whole inside a turn (the first 4 s of a turn are left out: the title makes
the change over some frames). A block counts only with all four turns; under six blocks of a part, nothing is said of it but
the numbers. Frame times at the 30 fps cap do not move, GPU times do.
"""
import datetime
import random
import re
import statistics as st
import sys

STAMP = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
TURN = re.compile(r"title trial: turn (\d+) part (\d+) side ([AB]) \((.*?)\)")
LINE = re.compile(r"metal frame summary.*? frame_ms=([\d.]+) gpu_ms=([\d.]+)")
SETTLE, WINDOW = 4.0, 5.1


def turns(lines):
    """By number: the part, its names, the side and the frame lines' (gpu, frame) that lie whole in the turn."""
    out, now, began = {}, None, 0.0
    for line in lines:
        line = re.sub(r"\x1b\[[0-9;]*m", "", line)
        s = STAMP.search(line)
        if not s:
            continue
        at = datetime.datetime.fromisoformat(s[1]).timestamp()
        if m := TURN.search(line):
            now, began = int(m[1]), at
            out[now] = (int(m[2]), m[4], m[3], [])
        elif now is not None and (m := LINE.search(line)) and at - WINDOW >= began + SETTLE:
            out[now][3].append((float(m[2]), float(m[1])))
    return out


def blocks(found):
    """By part: its names and each whole block's differences (gpu, frame)."""
    parts = {}
    for first in range(0, max(found, default=-1) + 1, 4):
        four = [found.get(first + i) for i in range(4)]
        if None in four or not all(t[3] for t in four) or "".join(t[2] for t in four) != "ABBA":
            continue
        mean = [[st.mean(v[k] for v in t[3]) for t in four] for k in (0, 1)]
        # Another place altogether by the block's end: the scene's change, not the setting's.
        if max(mean[0]) > 1.5 * min(mean[0]):
            continue
        parts.setdefault((four[0][0], four[0][1]), []).append(tuple((m[1] + m[2] - m[0] - m[3]) / 2 for m in mean))
    return parts


def interval(d):
    r = random.Random(1)
    means = sorted(st.mean(r.choices(d, k=len(d))) for _ in range(4000))
    return means[100], means[-101]


def main(path):
    with open(path, errors="replace") as f:
        parts = blocks(turns(f))
    if not parts:
        print("no whole block of a trial in this log (WINMAC_TITLE_TRIAL with WINMAC_TITLE_SET)")
        return 1
    print("B (on) less A, ms a frame, with the 95 % interval")
    for (_, names), d in sorted(parts.items()):
        cells = []
        for k, what in ((0, "GPU"), (1, "frame")):
            v = [x[k] for x in d]
            cells.append(f"{what} {st.mean(v):+.2f}" + (" ({:+.2f} to {:+.2f})".format(*interval(v)) if len(d) >= 6 else ""))
        print(f"  {names}: {', '.join(cells)}; {len(d)} blocks" + ("" if len(d) >= 6 else ", too few to tell"))
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1]))
