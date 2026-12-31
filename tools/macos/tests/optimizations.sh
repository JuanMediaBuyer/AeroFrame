#!/bin/bash
# Nothing accepted for the M5 Air is lost and nothing rejected is on: optimizations.json against the profile, the sources
# and the commits (optimizations.py), and that it does fail when something is taken away. A start's own environment is
# held against it by tests/mac-profile.sh, the built programs by `optimizations.py built`.
set -eu
root="$(cd "$(dirname "$0")/../../.." && pwd)"
python3 -I "$root/tools/macos/optimizations.py" check
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-optimizations.XXXXXX")"; trap 'rm -rf "$work"' EXIT
fresh() { rm -rf "$work/t"; mkdir -p "$work/t/tools" "$work/t/apps/winmac" "$work/t/docs"; cp -cR "$root/crates" "$work/t/crates" 2>/dev/null || cp -R "$root/crates" "$work/t/crates"; cp -R "$root/apps/winmac/src" "$work/t/apps/winmac/src"; cp -R "$root/tools/macos" "$work/t/tools/macos"; cp -R "$root/tools/metal" "$work/t/tools/metal"; cp "$root/docs/m5-air-optimizations.md" "$work/t/docs/"; }
# fails <what it has to say>: the check on the damaged copy
fails() { if python3 -I "$work/t/tools/macos/optimizations.py" check 2> "$work/said"; then echo "not noticed: $1" >&2; exit 1; fi; grep -q "$1" "$work/said" || { echo "not told: $1" >&2; cat "$work/said" >&2; exit 1; }; }
air=tools/macos/profiles/m5-air-16gb.txt
fresh; python3 -I "$work/t/tools/macos/optimizations.py" check
sed -i '' '/^WINMAC_METAL_LEAN_SYNC=1$/d' "$work/t/$air"; fails 'lean-sync: the profile has WINMAC_METAL_LEAN_SYNC=(nothing)'
cp "$root/$air" "$work/t/$air"; sed -i '' 's/^WINMAC_SHADER_CLEAN_PASSES=32095$/WINMAC_SHADER_CLEAN_PASSES=31/' "$work/t/$air"; fails 'clean-32095: the profile has WINMAC_SHADER_CLEAN_PASSES=31'
cp "$root/$air" "$work/t/$air"; echo WINMAC_METAL_HEAP_EARLY=1 >> "$work/t/$air"; fails 'heap-early is rejected and the profile has'
cp "$root/$air" "$work/t/$air"; echo WINMAC_METAL_SERIAL_NO_BARRIER=1 >> "$work/t/$air"; fails 'no-barriers is forbidden and the profile has'
cp "$root/$air" "$work/t/$air"; echo WINMAC_METAL_UPLOAD_AHEAD=1 >> "$work/t/$air"; fails 'upload-ahead is rejected and the profile has'
cp "$root/$air" "$work/t/$air"; mv "$work/t/tools/macos/patches-wine12/ntdll-try-leaves-signal-mask.patch" "$work/kept.patch"; fails 'wine-signal-mask: _longjmp is gone from tools/macos/patches-wine12'; mv "$work/kept.patch" "$work/t/tools/macos/patches-wine12/ntdll-try-leaves-signal-mask.patch"
cp "$root/$air" "$work/t/$air"; echo WINMAC_SOMETHING_NEW=1 >> "$work/t/$air"; fails "profile's WINMAC_SOMETHING_NEW is in no entry"
cp "$root/$air" "$work/t/$air"; sed -i '' 's/mac_profile_apply/true/' "$work/t/tools/macos/repro-native.sh"; fails 'one-profile: mac_profile_apply is gone'
cp "$root/tools/macos/repro-native.sh" "$work/t/tools/macos/"; grep -rl WINMAC_MTL4_DISPLAY_HOLD "$work/t/crates" "$work/t/tools" | grep -v '/optimizations[.]\|/profiles/' | xargs sed -i '' 's/WINMAC_MTL4_DISPLAY_HOLD/WINMAC_GONE/g'; fails 'display-hold: nothing reads WINMAC_MTL4_DISPLAY_HOLD'
echo "optimizations: passed"
