#!/bin/sh
# The translated 64-bit image `umax` on this Mac's GPU (run.m). `run.sh [runs of each]`; about a minute.
set -eu
cd "$(dirname "$0")/../../.."
: "${MSC_LIB:=$PWD/target/wine-cx/lib/external/D3DMetal.framework/Versions/A/Resources/libmetalirconverter.dylib}"
export MSC_LIB
out=${ATOMICS64_OUT:-$(mktemp -d)}
[ -f "$out/facts.txt" ] || ATOMICS64_OUT="$out" cargo test -q -p winmac-shader --lib write_umax_programs -- --ignored
xcrun clang -arch x86_64 -fobjc-arc -O2 -w -framework Metal -framework Foundation tools/metal/atomics64/run.m -o "$out/run"
"$out/run" "$out" "${1:-11}"
