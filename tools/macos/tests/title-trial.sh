#!/bin/bash
# title-trial.py finds each part's cost in a made-up session whose load drifts, and leaves out what it must.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"; work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-trial.XXXXXX")"; trap 'rm -rf "$work"' EXIT
python3 - "$work/log" <<'P'
import datetime, random, sys
r = random.Random(2); t0 = datetime.datetime(2026, 12, 24, 12); out = open(sys.argv[1], "w")
stamp = lambda s: (t0 + datetime.timedelta(seconds=s)).isoformat(timespec="microseconds") + "Z"
cost, names = [1.5, 0.0], ["water_quality+water_reflection_ssr", "decal_quality"]
events = [(300 + 20 * n, "turn", n) for n in range(80)] + [(5 * n + 0.3, "line", 0) for n in range(380)]
part = side = None
for at, kind, n in sorted(events):
    if kind == "turn":
        part, side, began = n // 4 % 2, n % 4 in (1, 2), at
        print(f"{stamp(at)}  INFO winmac_hle::title_fields: title trial: turn {n} part {part} side {'AB'[side]} ({names[part]})", file=out)
    else:
        gpu = 28 + at / 400 + r.gauss(0, 0.2) + (cost[part] if side else 0)
        # A line whose window began before the turn did: a wrong one, which must not count.
        if part is not None and at - began < 8: gpu += 9
        print(f"{stamp(at)}  INFO winmac_gpu::metal: metal frame summary frame={n} fps=30.0 frame_ms={gpu + 4:.1f} gpu_ms={gpu:.1f} upload_ms=0.1", file=out)
P
python3 "$here/title-trial.py" "$work/log" > "$work/out"
python3 - "$work/out" <<'P'
import re, sys
t = open(sys.argv[1]).read()
got = {m[1]: (float(m[2]), float(m[3]), float(m[4]), int(m[5])) for m in re.finditer(r"  (\S+): GPU ([+-][\d.]+) \(([+-][\d.]+) to ([+-][\d.]+)\).*; (\d+) blocks", t)}
w, d = got["water_quality+water_reflection_ssr"], got["decal_quality"]
assert w[3] == d[3] == 10 and abs(w[0] - 1.5) < 0.2 and w[1] > 1.2 and abs(d[0]) < 0.2 and d[1] < 0 < d[2], t
P
grep -v "title trial" "$work/log" > "$work/none"; if python3 "$here/title-trial.py" "$work/none" > "$work/out"; then exit 1; fi
grep -q "no whole block" "$work/out"
echo "title-trial: ok"
