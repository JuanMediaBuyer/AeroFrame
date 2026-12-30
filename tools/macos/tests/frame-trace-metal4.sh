#!/bin/bash
# A frame through the real bridge on Metal 4, under Apple's recorder, with a pipeline archive in the cache: the archive is
# left alone and the frame is written. One archive opened, and the session says at once that it cannot be recorded.
# No title. Needs macOS 27 for the replay (gpudebug), 26 and a GPU for the rest.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 26 ] && [ "$(uname -m)" = arm64 ] || { echo "frame-trace-metal4: skipped (macOS 26, Apple silicon)"; exit 0; }
dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT
sh "$root/tools/macos/metal-bridge.sh" "$dir/b" "${WINDOWS_CC:-$(command -v x86_64-w64-mingw32-gcc)}" >/dev/null
abi="$(sed -n 's/^#define ABI //p' "$root/tools/macos/metal-bridge.sh")"
{ echo "#define ABI $abi"; cat <<'M'; } > "$dir/play.m"
#import <Metal/Metal.h>
#include <dlfcn.h>
#include <stdatomic.h>
typedef uint64_t u64;
struct init_args { u64 abi, ok, completion, errors, gpu_ns, max_buffer, working_set, unified, max_samplers, flags, host_flags; char name[64]; char err[128]; char cache[512]; };
struct submit_args { u64 stream, words, ok, serial, bad; };
struct wait_args { u64 serial, timeout_ms, done; };
struct new_buffer_args { u64 len, ok, handle, gpu, cpu; };
int main(int c, char **v) { @autoreleasepool {
    void *lib = dlopen(v[1], RTLD_NOW); if (!lib) { puts(dlerror()); return 3; }
    uint32_t (**call)(void *) = dlsym(lib, "__wine_unix_call_funcs");
    static _Atomic u64 done, errors, ns; static struct init_args a;
    a.abi = ABI; a.completion = (u64)&done; a.errors = (u64)&errors; a.gpu_ns = (u64)&ns;
    if (call[0](&a) || !a.ok) { puts(a.err); return 4; }
    if (getenv("OPEN_ONE")) [MTLCreateSystemDefaultDevice() newArchiveWithURL:[NSURL fileURLWithPath:@"/nowhere"] error:nil];
    struct new_buffer_args b = { .len = 1 << 16 }; if (call[16](&b) || !b.ok) return 5;
    for (int i = 0; i < 8; i++) {
        u64 s[] = { 25 | 8 << 16, 0, b.handle, 0, 1024, 0, 7, 0 };   // K_CLEAR_UAV
        struct submit_args t = { .stream = (u64)s, .words = 8 }; if (call[7](&t) || !t.ok) return 6;
        struct wait_args w = { t.serial, 10000, 0 }; call[8](&w);
    }
    printf("errors %llu\n", atomic_load(&errors));
    return atomic_load(&errors) != 0;
} }
M
/usr/bin/clang -arch arm64 -mmacosx-version-min=26.0 -O1 -fobjc-arc -framework Metal -framework Foundation "$dir/play.m" -o "$dir/play"
play() { # <folder> [VAR=value ...]
    mkdir "$dir/$1"; local to="$dir/$1"; shift
    env WINMAC_METAL4_CMD=1 WINMAC_METAL_MTL4_COMPILER=1 WINMAC_METAL_CACHE="$dir/cache" WINMAC_METAL_TRACE="$to" "$@" "$dir/play" "$dir/b/arm64-unix/winmac_metal.dylib" > "$to.log" 2>&1
}
[ "$(df -g "$dir" | awk 'NR == 2 {print $4}')" -ge 8 ] || { echo "frame-trace-metal4: skipped (under 8 GB free)"; exit 0; }
play first MTL_CAPTURE_ENABLED=0
cache="$(ls -d "$dir"/cache/metal-cache-m4-*)"
for n in "$cache"/pipelines-{01,c-01}.metallib; do echo 'an archive' > "$n"; done
play frame MTL_CAPTURE_ENABLED=1 WINMAC_METAL_TRACE_SUBMITS=2,3 || { cat "$dir/frame.log"; exit 1; }
grep -q 'Metal 4 command path active' "$dir/frame.log"
grep -q 'trace 1 written' "$dir/frame.log" || { cat "$dir/frame.log"; exit 1; }
for n in "$cache"/pipelines-{01,c-01}.metallib; do [ "$(cat "$n")" = 'an archive' ]; done
play unable MTL_CAPTURE_ENABLED=1 OPEN_ONE=1
grep -q 'UNABLE, this session cannot be recorded: .*newArchiveWithURL' "$dir/unable.log"
[ -s "$dir/unable/unable" ]; [ -z "$(find "$dir/unable" -name '*.gputrace')" ]
play able MTL_CAPTURE_ENABLED=1
if grep -q UNABLE "$dir/able.log" || [ -e "$dir/able/unable" ] || [ -n "$(ls "$dir/able")" ]; then cat "$dir/able.log"; exit 1; fi
if [ -x /usr/bin/gpudebug ]; then
    n="$(perl -e 'alarm 60; exec @ARGV' /usr/bin/gpudebug -t "$dir/frame/frame-2.gputrace" --oneshot -q -c 'go /commands' -c 'list --all' | grep -c '^cb[0-9]')"
    [ "$n" -ge 3 ] || { echo "the frame holds $n command buffers of 3" >&2; exit 1; }
fi
echo "frame-trace-metal4: ok"
