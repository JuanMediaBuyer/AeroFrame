#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# The built bridge from upscale to display in a window, without the title: Off, MetalFX and AMD Redstone in turn (window.mm). It opens a window for some 20 s.
#   tools/metal/fg-lab/window.sh <bridge: .../winmac_metal.so or .dylib> <picture folder> [title's rate, 0: as fast as it goes] [seconds each] [load]
# WAYS=013 which ways in what order, KEEP=1 writes pictures, ARCH=x86_64 runs it under Rosetta. The bridge's own switches are taken from the environment.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
bridge="${1:?usage: window.sh <bridge> <picture folder> [rate] [seconds each] [load]}"
out="${2:?no picture folder}"
arch="${ARCH:-arm64}"
mkdir -p "$out"
{
    sed -n '/^#define ABI /p; /^struct init_args /p; /^struct present_args /p; /^struct submit_args /p; /^struct wait_args /p; /^struct texture_args /p; /^struct panel_args /p' "$root/tools/macos/metal-bridge.sh"
    sed -n '/^struct layer_args /p' "$root/tools/metal/bridge/layer-hud.h"
} > "$out/bridge-args.h"
/usr/bin/clang++ -arch "$arch" -std=c++20 -mmacosx-version-min=26.0 -O2 -fobjc-arc -Wall -Wno-unused-function -I"$here" -I"$out" \
    "$here/window.mm" -framework AppKit -framework QuartzCore -framework IOSurface -framework Metal -framework MetalFX -framework ImageIO -Wl,-export_dynamic -o "$out/window-$arch"
exec "$out/window-$arch" "$bridge" "${3:-26}" "${4:-4}" "${5:-0}" "$out"
