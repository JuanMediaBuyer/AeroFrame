#!/bin/bash
# trace-swap.py and trace-ab.py on a small made-up trace, and record-frame.sh's refusals: no title, no GPU.
set -eu
# `! command` does not end a script under -e.
refuses() { if "$@"; then echo "should have failed: $*" >&2; exit 1; fi; }
root="$(cd "$(dirname "$0")/../../.." && pwd)"
dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
python3 - "$dir" <<'P'
import os, struct, sys, zlib
d = sys.argv[1]
lib = lambda name, fill: b'MTLB' + b'NAME\x05\x00' + name + b'\0' + fill * 200
os.mkdir(f'{d}/a.gputrace')
libs, store, index = [lib(b'main', b'x'), lib(b'other', b'y')], b'', b'xdic' + b'\0' * 12
for l in libs:
    z = zlib.compress(l)
    index += struct.pack('<IIQQ', len(l), len(z), len(store), 1)
    store += z
open(f'{d}/a.gputrace/index', 'wb').write(index + b'names' + b'\0' * 27)
open(f'{d}/a.gputrace/store0', 'wb').write(store)
open(f'{d}/new.metallib', 'wb').write(lib(b'main', b'z' * 3))
open(f'{d}/wrong.metallib', 'wb').write(lib(b'nain', b'z'))
P
swap="$root/tools/metal/trace-swap.py"
[ "$(python3 "$swap" list "$dir/a.gputrace" 2>/dev/null | wc -l | tr -d ' ')" = 2 ]
old="$(python3 "$swap" list "$dir/a.gputrace" --functions 2>/dev/null | awk '/main/ {print $1}')"
before="$(cat "$dir/a.gputrace/"* | shasum)"
python3 "$swap" swap "$dir/a.gputrace" "$dir/b.gputrace" "$old=$dir/new.metallib" >/dev/null
[ "$(cat "$dir/a.gputrace/"* | shasum)" = "$before" ]
python3 "$swap" extract "$dir/b.gputrace" "$dir/out" >/dev/null
cmp "$dir/new.metallib" "$dir/out/$(shasum -a 256 "$dir/new.metallib" | cut -d' ' -f1).metallib"
[ "$(find "$dir/out" -name '*.metallib' | wc -l | tr -d ' ')" = 2 ]
refuses python3 "$swap" swap "$dir/a.gputrace" "$dir/c.gputrace" "$old=$dir/wrong.metallib" >/dev/null 2>&1
[ ! -e "$dir/c.gputrace" ]
refuses python3 "$swap" swap "$dir/a.gputrace" "$dir/b.gputrace" "$old=$dir/new.metallib" >/dev/null 2>&1
# A key is the bridge's: SHA-256 of {mode, dual, family, flags, 0} and the container.
mkdir "$dir/dxil"; printf 'container' > "$dir/dxil/0123456789abcdef.dxil"; echo '0123456789abcdef CS_Name' > "$dir/names"
python3 "$root/tools/macos/trace-ab.py" keys "$dir/dxil" "$dir/names" "$dir/keys"
want="$(python3 -c "import hashlib,struct; print(hashlib.sha256(struct.pack('<5I',0,0,1010,0x696,0)+b'container').hexdigest()[:16])")"
grep -qx "$want CS_Name" "$dir/keys"
# A row of gpudebug's ends with its last value: a render pass has no compute time.
python3 - "$root/tools/macos/trace-ab.py" <<'P'
import importlib.util, sys
spec = importlib.util.spec_from_file_location('trace_ab', sys.argv[1])
t = importlib.util.module_from_spec(spec); spec.loader.exec_module(t)
ms = lambda x: {'type': 'string', 'value': x}
rows = t.listed([{'name': 're1', 'values': [ms('"a"'), {'value': 3.0}, ms('0.5000 ms'), ms('1.2500 ms')]},
                 {'name': 'ce2', 'values': [ms('"b"'), {'value': 9.0}, None, None, ms('2.0000 ms')]}])
assert [[t.number(x) for x in v[2:5]] for _, v in rows] == [[0.5, 1.25, 0.0], [0.0, 0.0, 2.0]], rows

# `check` with a made-up replay: whole, other bytes the second time, another list of encoders, nothing recorded.
import contextlib, io, types
real, real_measure = t.Replay, t.measure
def tried(held, encoders, buffers=1):
    held, encoders, asked = iter(held), iter(encoders), []
    class Fake:
        def __init__(self, trace): pass
        def __enter__(self): return self
        def __exit__(self, *_): pass
        def table(self, path):
            asked.append(path)
            return {'/commands': [('cb0', [])] * buffers, '/resources': [('textures', []), ('buffers', [])],
                    '/resources/textures': [('tex0', ['"a"', '64x64 r8']), ('tex1', ['"b"', '864x486 rgba16']), ('tex2', ['"c"', '64x64 r8'])],
                    '/resources/buffers': [('buf0', ['"w"', '64.0 KiB'])]}[path]
    t.Replay = Fake
    t.fetched = lambda r, paths: (asked.append(paths), next(held))[1]
    now = {}
    def measure(r, state, order):
        now['n'] = now.get('n', 0) + 1
        if now['n'] % 2: now['e'] = next(encoders)
        return {'total': 1.0, 'encoders': [(n, 'x', 0, [1.0, 0, 0]) for n in now['e']]}
    t.measure = measure
    with contextlib.redirect_stdout(io.StringIO()) as out:
        code = t.check(types.SimpleNamespace(trace='x', sample=3, limit=60))
    return code, out.getvalue(), asked
code, out, asked = tried([{'p f': b'1'}] * 2, [['a', 'b']] * 2)
assert code == 0 and 'WHOLE: it' in out and '/resources/heaps' not in asked, out
assert ['/resources/textures/tex1', '/resources/textures/tex0', '/resources/buffers/buf0'] in asked, asked
assert tried([{'p f': b'1'}, {'p f': b'2'}], [['a']] * 2)[0] == 1
code, out, _ = tried([{'p f': b'1', 'q f': b'1', 'r f': b'1'}, {'p f': b'1', 'q f': b'2', 'r f': b'1'}], [['a']] * 2)
assert code == 0 and '1 of 3 resources hold other bytes' in out and ': q' in out, out
assert tried([{'p f': b'1'}] * 2, [['a', 'b'], ['a']])[0] == 1
assert tried([{'p f': b'1'}] * 2, [['a', 'b'], ['b', 'a']])[0] == 0  # in the order of cost: two alike change places
assert tried([{}, {}], [['a']] * 2)[0] == 1
assert tried([{}], [], buffers=0)[0] == 1

# A frame too large for gpudebug to name its shaders: the passes of the timeline, an empty one (as long as the frame) as none.
class Large:
    text = lambda self, *c: 'GPU time   10.00 ms'
    profile = lambda self, *c: []
    def table(self, path):
        assert path == '/performance/timeline/encoders', path
        return [(n, [f'"{l}"', '1 ms', '2 ms', took, None]) for n, l, took in
                [('asc1', 'ComputeCommandEncoder 1', '2.50 ms'), ('asc2', 'RenderCommandEncoder 1', '500 µs'), ('asc3', 'RenderCommandEncoder 2', '10.00 ms')]]
Large.timeline = lambda self: real.timeline(self)
s = real_measure(Large(), 'high', 'serial')
assert s['total'] == 10.0 and s['shaders'] == [] and [e[3] for e in s['encoders']] == [[0.0, 0.0, 2.5], [0.0, 0.5, 0.0], [0.0, 0.0, 0.0]], s
P
# `mend`: a descriptor of a texture made within the frame names one of the same kind from before it; nothing else changes.
python3 - "$dir" <<'P'
import os, struct, sys
d = sys.argv[1] + '/m.gputrace'; os.mkdir(d)
def record(kind, a, b): return struct.pack('<II', 40 + 8 + len(b), kind) + bytes(32) + struct.pack('<Q', a) + b
q = lambda x: struct.pack('<Q', x)
tex = lambda t, i, what: record(0xffffd80d, t, q(i)) + record(0xffffd809, t, what + b'\0')
name = b'MTLBuffer-7-0\0\0\0'
before = tex(1, 0x11, b'2D 64') + tex(2, 0x12, b'2D 32') + record(0xffffd80c, 9, q(1 << 40)) + record(0xffffd811, 9, q(48 << 20)) + record(0xffffd803, 0, name + q(9))
within = tex(3, 0x21, b'2D 32') + tex(4, 0x22, b'3D 8') + tex(5, 0x11, b'2D 64')
open(d + '/device-resources-0x1', 'wb').write(bytes(8) + before)
for n in ('unsorted-capture', 'capture'): open(f'{d}/{n}', 'wb').write(bytes(8) + within)
heap = [0x21, 0x21, 0, 5, 0x11, 0, 6, 0x22, 0, 7, 0x21, 0x21]
open(d + '/MTLBuffer-7-0', 'wb').write(struct.pack('<12Q', *heap)); open(d + '/MTLBuffer-8-0', 'wb').write(struct.pack('<12Q', *heap))
P
before="$(cat "$dir/m.gputrace/"* | shasum)"
python3 "$root/tools/macos/trace-ab.py" mend "$dir/m.gputrace" "$dir/n.gputrace" | grep -qx '2 textures made within the frame; 2 descriptors of them now name one of the same kind; 1 have none'
[ "$(cat "$dir/m.gputrace/"* | shasum)" = "$before" ]
[ "$(diff -rq "$dir/m.gputrace" "$dir/n.gputrace" | grep -c differ)" = 1 ]
python3 -c "import struct,sys; assert struct.unpack('<12Q', open(sys.argv[1], 'rb').read()) == (0x21, 0x12, 0, 5, 0x11, 0, 6, 0x22, 0, 7, 0x12, 0x21)" "$dir/n.gputrace/MTLBuffer-7-0"
refuses python3 "$root/tools/macos/trace-ab.py" mend "$dir/m.gputrace" "$dir/n.gputrace" 2>/dev/null
# Archives in a compile's options end the process under the recorder: only mtl4_task_options, which asks, puts them there.
[ "$(cat "$root/tools/macos/metal-bridge.sh" "$root"/tools/metal/bridge/*.h | grep -c 'lookupArchives = ')" = 1 ]
grep -B3 'lookupArchives = ' "$root/tools/metal/bridge/mtl4-pipeline.h" | grep -q 'if (recorder_on() ||'
# One archive opened and the recorder refuses every later capture (frame-trace-metal4.sh runs it): the list is empty under it.
[ "$(cat "$root/tools/macos/metal-bridge.sh" "$root"/tools/metal/bridge/*.h | grep -c 'device newArchiveWithURL:\[')" = 1 ]
grep -q 'dir_names = recorder_on() ? @\[\] : ' "$root/tools/metal/bridge/mtl4-pipeline.h"
# evaluate.sh starts nothing after a failed preparation, or where FSR 4 would be left out.
mkdir -p "$dir/b/tools/macos/profiles" "$dir/b/bench-data/save" "$dir/b/target" "$dir/b/tools/metal/power-sample"
cp "$root"/tools/macos/{evaluate,sys-sample,mac-profile,m5-air}.sh "$dir/b/tools/macos/"
echo WINMAC_FSR4=1 > "$dir/b/tools/macos/profiles/m5-air-16gb.txt"; : > "$dir/title.exe"
printf '#!/bin/bash\n[ "$WINMAC_PREWARM" = only ] || exit 9\necho "$SAYS"; exit "$ENDS"\n' > "$dir/b/tools/macos/repro-native.sh"
printf '#!/bin/bash\ntouch "%s"\n' "$dir/started" > "$dir/b/tools/macos/play-logged.sh"; chmod +x "$dir"/b/tools/macos/*.sh
evaluate() { SIDES=0 PROFILE_AFTER=0 WINMAC_BENCH_DATA="$dir/data" WINMAC_GAME_EXE="$dir/title.exe" "$dir/b/tools/macos/evaluate.sh" >/dev/null 2>&1; }
SAYS=crash ENDS=139 refuses evaluate; [ ! -e "$dir/started" ]
SAYS='the bridge is older than its source; MetalFX temporal upscales' ENDS=0 refuses evaluate; [ ! -e "$dir/started" ]
if [ "$(df -g "$dir" | awk 'NR == 2 {print $4}')" -ge 10 ]; then SAYS=fine ENDS=0 evaluate || true; [ -e "$dir/started" ]; fi
# record-frame.sh takes the frame once three summaries in a row had the GPU busy.
sed -n '/^busy() {/,/^}/p' "$root/tools/macos/record-frame.sh" > "$dir/busy.sh"; . "$dir/busy.sh"
says() { for ms in "$@"; do echo "INFO metal frame summary frame=1 fps=25.0 frame_ms=40.0 gpu_ms=$ms upload_ms=1.0"; done > "$dir/log"; }
says 20.0 34.2 38.9 41.0; busy "$dir/log"
says 38.0 39.1 40.2 33.9; refuses busy "$dir/log"
says 38.0 39.0; refuses busy "$dir/log"
# And not while pipelines are still being compiled.
sed -n '/^settled() {/,/^}/p' "$root/tools/macos/record-frame.sh" > "$dir/settled.sh"; . "$dir/settled.sh"
made() { for n in "$@"; do printf '\033[2mINFO\033[0m metal frame summary frame=1 gpu_ms=38.0 pipelines=[1410, 668, %s, 310] gpu_errors=0\n' "$n"; done > "$dir/log"; }
made 100 2863 2863 2870; settled "$dir/log"
made 2208 2500 2787; refuses settled "$dir/log"
made 2863 2863; refuses settled "$dir/log"
# It closes the title once the disk is nearly full: the recorder's memory goes to swap for as long as the title runs.
sed -n '/^close() {/,/^}/p; /^guard() {/,/^}/p' "$root/tools/macos/record-frame.sh" > "$dir/guard.sh"
mkdir -p "$dir/w/target/wine-cx/bin"; printf '#!/bin/bash\necho "$WINEPREFIX $*" >> "%s"\n' "$dir/closed" > "$dir/w/target/wine-cx/bin/wineserver"; chmod +x "$dir/w/target/wine-cx/bin/wineserver"
( root="$dir/w"; WINEPREFIX="$dir/p"; . "$dir/guard.sh"; sleep() { :; }; n=0
  df() { n="$(cat "$dir/n" 2>/dev/null || echo 9)"; echo $((n - 1)) > "$dir/n"; printf 'x\n/d 1 1 %s\n' "$n"; }; guard ) > "$dir/said"
[ "$(cat "$dir/closed")" = "$dir/p -k" ]; [ "$(cat "$dir/n")" = 2 ]; grep -q 'under 4 GB' "$dir/said"
# record-frame.sh: whole minutes, and nothing inside the checkout.
refuses "$root/tools/macos/record-frame.sh" x 2>/dev/null
WINMAC_FRAMES="$root/target/frames" refuses "$root/tools/macos/record-frame.sh" 2>/dev/null
echo "frame-trace: ok"
