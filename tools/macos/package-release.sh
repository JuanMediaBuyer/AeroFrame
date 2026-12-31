#!/bin/bash
# Builds AeroFrame's release from the committed files alone and checks it. It publishes nothing: the ZIP and its SHA-256
# are left in target/release-assets/. Nothing of a game, a Wine prefix, saves or logs can get in, for only what Git
# tracks is taken, and what was taken is looked through again below.
set -euo pipefail
cd "$(dirname "$0")/../.."
[ $# -eq 0 ] || { echo "usage: tools/macos/package-release.sh" >&2; exit 2; }
no() { echo "package-release: $1" >&2; exit 1; }
[ -z "$(git status --porcelain --untracked-files=normal)" ] || no "there are changes that are not committed"

out="$PWD/target/release-assets"; mkdir -p "$out"
work=$(mktemp -d "$PWD/target/package.XXXXXX"); trap 'rm -rf "$work"' EXIT
git archive --format=tar --prefix=AeroFrame/ HEAD | tar -xf - -C "$work"
cd "$work/AeroFrame"
version=$(tr -d '[:space:]' < VERSION)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || no "VERSION is not a version"
grep -q "Public Beta $version" CHANGELOG.md || no "CHANGELOG.md says nothing of $version"
bash "./Build Launcher.command"
mv target "$work/build"
cd "$work"
zip="AeroFrame-$version-beta-macOS-arm64.zip"
ditto -c -k --norsrc --noextattr --noqtn --keepParent AeroFrame "$zip"
ditto -x -k "$zip" unpacked
(
    cd unpacked/AeroFrame
    plist=AeroFrame.app/Contents/Info.plist
    [[ $(plutil -extract CFBundleShortVersionString raw "$plist") == "$version" ]] || no "the app has another version"
    codesign --verify --strict --deep AeroFrame.app
    lipo AeroFrame.app/Contents/MacOS/AeroFrame -verify_arch arm64
    for f in setup.sh tools/macos/repro-native.sh 'Build Launcher.command'; do test -x "$f" || no "$f cannot be run"; done
    for f in LICENSE NOTICE README.md CHANGELOG.md RELEASE-NOTES.md 'START HERE.txt' VERSION aeroframe-links.json Cargo.lock .cargo/config.toml \
        docs/{THIRD-PARTY,TROUBLESHOOTING,KNOWN-LIMITATIONS}.md AeroFrame.app/Contents/Resources/{LICENSE,NOTICE,AeroFrame.icns,icons/paypal.svg,icons/ko-fi.svg}; do
        test -s "$f" || no "$f is missing"
    done
    for f in target winmac.toml bench-logs .git CANDIDATE.md crates/winmac-formats/src/bcpack-tables.bin; do test ! -e "$f" || no "$f must not be in a release"; done
    # The credits two of the authors ask for, in the notice and in what the app shows.
    for f in NOTICE AeroFrame.app/Contents/MacOS/AeroFrame; do
        LC_ALL=C grep -aqF 'Contains code from WinMac by sahib453 and the WinMac contributors' "$f" || no "$f lacks WinMac's credit"
        LC_ALL=C grep -aqF 'Contains parts of HybridMac by bobaknabe' "$f" || no "$f lacks HybridMac's credit"
    done
    # Kinds of files that are never ours: programs, libraries, containers, captures, pictures, archives.
    bad=$(find . -type f \( -iname '*.exe' -o -iname '*.dll' -o -iname '*.dylib' -o -iname '*.so' -o -iname '*.rpf' -o -iname '*.dxil' \
        -o -iname '*.metallib' -o -iname '*.gputrace' -o -iname '*.sav' -o -iname '*.dmg' -o -iname '*.zip' -o -iname '*.log' \
        -o -iname '*.png' -o -iname '*.jpg' -o -iname '*.mp4' -o -iname '*.mov' -o -size +2048k \) ! -path './AeroFrame.app/*')
    [ -z "$bad" ] || no "not for a release: $bad"
    # Nothing of the person who builds it: name, home folder, Git identity, this Mac's name.
    while IFS= read -r word; do
        [ ${#word} -ge 4 ] || continue
        found=$(LC_ALL=C grep -raliwF -- "$word" . | head -3 || true)
        [ -z "$found" ] || no "it names who built it, in: $found"
    done < <(printf '%s\n' "$HOME" "$(id -un)" "$(id -F)" "$(git -C "$out" config user.email || true)" "$(git -C "$out" config user.name || true)" \
        "$(scutil --get ComputerName 2>/dev/null || true)" "$(scutil --get LocalHostName 2>/dev/null || true)")
    export CLANG_MODULE_CACHE_PATH="$work/test-cache"
    bash tools/macos/tests/launcher.sh
    sh tools/macos/tests/saves-folder.sh
)
shasum -a 256 "$zip" > "$zip.sha256"
mv "$zip" "$zip.sha256" "$out/"
echo "Checked and not published: $out/$zip ($(du -h "$out/$zip" | cut -f1 | tr -d ' '))"
