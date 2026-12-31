#!/bin/bash
# Every way to start the title gives it the same settings on the Mac they were measured on (mac-profile.sh), another Mac
# gets none of them, what is set wins, and FSR 4 that cannot be had stops the start. Nothing is started: winmac.sh, sysctl
# and the bridges are stand-ins in a copy of the scripts.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/winmac-macprofile.XXXXXX")"; work="$(cd "$work" && pwd -P)"; trap 'rm -rf "$work"' EXIT
tree="$work/tree"; mkdir -p "$tree/tools" "$tree/target/release" "$tree/bench-logs" "$work/bin" "$work/home"
cp -R "$here" "$tree/tools/macos"; mkdir -p "$tree/tools/metal"; cp -R "$here/../metal/bridge" "$tree/tools/metal/bridge"; mkdir -p "$tree/tools/metal/fg-projection"; cp -R "$here/../metal/fg-projection/." "$tree/tools/metal/fg-projection/"
printf 'MZ' > "$work/title.exe"; : > "$tree/target/barrier-tables.txt"
fsr="$tree/target/metal-fsr4"
bridges() { for b in metal metal-fsr4; do mkdir -p "$tree/target/$b"/{x86_64-windows,x86_64-unix}; for f in x86_64-windows/winmac_metal.dll x86_64-unix/winmac_metal.so; do echo x > "$tree/target/$b/$f"; touch -t 203501010000 "$tree/target/$b/$f"; done; done; }
bridges
# The Mac: chip, memory in GiB and performance cores from $MAC.
cat > "$work/bin/sysctl" <<'S'
#!/bin/bash
IFS=, read -r chip gib cores <<< "$MAC"
case "$*" in *machdep.cpu.brand_string*) echo "$chip" ;; *hw.memsize*) echo $((gib << 30)) ;; *hw.perflevel0.physicalcpu*) echo "$cores" ;; *) exec /usr/sbin/sysctl "$@" ;; esac
S
# winmac.sh, which starts the title for every launcher: writes down the environment it is given.
printf '#!/bin/bash\nenv > "$ENVOUT"\n' > "$tree/tools/macos/winmac.sh"; chmod +x "$tree/tools/macos/winmac.sh" "$work/bin/sysctl"
no() { if "$@"; then echo "should have failed: $*" >&2; exit 1; fi; } # "! x" alone never ends a script under set -e
air="Apple M5,16,4"
# start <out> <launcher's words> -- [NAME=value ...]
start() {
    local out="$work/$1" how="$2"; shift 2; rm -f "$out"
    # shellcheck disable=SC2086 # the launcher and its arguments are words
    (cd "$tree" && env -i PATH="$work/bin:$PATH" HOME="$work/home" TMPDIR="${TMPDIR:-/tmp}" MAC="$air" ENVOUT="$out" \
        WINMAC_PREWARM=0 WINMAC_AUTOSTART_KEYS=0 WINMAC_GAME_EXE="$work/title.exe" "$@" $how > "$out.log" 2>&1 < /dev/null)
}
# Without what tells the starts apart: paths, the 720p output, and the watch of a kept log.
engine() { grep -E '^(WINMAC_|RAYS|ROSETTA|MTL_)' "$work/$1" | grep -vE '^WINMAC_(GAME_EXE|MAC_PROFILE|METAL_HITCH_MS|METAL_STALL_WATCH|GAME_DIR|OUTPUT|RENDER_SCALE|METAL_CAPTURE[A-Z_]*|LOG[A-Z_]*)=' | sed 's/^WINMAC_FSR4=412$/WINMAC_FSR4=1/' | sort; }
has() { grep -qxF "$2" "$work/$1" || { echo "$1: no $2; $(grep "^${2%%=*}=" "$work/$1" || echo unset)" >&2; tail -5 "$work/$1.log" >&2; exit 1; }; }
same() { diff <(engine "$1") <(engine "$2") > "$work/diff" || { echo "$1 and $2 differ:" >&2; cat "$work/diff" >&2; exit 1; }; }
repro="tools/macos/repro-native.sh $work/title.exe"
app="WINMAC_GPU=metal WINMAC_FIDELITYFX_METALFX=temporal WINMAC_FSR4=412 WINMAC_FSR4_MODE=lite WINMAC_METALFX_FG=0"
start repro "$repro" || { cat "$work/repro.log" >&2; exit 1; }
start air "tools/macos/m5-air.sh play"
# shellcheck disable=SC2086
start app "$repro" $app
# shellcheck disable=SC2086
start app720 "$repro" $app WINMAC_OUTPUT=1280x720
start air720 "tools/macos/m5-air.sh play WINMAC_OUTPUT=1280x720"
start repro720 "$repro" PROFILE=performance-720p
for f in air app app720 air720 repro720; do same repro "$f"; done
while read -r kv; do has repro "$kv"; done < <(env -u PROFILE "$here/m5-air.sh" show)
# Accepted and rejected ones, as the title gets them (optimizations.json).
for f in repro air app app720; do python3 -I "$here/optimizations.py" check --env "$work/$f"; done
# The same from the line winmac.sh writes into a log, the last start's; a switch taken out is told.
line() { printf 'winmac switches:%s\n' "$(grep -E '^(WINMAC_[A-Z0-9_]*|RAYS|ROSETTA_[A-Z_]*)=' "$1" | grep -v '[/ ]' | sort | tr '\n' ' ' | sed 's/^/ /; s/ $//')"; }
{ echo "winmac switches: WINMAC_GPU=metal"; line "$work/repro"; echo "settings       Z:\\settings.ini: 1 of 45 options set: present_filter=metalfx"; } > "$work/kept.log"
grep -q 'present_filter=metalfx' <<< "$(python3 -I "$here/optimizations.py" check --log "$work/kept.log")"
sed 's/ WINMAC_METAL_AMBIENT_LEAN=1//' "$work/kept.log" > "$work/less.log"
no python3 -I "$here/optimizations.py" check --log "$work/less.log" 2> "$work/less.txt"; grep -q 'ambient-lean' "$work/less.txt"
grep -qF "grep -v '[/ ]' | sort" "$here/winmac.sh"
has repro WINMAC_RENDER_SCALE=0.45; grep -q '^WINMAC_METAL_BARRIER_TABLES=Z:' "$work/repro"
for f in app720 air720 repro720; do has "$f" WINMAC_OUTPUT=1280x720; has "$f" WINMAC_RENDER_SCALE=0.60; done
grep -q 'metal-fsr4' <<< "$(grep '^WINMAC_METAL_DLL=' "$work/repro720")"
# The fidelity picture: its own size, scale and shading, the engine's settings as everywhere.
start fidelity "$repro" PROFILE=fidelity-720p; has fidelity WINMAC_OUTPUT=1280x720; has fidelity WINMAC_RENDER_SCALE=0.70
grep -q '^WINMAC_TITLE_SET=directional_shadow_quality=1+' "$work/fidelity"; no grep -q '^WINMAC_TITLE_SET=' "$work/repro720"
diff <(engine repro720) <(engine fidelity | grep -v '^WINMAC_TITLE_SET=')
# The steady one: its own size and scale and nothing else, with its size said by hand too.
start steady "$repro" PROFILE=steady-936p; start steady2 "$repro" PROFILE=steady-936p WINMAC_OUTPUT=1664x936
for f in steady steady2; do has "$f" WINMAC_OUTPUT=1664x936; has "$f" WINMAC_RENDER_SCALE=0.46; same repro "$f"; done
# The clear one: its size and its choices of picture; by hand they still win.
start clear "$repro" PROFILE=clear-1080p; start clear2 "$repro" PROFILE=clear-1080p WINMAC_SHARPNESS=25
for v in WINMAC_OUTPUT=1920x1080 WINMAC_RENDER_SCALE=0.50 WINMAC_SHADOW_DETAIL=1 WINMAC_METAL_PRESENT_FILTER=cubic WINMAC_METALFX_FG=redstone; do has clear "$v"; done
# The one between: the clear one, and three groups of the title's own settings.
start mid "$repro" PROFILE=balanced-1080p; diff <(engine clear | grep -v '^WINMAC_TITLE_SET=') <(engine mid | grep -v '^WINMAC_TITLE_SET=')
grep -q '^WINMAC_TITLE_SET=ssro_sample_count=2,lighting_quality=1,shadow_soft' "$work/mid"; no grep -qE '^WINMAC_TITLE_SET=.*(water|volum|grass|lod_scale|draw_scale)' "$work/mid"
# The city's: the balanced one with four lines of its own, and nothing taken from the world or its light.
start city "$repro" PROFILE=city-1080p; own='^WINMAC_(RENDER_SCALE|UPSCALER_MODE|REDSTONE_NEURAL|REDSTONE_NEURAL_EXPLICIT|METAL_LAZY_STEP_MB|LIST_PRIORITY)='
diff <(sort "$work/mid" | grep -E '^WINMAC_' | grep -vE "$own") <(sort "$work/city" | grep -E '^WINMAC_' | grep -vE "$own")
for v in RENDER_SCALE=0.46 REDSTONE_NEURAL=1 REDSTONE_NEURAL_EXPLICIT=1 METAL_LAZY_STEP_MB=4 LIST_PRIORITY=1; do has city "WINMAC_$v"; done
no grep -qE '^WINMAC_(REDSTONE_NEURAL|METAL_LAZY_STEP_MB|LIST_PRIORITY)=' "$work/mid"; has mid WINMAC_RENDER_SCALE=0.50
# The city's with the light put right: three lines more, and the city's as it was played.
start light "$repro" PROFILE=light-1080p; own='^WINMAC_(AMBIENT_WORLD|DISTANT_SUN|AMBIENT_REFLECT)='
diff <(grep -E '^WINMAC_' "$work/city" | sort) <(grep -E '^WINMAC_' "$work/light" | grep -vE "$own" | sort)
for v in AMBIENT_WORLD=1 DISTANT_SUN=1 AMBIENT_REFLECT=1.0; do has light "WINMAC_$v"; done; no grep -qE "$own" "$work/city"
# The dearer one: all of the clear one, and more behind it.
start dear "$repro" PROFILE=fidelity-1080p; has clear WINMAC_DEPTH16_BIAS=1; has dear WINMAC_FULL_SUN_SHADOWS=1; no grep -q '^WINMAC_FULL_SUN_SHADOWS=' "$work/clear"
[ -z "$(comm -23 <(engine clear | grep -v '^WINMAC_TITLE_SET=') <(engine dear))" ]
grep -q '^WINMAC_TITLE_SET=ssro_sample_count=2,lod_scale=1+draw_scale=0.75,' "$work/dear"
# The effects the player wants off, and whole textures, in every profile there is.
for p in "$here"/profiles/*.txt; do
    p="$(basename "$p" .txt)"; case "$p" in m5-air-16gb*) p="" ;; esac
    said="$(PROFILE="$p" bash "$here/m5-air.sh" show)"
    for v in DEPTH_OF_FIELD=0 HEAT_HAZE=0 MOTION_BLUR=0 MOTION_BLUR_EXPLICIT=1 METAL_TEX_MIP_DROP=0; do
        grep -qxF "WINMAC_$v" <<< "$said" || { echo "profile ${p:-m5-air-16gb}: no WINMAC_$v" >&2; exit 1; }
    done
done
# The same at the sizes over 1920x1080: the size besides, nothing else.
# FSR 4's larger graph has to be there: without it nothing is started, rather than something else upscaling.
no start narrow "$repro" PROFILE=clear-1152p; grep -q 'no graph for 2048x1152' "$work/narrow.log"
graph="$work/home/Library/Application Support/fsr4-native-macos/build/fsr412_native_2160"; mkdir -p "$graph"
for one in 1152:2048x1152 1296:2304x1296 1440:2560x1440; do
    start wide "$repro" PROFILE=clear-${one%%:*}p; has wide "WINMAC_OUTPUT=${one#*:}"; has wide WINMAC_RENDER_SCALE=0.50; same clear wide
done
# A size FSR 4 does not get: said, and not started where FSR 4 is a must; asked for by name it is.
no start other "$repro" WINMAC_OUTPUT=2560x1080; grep -q "the title's own upscaler works" "$work/other.log"
start other "$repro" WINMAC_OUTPUT=2560x1080 WINMAC_ULTRAWIDE=1; start other "$repro" WINMAC_OUTPUT=2560x1080 WINMAC_FSR4_STRICT=0
has clear WINMAC_SHARPNESS=50; has clear2 WINMAC_SHARPNESS=25; no grep -q '^WINMAC_SHARPNESS=' "$work/repro"
# What is set wins, and takes along what belongs to it.
start set "$repro" WINMAC_OUTPUT=1664x936 WINMAC_METAL_LEAN_SYNC=0
has set WINMAC_METAL_LEAN_SYNC=0; no grep -q '^WINMAC_RENDER_SCALE=' "$work/set"
start mode "$repro" WINMAC_UPSCALER_MODE=quality; no grep -q '^WINMAC_RENDER_SCALE=' "$work/mode"; has mode WINMAC_FSR4=1
start mfx "$repro" WINMAC_FIDELITYFX_METALFX=temporal; no grep -q '^WINMAC_FSR4=' "$work/mfx"; has mfx WINMAC_METAL_LEAN_SYNC=1
grep -q 'metal.winmac_metal\|metal.x86' <<< "$(grep '^WINMAC_METAL_DLL=' "$work/mfx")"
# Other Macs, and this one without the profile, are as they were.
same_off() { for v in WINMAC_METAL_LEAN_SYNC WINMAC_FSR4 WINMAC_RENDER_SCALE WINMAC_FSR4_STRICT; do ! grep -q "^$v=" "$work/$1" || { echo "$1 has $v" >&2; exit 1; }; done; }
start off "$repro" WINMAC_MAC_PROFILE=0; same_off off
for mac in "Apple M5,24,4" "Apple M5 Pro,16,6" "Apple M4,16,4" "Apple M5,16,3"; do start other "$repro" MAC="$mac"; same_off other; done
no start none "$repro" WINMAC_MAC_PROFILE=nothing; [ ! -e "$work/none" ]
# FSR 4 missing or out of date: not started with the profile, told and started without.
touch -t 200001010000 "$fsr/x86_64-unix/winmac_metal.so"
no start stale "$repro"; [ ! -e "$work/stale" ]; grep -q 'FSR 4 is asked for, so the title was not started' "$work/stale.log"
start told "$repro" WINMAC_MAC_PROFILE=0 WINMAC_FSR4=1; grep -q 'older than its source.*MetalFX temporal upscales' "$work/told.log"
rm -rf "$fsr"; no start gone "$repro"; [ ! -e "$work/gone" ]; grep -q 'FSR 4 is not installed' "$work/gone.log"
start chosen "$repro" WINMAC_FIDELITYFX_METALFX=temporal; [ -e "$work/chosen" ]
echo "mac-profile: passed"
