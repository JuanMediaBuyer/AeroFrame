# apply_wine_patches <source> <patch>...: puts in the patches the source does not have yet, in their order.
# Sourced by build-crossover-wine.sh (zsh). Nothing of the source changes unless every missing patch applies.
apply_wine_patches() {
  local src="$1" p f copy; shift
  local -A in
  copy="$(mktemp -d "${TMPDIR:-/tmp}/wine-patches.XXXXXX")" || return 1
  for f in $(grep -h '^+++ ' "$@" /dev/null | awk '{sub(/^b\//, "", $2); print $2}' | sort -u); do
    [[ -f $src/$f ]] || continue
    mkdir -p "$copy/${f:h}" && cp -p "$src/$f" "$copy/$f" || return 1
  done
  for p in ${(Oa)@}; do
    # -N, not -f: without it macOS's patch puts in a patch that is not there and calls it taken out.
    patch -d "$copy" -p1 -R -N -s --dry-run < "$p" > /dev/null 2>&1 || continue
    patch -d "$copy" -p1 -R -N -s < "$p" > /dev/null && in[$p]=1
  done
  local missing=()
  for p in "$@"; do
    [[ -n ${in[$p]-} ]] || missing+=("$p")
  done
  rm -rf "$copy"
  (( ${#missing} )) || return 0
  copy="$(mktemp -d "${TMPDIR:-/tmp}/wine-patches.XXXXXX")" || return 1
  for f in $(grep -h '^+++ ' "${missing[@]}" | awk '{sub(/^b\//, "", $2); print $2}' | sort -u); do
    [[ -f $src/$f ]] || continue
    mkdir -p "$copy/${f:h}" && cp -p "$src/$f" "$copy/$f" || return 1
  done
  for p in "${missing[@]}"; do
    patch -d "$copy" -p1 -N -s < "$p" > /dev/null 2>&1 || { echo "${p:t} does not apply" >&2; rm -rf "$copy"; return 1; }
  done
  rm -rf "$copy"
  for p in "${missing[@]}"; do
    echo "applying ${p:t}"
    patch -d "$src" -p1 -N -s < "$p" || return 1
  done
}
