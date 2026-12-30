# Sourced by repro-native.sh and m5-air.sh: the settings measured for this Mac, for every way the title is started
# (AeroFrame.app, repro-native.sh, play-logged.sh, m5-air.sh, evaluate.sh). One list, tools/macos/profiles, so that none of
# them can run without what was found quicker or with a freeze that is mended.
#
# WINMAC_MAC_PROFILE: auto (default) takes the profile made for this Mac, if there is one; a name takes that one; 0 none.
# Whatever is set already wins, and so do the lines that belong to it: see `left` below.

# The profile for this Mac: "m5-air-16gb" on an M5 with 16 GB and 4 performance cores, else nothing.
mac_profile_name() {
    case "${WINMAC_MAC_PROFILE-auto}" in
        ''|0|off) return 0 ;;
        auto)
            if [ "$(sysctl -n machdep.cpu.brand_string 2>/dev/null)" = "Apple M5" ] &&
               [ "$(($(sysctl -n hw.memsize 2>/dev/null || echo 0) >> 30))" = 16 ] &&
               [ "$(sysctl -n hw.perflevel0.physicalcpu 2>/dev/null)" = 4 ]; then echo m5-air-16gb; fi ;;
        *) echo "$WINMAC_MAC_PROFILE" ;;
    esac
}

# mac_profile_apply <tools/macos>: exports the profile's lines that nothing set yet. 1: a profile that is not there.
mac_profile_apply() {
    local here="$1" name over="" left=" " kv key n=0 kept="" lines
    [ "${WINMAC_GPU:-metal}" = metal ] || return 0
    name="$(mac_profile_name)"; [ -n "$name" ] || return 0
    [ "$name" = m5-air-16gb ] || { echo "WINMAC_MAC_PROFILE=$name: there are m5-air-16gb, auto and 0" >&2; return 1; }
    # A named set of switches is a choice of its own (m4max-seriesx); 16gb is this profile's.
    case "${WINMAC_SET-16gb}" in 16gb) ;; *) echo "mac-profile: WINMAC_SET=${WINMAC_SET:-(empty)} instead of $name" >&2; return 0 ;; esac
    if [ -n "${PROFILE:-}" ] && [ -f "$here/profiles/$PROFILE.txt" ]; then over="$PROFILE"
    elif [ "${WINMAC_OUTPUT:-}" = 1280x720 ]; then over=performance-720p; fi
    # The render scale goes with an output size: 0.45 is of 1920x1080, 0.60 of 1280x720, a named profile's of its own. With
    # another size, or with a render quality chosen, that choice decides.
    if ! { [ -n "$over" ] && grep -qxF "WINMAC_OUTPUT=${WINMAC_OUTPUT:-}" "$here/profiles/$over.txt"; }; then
        case "${WINMAC_OUTPUT:-1920x1080}" in 1920x1080|1280x720) ;; *) left="$left WINMAC_RENDER_SCALE " ;; esac
    fi
    if [ -n "${WINMAC_UPSCALER_MODE:-}" ] || [ -n "${WINMAC_RENDER_SIZE:-}" ]; then left="$left WINMAC_RENDER_SCALE "; fi
    # Another upscaler chosen by name, with no word of FSR 4, is that upscaler.
    if [ -n "${WINMAC_FIDELITYFX_METALFX+x}" ] && [ -z "${WINMAC_FSR4+x}" ]; then left="$left WINMAC_FSR4 WINMAC_FSR4_MODE "; fi
    # Ray tracing brings its own light: nothing of the estimated one, and no pass left out that it reads.
    if { [ -n "${RAYS:-}" ] && [ "$RAYS" != 0 ]; } || [ -n "${WINMAC_SHADERS_DIR:-}${WINMAC_SHADER_REPLACE_DIR:-}" ]; then
        left="$left RAYS WINMAC_AMBIENT WINMAC_AMBIENT_FLOOR WINMAC_SKIP_PROBE_RESOLVE WINMAC_SKIP_FINAL_GATHER"
        left="$left WINMAC_METAL_AMBIENT_CACHED_GROUPS WINMAC_METAL_AMBIENT_HOLD_DEPTH WINMAC_METAL_AMBIENT_TREE WINMAC_METAL_AMBIENT_PACK WINMAC_METAL_AMBIENT_LEAN "
        # The launcher picks the replacements for the rays itself (rays.sh, rays-compute.sh).
        left="$left WINMAC_SHADER_REPLACE "
    fi
    lines="$(PROFILE="$over" bash "$here/m5-air.sh" show)" || return 1
    while IFS= read -r kv; do
        [ -n "$kv" ] || continue
        key="${kv%%=*}"
        case "$left" in *" $key "*) kept="$kept $key"; continue ;; esac
        if [ -n "${!key+x}" ]; then [ "${!key}" = "${kv#*=}" ] || kept="$kept $key=${!key}"
        else export "${kv?}"; n=$((n + 1)); fi
    done <<< "$lines"
    # The programs whose table descriptors are known, for the barrier tracker (off unless asked for).
    local root; root="$(cd "$here/../.." && pwd)"
    if [ -f "$root/target/barrier-tables.txt" ] && [ -z "${WINMAC_METAL_BARRIER_TABLES:-}" ]; then
        WINMAC_METAL_BARRIER_TABLES="Z:$(printf '%s' "$root/target/barrier-tables.txt" | tr / '\\')"; export WINMAC_METAL_BARRIER_TABLES
    fi
    # Nothing left to set: the script that called this one has done and said it.
    [ "$n" = 0 ] || echo "mac-profile: $name${over:+ + $over}: $n settings${kept:+; as you set them:$kept}" >&2
}
