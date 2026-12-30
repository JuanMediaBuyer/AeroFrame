#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Gets the constant tables of the BCPack texture format, which the build needs and AeroFrame does not pass on: nobody
# states a licence for them (docs/THIRD-PARTY.md). They come from WinMac's public repository at one commit and are held
# against their SHA-256. setup.sh runs this; a file that is there and right is kept.
#   sh tools/macos/fetch-bcpack-tables.sh
set -eu
cd "$(dirname "$0")/../.."
to=crates/winmac-formats/src/bcpack-tables.bin
sum=1f1d4760419202bb5672f0c428ce51e456b5d08fbaec8f371d043fd94e01c36b
url=https://raw.githubusercontent.com/sahib453/WinMac/1cff14ca14533bc285e911e0a8a3c1ee39a682ee/$to
good() { [ -f "$1" ] && [ "$(shasum -a 256 < "$1" | cut -d' ' -f1)" = "$sum" ]; }
good "$to" && exit 0
trap 'rm -f "$to.part"' EXIT
curl -fsSL --retry 3 --connect-timeout 20 -o "$to.part" "$url" || { echo "the BCPack tables could not be downloaded from $url" >&2; exit 1; }
good "$to.part" || { echo "the BCPack tables downloaded are not the ones expected: nothing was kept" >&2; exit 1; }
mv "$to.part" "$to"
