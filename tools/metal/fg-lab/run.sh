#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Made pictures against the true ones, in quality, GPU time and memory: MetalFX and AMD Redstone at the title's sizes. No title files, no Wine.
#   WINMAC_REDSTONE_ROOT=<folder> tools/metal/fg-lab/run.sh <picture folder> [render width] [render height] [scene]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bridge="$here/../bridge"
out="${1:?usage: run.sh <picture folder> [render width] [render height] [scene]}"
mkdir -p "$out/drawn"
/usr/bin/clang++ -arch arm64 -std=c++20 -mmacosx-version-min=26.0 -O2 -fobjc-arc -Wall -Wno-unused-function -I"$bridge" -I"$here" \
    -x objective-c++ "$bridge/redstone-glue.h" "$here/lab.mm" -framework Metal -framework MetalFX -framework IOSurface -framework Foundation -framework CoreGraphics -framework ImageIO -o "$out/lab"
exec "$out/lab" "$out/drawn" "$out" "${2:-882}" "${3:-496}" ${4:+"$4"}
