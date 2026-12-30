#!/bin/bash
# AeroFrame.app's settings and what they give the launch scripts (tests/Launcher.swift), its key bindings, and what it
# shares and what its profiles ask for (tests/ReportTests.swift). Nothing is shown and no game is needed.
set -eu
cd "$(dirname "$0")/../../.."
work="$(mktemp -d "${TMPDIR:-/tmp}/aeroframe-launcher.XXXXXX")"; trap 'rm -rf "$work"' EXIT
app=tools/macos/launcher; model=("$app"/{Mark,Hardware,Links,Launch,Profiles,Report}.swift)
run() { "$@" > "$work/log" 2>&1 || { tail -5 "$work/log" >&2; exit 1; }; }
swiftc "${model[@]}" tools/macos/tests/Launcher.swift -o "$work/test" & a=$!
swiftc "${model[@]}" tools/macos/tests/ReportTests.swift -o "$work/report" & b=$!
swiftc "$app/Bindings.swift" tools/macos/tests/BindingTests.swift -o "$work/bindings" & c=$!
# The whole app, checked and not built.
swiftc -target arm64-apple-macosx15.0 -typecheck "${model[@]}" "$app"/{Bindings,Controls,Session,Style,SetupGuide,DualSense,Logs,App}.swift & d=$!
wait $a; wait $b; wait $c; wait $d
run "$work/test"; run "$work/report" "$PWD"; run "$work/bindings"
echo "launcher: passed"
