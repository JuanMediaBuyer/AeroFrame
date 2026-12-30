#!/bin/zsh
# wine-patches.sh: patches that touch the same lines go in once each, one that is new goes in among those that are in,
# and a source is left alone when one does not apply. With WINE_SOURCE=<a CrossOver source> also the real patches, on a copy.
set -eu
here="${0:A:h}"
. "$here/../wine-patches.sh"
work="$(mktemp -d "${TMPDIR:-/tmp}/wine-patches-test.XXXXXX")"
trap 'rm -rf "$work"' EXIT
fail() { echo "wine-patches: $*" >&2; exit 1; }
mkdir -p "$work/a/d" "$work/p"
print -l one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen > "$work/a/d/f.c"
make() { # name, sed script: the patch from the source as it is to the one the script makes, which it then is
  cp "$work/a/d/f.c" "$work/old"; sed "$2" "$work/old" > "$work/a/d/f.c"
  diff -u -L a/d/f.c -L b/d/f.c "$work/old" "$work/a/d/f.c" > "$work/p/$1.patch" || true
}
cp -R "$work/a" "$work/clean"
make 1-first 's/^four$/FOUR/'
make 2-over 's/^FOUR$/FOUR again/'
cp -R "$work/a" "$work/older"
make 3-new 's/^eleven$/ELEVEN/'
all=("$work"/p/*.patch)
[[ "$(apply_wine_patches "$work/a" $all)" == "" ]] || fail "a source with every patch was changed"
[[ "$(apply_wine_patches "$work/older" $all)" == "applying 3-new.patch" ]] || fail "not only the new one went in"
[[ "$(apply_wine_patches "$work/clean" $all | wc -l | tr -d ' ')" == 3 ]] || fail "not all three went into a clean source"
diff -r "$work/a" "$work/older" && diff -r "$work/a" "$work/clean" || fail "the sources differ"
sed 's/ELEVEN/other/; s/^-eleven/-no such line/' "$work/p/3-new.patch" > "$work/p/4-bad.patch"
cp -R "$work/a" "$work/kept"
apply_wine_patches "$work/a" "$work"/p/*.patch 2> /dev/null && fail "a patch that does not apply was passed over"
diff -r "$work/a" "$work/kept" || fail "the source changed although one patch does not apply"
if [[ -n ${WINE_SOURCE:-} ]]; then
  real=("$here"/../patches/*.patch)
  for f in $(grep -h '^+++ ' $real | awk '{sub(/^b\//, "", $2); print $2}' | sort -u); do
    mkdir -p "$work/wine/${f:h}"; cp "$WINE_SOURCE/$f" "$work/wine/$f"
  done
  apply_wine_patches "$work/wine" $real || fail "the real patches do not go in"
  [[ "$(apply_wine_patches "$work/wine" $real)" == "" ]] || fail "the real patches went in twice"
fi
echo "wine-patches: ok"
