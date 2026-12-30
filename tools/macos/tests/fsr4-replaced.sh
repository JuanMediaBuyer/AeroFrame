#!/bin/bash
# FSR 4 is not replaced unseen: a frame MetalFX upscales in its place is told in the log and, for a second, on the
# frame-rate counter. The bridge's own functions, taken from its sources; and every place that encodes MetalFX temporal says so.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"; bridge="$root/tools/macos/metal-bridge.sh"; parts="$root/tools/metal/bridge"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-fsr4.XXXXXX")"; trap 'rm -rf "$work"' EXIT
python3 -I - "$bridge" "$parts/layer-hud.h" "$work/taken.h" <<'P'
import re, sys
bridge, hud = open(sys.argv[1]).read(), open(sys.argv[2]).read()
def cut(s, a, b): i = s.index(a); return s[i:s.index(b, i) + len(b)]
out = [cut(bridge, "static _Atomic int fsr4_failed;", "return wanted;\n}\n"), "static _Atomic u64 fsr4_replaced_at;\n",
       cut(bridge, "static void fsr4_note_replaced(void)\n{", "\n}\n"), cut(hud, "struct fps_hud_uniform {", "};\n"),
       cut(hud, "static const char *hud_thermal_name(int level)", "\n// The counter of a real frame.").rsplit("\n", 1)[0] + "\n",
       cut(hud, "static uint8_t hud_char_code(char ch)", "\n}\n"), cut(hud, "static u64 fg_shown_ts[64];", "static unsigned fg_shown_head;\n"),
       cut(hud, "static void fill_fps_hud(", "\n}\n")]
open(sys.argv[3], "w").write("\n".join(out))
P
cat > "$work/t.m" <<'M'
#import <Foundation/Foundation.h>
#include <mach/mach.h>
#include <notify.h>
#include <stdatomic.h>
typedef uint64_t u64;
#define WINMAC_HAVE_FSR4 1
static u64 clock_ns = 5000000000ull;
static u64 now_ns(void) { return clock_ns; }
static _Atomic u64 hud_pipes_left, hud_pipes_done;
static BOOL by_redstone;
static BOOL fg_by_redstone(void) { return by_redstone; }
#include "taken.h"
static int told(void)
{
    struct fps_hud_uniform h;
    for (int i = 0; i < 20; i++) { clock_ns += 40000000ull; fill_fps_hud(&h, 0); }
    // The digits as letters: "FSR off" and nothing else of it is on the first row.
    const char *want = "FSR off"; uint32_t n = (uint32_t)strlen(want);
    for (uint32_t at = 0; at + n <= h.count0; at++) { uint32_t k = 0; while (k < n && (h.chars[at + k] & 0x3f) == hud_char_code(want[k])) k++; if (k == n) return 1; }
    return 0;
}
int main(void)
{
    if (told()) return 1;
    fsr4_note_replaced();
    if (!told()) return 2;       // 0.8 s after it
    if (told()) return 3;        // 1.6 s
    for (int i = 0; i < 100; i++) fsr4_note_replaced();
    return told() ? 0 : 4;
}
M
clang -fobjc-arc -framework Foundation -Wno-unused -I"$work" "$work/t.m" -o "$work/t"
WINMAC_FSR4=1 "$work/t" 2> "$work/said" || { echo "with FSR 4 asked for: $?" >&2; exit 1; }
[ "$(grep -c 'FSR 4 replaced by MetalFX temporal' "$work/said")" = 2 ]; grep -q ': 60 frames so far, 0 with FSR 4' "$work/said"
code=0; "$work/t" 2> "$work/said" || code=$?; [ "$code" = 2 ] && ! grep -q 'FSR 4' "$work/said" || { echo "told without FSR 4 asked for ($code)" >&2; exit 1; }
# Every encode of a temporal scaler of MetalFX in the title's stream stands beside the note.
n=0; for f in "$bridge" "$parts"/*.h; do n=$((n + $(grep -c '\[mfx_temporal encodeToCommandBuffer' "$f" || true))); done
[ "$n" = "$(cat "$bridge" "$parts"/*.h | grep -c 'fsr4_note_replaced(); \[mfx_temporal encodeToCommandBuffer')" ]
grep -c '\[ts4 encodeToCommandBuffer' "$parts/mtl4-cmd-submit.h" | grep -qx "$(grep -c '^ *fsr4_note_replaced();$' "$parts/mtl4-cmd-submit.h")"
echo "fsr4-replaced: passed"
