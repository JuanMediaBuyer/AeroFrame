#!/bin/sh
# What pixel-format views cost this Mac's GPU (probe.m; README.md). No game files and no Wine.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
xcrun clang -fobjc-arc -O2 -framework Metal -framework Foundation probe.m -o "$tmp/probe"
"$tmp/probe"
