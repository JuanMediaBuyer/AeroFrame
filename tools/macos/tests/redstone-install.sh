#!/bin/bash
# The choice of who makes the pictures between (tools/metal/bridge/fg-kind.h) and AMD Redstone's folder. Without a
# download: the installer has to refuse what is wrong before it asks for anything. With the folder on this Mac, that it
# is whole and that its test on the graphics chip passes.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winmac-redstone.XXXXXX"); trap 'rm -rf "$work"' EXIT
no() { echo "redstone-install: $1" >&2; exit 1; }

# fg_kind_asked, as it is in the bridge.
{ printf '#include <string.h>\n#include <strings.h>\n#include <stdio.h>\n'
  grep '^enum { FG_OFF' "$root/tools/metal/bridge/fg-kind.h"
  sed -n '/^static int fg_kind_asked/,/^}/p' "$root/tools/metal/bridge/fg-kind.h"
  printf 'int main(int n, char **v) { for (int i = 1; i < n; i++) printf("%%d", fg_kind_asked(v[i])); printf("%%d\\n", fg_kind_asked(0)); }\n'
} > "$work/kind.c"
cc -Wall -Werror -o "$work/kind" "$work/kind.c"
[ "$("$work/kind" 0 off OFF false '' 1 on metalfx redstone Redstone 3)" = 000001113330 ] || no "a choice is read wrongly"

# No file is fetched in this test: a curl that is called ends it.
mkdir "$work/bin"; printf '#!/bin/sh\necho "curl was called" >&2\nexit 9\n' > "$work/bin/curl"; chmod +x "$work/bin/curl"
install() { PATH="$work/bin:$PATH" WINMAC_REDSTONE_ROOT="$1" sh "$root/tools/macos/redstone/install.sh" "${@:2}" > "$work/said" 2>&1; }
if install relative/folder; then no "it took a folder that is no whole path"; fi
grep -q 'absolute path' "$work/said"
printf 'not it' > "$work/other.dll"; printf '#!/bin/sh\nexit 0\n' > "$work/cross"; chmod +x "$work/cross"
if install "$work/new" --dll "$work/other.dll" --spirv-cross "$work/cross"; then no "it took another file for AMD's"; fi
grep -q 'does not match its checksum' "$work/said" || { cat "$work/said"; exit 1; }
[ ! -e "$work/new" ] || no "it left a folder behind"
[ -f "$work/other.dll" ] || no "it deleted the caller's file"
grep -q 'curl was called' "$work/said" && no "it downloaded something"
[ "$(wc -l < "$root/tools/macos/redstone/khronos.sums")" -eq 28 ] || no "SPIRV-Cross's list is not whole"

own="${WINMAC_REDSTONE_ROOT:-$HOME/Library/Application Support/WinMac/redstone}"
if [ -d "$own" ]; then
    # In a copy: the folder on this Mac is only read.
    cp -R "$own" "$work/copy"
    python3 -I -B "$root/tools/macos/redstone/convert.py" --check "$work/copy" > /dev/null || no "$own is not of this version: sh tools/macos/redstone/install.sh"
    sh "$root/tools/macos/redstone/smoke.sh" "$work/copy"
    printf x >> "$work/copy/plan.json"
    if python3 -I -B "$root/tools/macos/redstone/convert.py" --check "$work/copy" > /dev/null; then no "a changed file was not noticed"; fi
fi
echo "redstone-install: ok"
