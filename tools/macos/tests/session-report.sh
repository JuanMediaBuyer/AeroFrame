#!/bin/bash
# session-report.py on made-up logs: a session that reaches every goal, one with a freeze, and one that is too short.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"; dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
python3 - "$dir" <<'P'
import sys
def log(name, minutes, frame, gpu, extra=""):
    with open(f"{sys.argv[1]}/{name}.log", "w") as f:
        for w in range(minutes * 12):
            t = w * 5; stamp = f"2026-12-23T{t // 3600:02}:{t // 60 % 60:02}:{t % 60:02}.000000Z"
            f.write(f"\x1b[2m{stamp}\x1b[0m INFO x: metal frame summary \x1b[3mframe\x1b[0m\x1b[2m=\x1b[0m{w * 150} fps=30 frame_ms={frame} gpu_ms={gpu} upload_ms=0.5 gpu_errors=0\n")
            f.write(f"{stamp} INFO x: metal frame times (WINMAC_METAL_FRAME_TIMES), tenths of a ms up to frame {w * 150}: " + " ".join([str(int(frame * 10))] * 150) + "\n")
            f.write("INFO x: metal uploads ahead, a frame: 2.00 passes of 3.00 ms together, 0.10 ended early; 9.0 textures read, 1.0 left to the refresh; submissions waited 0.010 ms for them\n")
        f.write("winmac_metal: memory at periodic: device 10.1 GiB allocated of 11.8 GiB working set; residency set 6.9 GiB\n" + extra)
log("good", 65, 33.3, 30.0)
# A minute at 18 fps in minute 20, and a single five seconds in minute 25; every 15th frame 9 ms longer; the pager's line.
lines = open(f"{sys.argv[1]}/good.log").read().split("\n")
with open(f"{sys.argv[1]}/city.log", "w") as f:
    for line in lines:
        slow = "T00:20:" in line or "T00:25:05" in line
        if "frame summary" in line and slow: line = line.replace("frame_ms=33.3", "frame_ms=55.6")
        if "frame times" in line:
            last = int(line.split("up to frame ")[1].split(":")[0])
            line = line.rsplit(": ", 1)[0] + ": " + " ".join("423" if (last - 149 + i) % 15 == 0 else "333" for i in range(150))
            line += f"\n{line[:27]} INFO p: streamed memory per frame (x): now in use 1900.0 MB by its count, 2700.0 MB by the title's; 40 (1 empty), 2800 MB in all; y"
        f.write(line + "\n")
late = "".join(f"winmac_metal: late command buffer ({k}): committed at {at:.3f} s, done 4050 ms after commit; gpu start +36 end +4050 ms\n" for at in (100.1, 100.2, 900.0) for k in ("submit", "present"))
log("frozen", 65, 41.0, 38.0, late)
log("short", 3, 33.3, 30.0)
# Frame generation on from the menu for ten of the minutes, at 15 rendered frames: left out.
lines = open(f"{sys.argv[1]}/good.log").read().split("\n")
with open(f"{sys.argv[1]}/menu.log", "w") as f:
    for line in lines:
        at = line.split("frame summary")[0]
        if "T00:10:00" in at: f.write(line + "\nwinmac_metal: MetalFX frame interpolation on\n"); continue
        if "T00:20:00" in at: f.write(line + "\nwinmac_metal: MetalFX frame interpolation off\n"); continue
        inside = any(f"T00:{m}:" in line for m in range(10, 20))
        f.write((line.replace(" 333", " 666") if inside and "frame times" in line else line) + "\n")
P
printf '== 01:00:00 swap_used=2048.00M x thermal=0\n== 01:00:01 swap_used=1024.00M x thermal=0\n' > "$dir/good.sys"
good="$(python3 "$here/session-report.py" "$dir/good.log")"; frozen="$(python3 "$here/session-report.py" "$dir/frozen.log")"
[ "$(grep -c '^  reached' <<<"$good")" = 8 ] && ! grep -q NOT <<<"$good"
grep -q '9.0 textures read ahead, 1.0 left' <<<"$good"; grep -q 'swap at most 2.0 GiB, 1.0 at the end' <<<"$good"
grep -q 'NOT .*24.4 fps' <<<"$frozen"; grep -q 'NOT .*GPU stood still 2 times' <<<"$frozen"
grep -q 'too few' <<<"$(python3 "$here/session-report.py" "$dir/short.log")"
city="$(python3 "$here/session-report.py" "$dir/city.log")"
grep -q 'NOT .*13 of 372 times 5 s, longest 60 s' <<<"$city"; grep -q 'slowest five seconds: 18.0 fps at minute 20.0' <<<"$city"
grep -q 'one in 15): +8.4 ms' <<<"$city"; grep -q '1900 MB in use, 2800 MB committed' <<<"$city"
menu="$(python3 "$here/session-report.py" "$dir/menu.log")"
grep -q 'without 600 s with frame generation on' <<<"$menu"; grep -q 'reached .*30.0 fps' <<<"$menu"
# A crowd's profile of 20 s at a third of the rate: left out of the rate, which without its line falls.
python3 - "$dir" <<'P'
import sys
with open(f"{sys.argv[1]}/crowd.log", "w") as f, open(f"{sys.argv[1]}/unsaid.log", "w") as g:
    for line in open(f"{sys.argv[1]}/good.log"):
        slow = any(f"T00:40:{s:02}" in line for s in range(5, 26, 5))
        if slow and "frame summary" in line: line = line.replace("frame_ms=33.3", "frame_ms=99.9")
        f.write(line); g.write(line)
        if "T00:40:00" in line and "frame times" in line:
            f.write("winmac_metal: a heavy scene (71000 dispatches a second): the profile starts again for 20 s\n")
P
grep -q 'slowest five seconds: 30.0 fps' <<<"$(python3 "$here/session-report.py" "$dir/crowd.log" 300 1e9)"
grep -q 'slowest five seconds: 10.0 fps' <<<"$(python3 "$here/session-report.py" "$dir/unsaid.log" 300 1e9)"
{ echo "winmac_metal: first FSR 4 frame encoded 768x432 -> 1280x720 (in line on the Metal 4 queue)"; cat "$dir/good.log"; } > "$dir/fsr.log"
[ "$(python3 "$here/session-report.py" "$dir/fsr.log" | grep upscaler)" = "  upscaler: FSR 4 768x432 -> 1280x720" ]
echo "winmac_metal: FSR 4 replaced by MetalFX temporal: 60 frames so far, 900 with FSR 4 (off after a GPU error)" >> "$dir/fsr.log"
python3 "$here/session-report.py" "$dir/fsr.log" | grep -q 'MetalFX in its place in 60 frames or more'
{ cat "$dir/good.log"; for n in 1 2 1 2; do echo "2026-01-01T01:00:00.000000Z  INFO winmac_hle::modules::audio::steady: spatial audio stream opened streams=9 open=$n"; done; } > "$dir/sound.log"
python3 "$here/session-report.py" "$dir/sound.log" | grep -q 'sound streams opened in the whole session: 4, at most 2 at once$'
echo "session-report: ok"
