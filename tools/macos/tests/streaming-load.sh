#!/bin/bash
# streaming-load.py on made-up sessions: the second streams more and is 3 ms quicker at like loads, though not on average.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"; dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
python3 - "$dir" <<'P'
import random, sys
random.seed(2)
def log(name, most, gain, committed, pages):
    with open(f"{sys.argv[1]}/{name}.log", "w") as f, open(f"{sys.argv[1]}/{name}.sys", "w") as g:
        for w in range(36 * 12):
            t = w * 5; stamp = f"2026-12-23T{t // 3600:02}:{t // 60 % 60:02}:{t % 60:02}.000000Z"; rate = random.uniform(5, most)
            f.write(f"{stamp} INFO x: dstorage: last 5.0 s requests=9 mb_per_s={rate:.1f} busy_workers=0\n")
            f.write(f"{stamp} INFO x: streamed memory per frame (a): now in use 1700.0 MB by its count, 2600.0 MB by the title's; 40 empty, {committed} MB in all; b\n")
            f.write(f"{stamp} INFO x: metal frame summary frame={w * 150} frame_ms={34 + rate / 20 - gain + random.gauss(0, .5):.2f} gpu_ms=32.0\n")
            for s in range(t, t + 5):
                g.write(f"-- {s // 3600:02}:{s // 60 % 60:02}:{s % 60:02} free=1 decompressed={7000000 if s % 97 == 0 else int(rate * pages)} compressed=1\n")
log("before", 250, 0, 2700, 2)
log("after", 280, 3, 2100, 1)
P
said="$(python3 "$here/streaming-load.py" "$dir/before.log" "$dir/after.log")"
grep -qE '^  frame ms +-(2\.[89]|3\.[0-3]) .* -3\.[0-9] to -2\.[0-9]$' <<<"$said" || { echo "$said"; exit 1; }
grep -qE '^  committed MB +-600\.0 ' <<<"$said"; grep -qE '^  in use MB +\+0\.0 ' <<<"$said"; grep -qE '^  GPU ms +\+0\.0 ' <<<"$said"
grep -qE '^  decompressed/s +-[0-9]+\.' <<<"$said"
[ "$(python3 "$here/streaming-load.py" "$dir/after.log" | grep -c ' to \| and more')" = 6 ]
echo "streaming-load: ok"
