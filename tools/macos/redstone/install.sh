#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Sets up the optional AMD Redstone frame generation (docs/tuning.md, "Frame generation"), once:
#   sh tools/macos/redstone/install.sh
# It downloads one file of AMD's FidelityFX SDK 2.4.0 (37 MB, MIT licence) from AMD's own repository, takes the network's
# model and the programs it needs out of it and deletes it; the file is never run. Khronos' SPIRV-Cross (3 MB of source,
# Apache 2.0), built here in the one version the results were checked with, turns the programs into Metal text.
# What stays is ~/Library/Application Support/WinMac/redstone (33 MB; WINMAC_REDSTONE_ROOT names another folder) and the
# built SPIRV-Cross beside it (4 MB), so that an update of WinMac makes the folder again without a download.
# Every file is held against its SHA-256. Nothing of AMD's or Khronos' is part of this repository.
#   --dll FILE           AMD's file is here already: nothing is downloaded for it, and it is left where it is
#   --spirv-cross FILE   the same for a built SPIRV-Cross (another version is refused by its results)
# Safe to run again: a folder that is good is kept, and a new one takes its place only when it works on this Mac.
# Needs macOS 26 or newer, the Xcode command line tools and Python 3. Nothing here is from the game.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
own="$HOME/Library/Application Support/WinMac/redstone"
root=${WINMAC_REDSTONE_ROOT:-$own}
sdk=https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7
dll_sha=d002dabff8c5e71eaa715fc99438cd4dc81230262a7897b16bc402efec3498b4
khronos=https://raw.githubusercontent.com/KhronosGroup/SPIRV-Cross/f11ba9f0b21ba8fc15153d50a2a1ae31ab1cf8f7 # vulkan-sdk-1.4.363.0
dll='' cross=''
while [ $# -gt 0 ]; do
    case "$1" in
        --dll) dll=${2:?a file}; shift 2 ;;
        --spirv-cross) cross=${2:?a file}; shift 2 ;;
        *) echo "usage: sh $0 [--dll FILE] [--spirv-cross FILE]" >&2; exit 2 ;;
    esac
done
no() { echo "redstone: $1" >&2; exit 1; }
case "$root" in /*) ;; *) no "WINMAC_REDSTONE_ROOT must be an absolute path" ;; esac
tool="$root-tools/spirv-cross"
convert() { python3 -I -B "$here/convert.py" "$@"; }

[ "$(uname -m)" = arm64 ] || no "it needs a Mac with an Apple chip"
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 26 ] || no "it needs macOS 26 or newer"
[ -x /usr/bin/clang++ ] && xcode-select -p >/dev/null 2>&1 || no "the Xcode command line tools are missing: xcode-select --install"
if pgrep -f 'winmac[.]exe run' >/dev/null; then no "quit the game first"; fi
state=4
if [ -d "$root" ]; then state=0; convert --check "$root" >/dev/null 2>&1 || state=$?; fi
if [ "$state" = 0 ] && sh "$here/smoke.sh" "$root"; then echo "redstone: ready already, in $root"; exit 0; fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fetch() { curl -fL --retry 3 --proto '=https' -sS -o "$2" "$1" || no "$1 cannot be downloaded"; }

if [ -z "$cross" ] && [ -x "$tool" ]; then cross=$tool; fi
if [ -z "$cross" ]; then
    echo "redstone: downloading SPIRV-Cross (3 MB of source, Khronos, Apache 2.0) and building it"
    mkdir "$tmp/khronos"
    while read -r _ name; do fetch "$khronos/$name" "$tmp/khronos/$name"; done < "$here/khronos.sums"
    (cd "$tmp/khronos" && shasum -a 256 -c "$here/khronos.sums" >/dev/null) || no "SPIRV-Cross does not match its checksums"
    (cd "$tmp/khronos" && ls *.cpp | xargs -P 4 -n 1 /usr/bin/clang++ -std=c++17 -O1 -w -arch arm64 -mmacosx-version-min=26.0 -c \
        && /usr/bin/clang++ -arch arm64 -mmacosx-version-min=26.0 *.o -o spirv-cross) || no "SPIRV-Cross was not built"
    cross="$tmp/khronos/spirv-cross"
fi

# What an earlier run took out of AMD's file is enough: convert.py checks every part of it.
made=0
if [ -z "$dll" ] && [ -f "$root/amd/model.bin" ]; then
    convert --from "$root/amd" --to "$tmp/redstone" --spirv-cross "$cross" >/dev/null && made=1
fi
if [ "$made" = 0 ]; then
    if [ -z "$dll" ]; then
        echo "redstone: downloading AMD's frame generation file (37 MB, FidelityFX SDK 2.4.0, MIT licence)"
        dll="$tmp/amd.dll"
        fetch "$sdk/Kits/FidelityFX/signedbin/amd_fidelityfx_framegeneration_vk.dll" "$dll"
    fi
    [ "$(shasum -a 256 "$dll" | cut -d' ' -f1)" = "$dll_sha" ] || no "AMD's file does not match its checksum"
    convert --dll "$dll" --to "$tmp/redstone" --spirv-cross "$cross" || no "AMD's file was not converted"
fi
works() {
    sh "$here/smoke.sh" "$tmp/redstone" || return 1
    for size in 2048x1152 2304x1296 2560x1440; do sh "$here/smoke.sh" "$tmp/redstone" --size $size >/dev/null || return 1; done
}
works || no "its test on this Mac's graphics chip failed, so nothing was installed: frame generation stays with MetalFX, or off"

mkdir -p "$(dirname "$root")" "$root-tools"
if [ "$cross" != "$tool" ]; then cp "$cross" "$tool.new" && chmod 755 "$tool.new" && mv "$tool.new" "$tool"; fi
# The new folder is whole before it takes the old one's place; the old one goes last.
rm -rf "$root.new"
mv "$tmp/redstone" "$root.new"
if [ -e "$root" ]; then rm -rf "$root.old"; mv "$root" "$root.old"; fi
mv "$root.new" "$root"
rm -rf "$root.old"
echo "redstone: ready, in $root. Choose it with F10 (Frame generation) or in AeroFrame.app; on the command line WINMAC_METALFX_FG=redstone."
