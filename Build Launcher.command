#!/bin/bash
# Builds AeroFrame.app beside setup.sh. Finder can run this by itself on an existing installation.
set -euo pipefail
cd "$(dirname "$0")"
src=tools/macos/launcher
version=$(tr -d '[:space:]' < VERSION)
engine=$(awk -F'"' '/^version = "/ {print $2; exit}' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $engine =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid version in VERSION or Cargo.toml" >&2; exit 1; }
work=target/launcher
rm -rf "$work"; mkdir -p "$work/AeroFrame.iconset" "$work/AeroFrame.app/Contents/MacOS" "$work/AeroFrame.app/Contents/Resources"
bundle="$work/AeroFrame.app/Contents"
export CLANG_MODULE_CACHE_PATH="$PWD/target/launcher-cache"
swiftc -target arm64-apple-macosx15.0 -O "$src"/{Mark,Hardware,Links,Launch,Profiles,Report,Bindings,Controls,Session,Style,SetupGuide,DualSense,Logs,App}.swift -o "$bundle/MacOS/AeroFrame"
swiftc -target arm64-apple-macosx15.0 -parse-as-library "$src"/{Mark,Icon}.swift -o "$work/icon"
"$work/icon" "$work/AeroFrame.iconset"
iconutil -c icns "$work/AeroFrame.iconset" -o "$bundle/Resources/AeroFrame.icns"
# Reflect changes to documented switches and script defaults on each build.
LC_ALL=C grep -Eoh 'WINMAC_[A-Z0-9_]+|WINEMSYNC' \
    tools/macos/{repro-native,play-main-mac,rays,rays-compute,winmac}.sh \
    tools/macos/sets/16gb.txt docs/{tuning,macos,macos-arm64}.md winmac.example.toml |
    LC_ALL=C sort -u > "$bundle/Resources/switches.txt"
cp LICENSE NOTICE "$bundle/Resources/"
mkdir "$bundle/Resources/icons"; cp docs/images/{paypal,ko-fi}.svg "$bundle/Resources/icons/"
cp "$src/Info.plist" "$bundle/"
plutil -replace CFBundleShortVersionString -string "$version" "$bundle/Info.plist"
plutil -replace AeroFrameEngine -string "$engine" "$bundle/Info.plist"
codesign --force --sign - "$work/AeroFrame.app"
# Whole and signed before it takes the old one's place.
rm -rf AeroFrame.app
mv "$work/AeroFrame.app" AeroFrame.app
echo "Open AeroFrame.app next to setup.sh to play."
