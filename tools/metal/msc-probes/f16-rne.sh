#!/bin/bash
# Compare actual translated DXIL on the Apple GPU. Set MSC_LIB or WINE.
set -eu
cd "$(dirname "$0")/../../.."
res="$(dirname "${WINE:-/nonexistent/bin/wine}")/../lib/external/D3DMetal.framework/Versions/A/Resources"
export MSC_LIB="${MSC_LIB:-$res/libmetalirconverter.dylib}"
test -r "$MSC_LIB" || { echo "Set MSC_LIB to libmetalirconverter.dylib" >&2; exit 1; }
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
WINMAC_F16_HOST=0 WINMAC_F16_TEST_DIR="$out" cargo test --release --locked -p winmac-shader --lib -- native_rne_flags_hashes_and_modes halves_of_the_gpus_own_are_shorter
xcrun clang -arch x86_64 -fobjc-arc -O2 -framework Metal -framework Foundation \
    tools/metal/msc-probes/f16_rne.m -o "$out/probe"
cd "$out"
./probe rne rne-integer.dxil rne-native.dxil
./probe arithmetic arithmetic-integer.dxil arithmetic-native.dxil
# The shorter roundings (WINMAC_F16_LEAN) give the same bits, and all three switches what native arithmetic gives.
./probe rne rne-integer.dxil rne-lean.dxil
./probe arithmetic arithmetic-integer.dxil arithmetic-lean.dxil
./probe arithmetic arithmetic-alu.dxil arithmetic-all.dxil
# Native arithmetic (WINMAC_NATIVE_F16) rounds a packed multiply-add once, where the f32 path rounds twice: about 1
# result in 48,000 differs by its last bit.
./probe survey arithmetic-integer.dxil arithmetic-alu.dxil
for op in packedfma packedmul scalarfma scalaradd; do
    for kind in native lean all; do
        echo "96 x $op, integer against $kind:"
        ./probe survey "chain-$op-integer.dxil" "chain-$op-$kind.dxil" | grep "GPU time"
    done
done
# WINMAC_FAST_MATH with WINMAC_FAST_FLUSH, on operations with operands they know: the same bits, or this fails.
for what in constants products flushed clamps chain; do
    for kind in "" -half; do
        ./probe survey32 "known-$what$kind-exact.dxil" "known-$what$kind-fast.dxil" > known.txt
        echo "fast math, $what$kind: $(grep "GPU time" known.txt)"
        if grep "results," known.txt | grep -v ", 0 differ"; then cat known.txt; exit 1; fi
    done
done
# WINMAC_SHORT_MINMAX: the same bits too, and the time of 192 of each beside the exact and the relaxed lowering.
for what in ops sources zero positive median time-sat time-max time-med3 time-clamp; do
    ./probe survey32 "short-$what-exact.dxil" "short-$what-short.dxil" > short.txt
    if grep "results," short.txt | grep -v ", 0 differ"; then cat short.txt; exit 1; fi
    echo "short minimum and maximum, $what: the same bits; $(grep "GPU time" short.txt)"
done
# As a run on Metal has them (the GPU's saturate for a median of 0 and 1), and with what puts zeros and denormals right
# left out where nothing can tell (WINMAC_SHADER_CLEAN_PASSES=95): the same bits again.
for what in ops sources zero positive median unseen time-sat time-max time-med3 time-clamp; do
    for kind in metal exact-unseen short-unseen metal-unseen; do
        ./probe survey32 "short-$what-exact.dxil" "short-$what-$kind.dxil" > short.txt
        if grep "results," short.txt | grep -v ", 0 differ"; then cat short.txt; exit 1; fi
        echo "$kind, $what: the same bits; $(grep "GPU time" short.txt)"
    done
done
# WINMAC_SHADER_CLEAN_PASSES=32095, on 80 random programs that store f32s and 80 that store halves: the same bits, but for
# the payload of a NaN, which the console keeps and a conversion of the GPU's does not.
for i in $(seq 0 79); do
    for kind in own32:survey32 own16:survey; do
        ./probe "${kind#*:}" "${kind%:*}-$i-old.dxil" "${kind%:*}-$i-new.dxil" > own.txt
        if grep "results," own.txt | grep -v " 0 zeros or denormals, 0 last bit, 0 more"; then echo "${kind%:*}-$i"; cat own.txt; exit 1; fi
        grep "GPU time" own.txt | sed 's/.*threads: //; s/ ms//g; s/ against//' >> "own-${kind%:*}.txt"
    done
done
for kind in own32 own16; do
    awk -v k=$kind '{a+=$1; b+=$2} END {printf "halves of the GPU'"'"'s own, %d programs (%s): the same bits; %.2f ms against %.2f ms\n", NR, k, a, b}' "own-$kind.txt"
done
