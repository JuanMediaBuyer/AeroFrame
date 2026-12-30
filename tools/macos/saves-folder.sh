#!/bin/sh
# The saves folder: one folder, outside every Wine prefix, for what the game keeps between sessions (saves, the
# in-game F10 settings, controls.ini, title profiles, screenshots). Rosetta 2 and native ARM64 Wine each use their own
# Wine prefix, so before this folder each runtime saw only its own saves. Not chip-specific.
#
#   tools/macos/saves-folder.sh path           prints the folder
#   tools/macos/saves-folder.sh prepare        brings in the saves of every Wine prefix not brought in yet, then
#                                              prints the folder (winmac.sh runs this before every start)
#   tools/macos/saves-folder.sh set <folder>   copies the current folder's contents into <folder>, then uses it
#   tools/macos/saves-folder.sh reset          the same, back to the default folder
#   tools/macos/saves-folder.sh bring <folder> goes on from a test session's saves (evaluate.sh, bench.sh play from a
#                                              copy): they become your own if they are newer; yours go to Backups/
#   tools/macos/saves-folder.sh keep <label>   a copy of the saves as they are in Backups/<time>-before-<label>, unless
#                                              the last one of that label is the same (winmac.sh: before native ARM64)
#   tools/macos/saves-folder.sh back [<folder>] puts such a copy back in place (the newest, or the one named); the saves
#                                              played since go to Backups/ too
#
# The default is ~/Library/Application Support/WinMac/Saves; `set` records another in
# ~/Library/Application Support/WinMac/saves-folder. Nothing here deletes or overwrites a save: when two copies of a
# title's saves differ, the one with the newest save file is used and the other is copied to Backups/ in the saves
# folder. A Wine prefix's own copy is left where it was. Each prefix is brought in once (listed in
# ~/Library/Application Support/WinMac/imported-prefixes), so a prefix's older saves never come back later.
set -eu

support="${WINMAC_SUPPORT_DIR:-$HOME/Library/Application Support/WinMac}"
pointer="$support/saves-folder"
imported="$support/imported-prefixes"
stamp=$(date +%Y%m%d-%H%M%S)

say() { printf 'saves folder: %s\n' "$*" >&2; }

folder() {
    if [ -s "$pointer" ]; then
        f=$(head -n 1 "$pointer")
        case "$f" in /*) printf '%s\n' "$f"; return ;; esac
    fi
    printf '%s\n' "$support/Saves"
}

# Seconds since 1970 of the newest file under <title dir>/saves, or 0 when it has none.
newest() {
    [ -d "$1/saves" ] || { echo 0; return; }
    n=$(find "$1/saves" -type f -exec stat -f %m {} + 2>/dev/null | sort -n | tail -n 1)
    echo "${n:-0}"
}

# Copies a file or folder to <dst>, which must not exist, through a temporary name so that a failed copy leaves
# nothing half-written under the real name. Clones on APFS.
copy() {
    tmp="$(dirname "$2")/.copying-$$-$(basename "$2")"
    rm -rf "$tmp"
    if ! cp -cRp "$1" "$tmp" 2>/dev/null; then
        rm -rf "$tmp"
        cp -Rp "$1" "$tmp" || { rm -rf "$tmp"; return 1; }
    fi
    mv "$tmp" "$2"
}

# Copies a title's saves, storage and settings to Backups/<stamp>-<label>/<title> (not its temp/ crash dumps).
backup() {
    dst="$dest/Backups/$stamp-$3/$2"
    mkdir -p "$dst"
    for part in saves storage settings.ini; do
        [ -e "$1/$part" ] && [ ! -e "$dst/$part" ] && { copy "$1/$part" "$dst/$part" || return 1; }
    done
    say "kept the other copy of $2 in $dst"
}

# True when controls.ini binds anything itself: the first run writes every line commented out.
customized() { grep -q -v -E '^[[:space:]]*(;|$)' "$1" 2>/dev/null; }

# Brings the data folder <src> into $dest. <label> names it in Backups/.
merge() {
    src=$1 label=$2
    for item in "$src"/* "$src"/.[!.]*; do
        [ -e "$item" ] || continue
        name=$(basename "$item")
        case "$name" in .copying-*|Backups|.DS_Store) continue ;; esac
        if [ ! -e "$dest/$name" ]; then
            copy "$item" "$dest/$name" || return 1
            continue
        fi
        if [ "$name" = controls.ini ]; then
            # Keep the folder's own keys; take the source's only when the folder's are the untouched template.
            if customized "$item" && ! customized "$dest/$name"; then
                mkdir -p "$dest/Backups/$stamp-$label"
                mv "$dest/$name" "$dest/Backups/$stamp-$label/controls.ini.replaced"
                copy "$item" "$dest/$name" || return 1
            elif customized "$item" && ! cmp -s "$item" "$dest/$name"; then
                mkdir -p "$dest/Backups/$stamp-$label"
                cp -p "$item" "$dest/Backups/$stamp-$label/controls.ini"
            fi
            continue
        fi
        [ -d "$item/saves" ] || continue  # A title's folder; anything else already there stays.
        s=$(newest "$item")
        [ "$s" -gt 0 ] || continue
        diff -rq "$item/saves" "$dest/$name/saves" >/dev/null 2>&1 && continue
        d=$(newest "$dest/$name")
        if [ "$s" -gt "$d" ]; then
            # The source has the newer saves: the folder's copy moves to Backups/ and the source's takes its place.
            mkdir -p "$dest/Backups/$stamp-before-$label"
            mv "$dest/$name" "$dest/Backups/$stamp-before-$label/$name"
            if ! copy "$item" "$dest/$name"; then
                mv "$dest/Backups/$stamp-before-$label/$name" "$dest/$name"
                return 1
            fi
            [ "$d" -gt 0 ] && say "$name: newer saves from $label; the older ones are in $dest/Backups/$stamp-before-$label/$name"
        else
            backup "$item" "$name" "$label" || return 1
        fi
    done
    return 0
}

# The winmac data folders of every Wine prefix this checkout or the shared ARM64 cache has, the current one too.
prefixes() {
    root=$(cd "$(dirname "$0")/../.." && pwd -P)
    for pfx in "$root"/target/wineprefix-play "$root"/target/wineprefix-arm64-play \
               "$root"/target/wineprefix-arm64-play-crossarch \
               "$HOME"/Library/Caches/winmac-macos-arm64/target/wineprefix-arm64-play \
               "$HOME"/Library/Caches/winmac-macos-arm64/target/wineprefix-arm64-play-crossarch \
               ${WINEPREFIX:+"$WINEPREFIX"}; do
        for data in "$pfx"/drive_c/users/*/AppData/Local/winmac/data; do
            [ -d "$data" ] || continue
            case "$data" in */users/Public/*) continue ;; esac
            (cd "$data" && pwd -P)
        done
    done | awk '!seen[$0]++'
}

# Brings in what was saved in the data folder of a test session. Saves and the title's own storage alone: the F10
# settings and controls of a test are not yours. Nothing is deleted; not while the title runs, which writes there.
bring() {
    dest=$(folder); src=$1; found=0
    mkdir -p "$dest"
    dest=$(cd "$dest" && pwd -P)
    case "$src/" in "$dest"/*) say "$src is in the saves folder already"; return 1 ;; esac
    for item in "$src"/*; do
        [ -d "$item/saves" ] || continue
        s=$(newest "$item"); [ "$s" -gt 0 ] || continue
        found=1
        name=$(basename "$item")
        d=$(newest "$dest/$name")
        if diff -rq "$item/saves" "$dest/$name/saves" >/dev/null 2>&1; then say "$name: these are your saves already"; continue; fi
        if [ "$s" -le "$d" ]; then
            say "$name: yours are newer ($(date -r "$d" '+%d %b %H:%M') against $(date -r "$s" '+%d %b %H:%M')); nothing was changed"
            return 1
        fi
        new="$dest/.bringing-$$-$name"; old="$dest/Backups/$stamp-before-$(basename "$src")"
        rm -rf "$new"; mkdir -p "$new"
        for part in "$dest/$name"/*; do
            case "$(basename "$part")" in saves|storage) continue ;; esac
            [ ! -e "$part" ] || copy "$part" "$new/$(basename "$part")" || { rm -rf "$new"; return 1; }
        done
        for part in saves storage; do
            [ ! -e "$item/$part" ] || copy "$item/$part" "$new/$part" || { rm -rf "$new"; return 1; }
        done
        diff -rq "$item/saves" "$new/saves" >/dev/null || { rm -rf "$new"; say "the copy differs; nothing was changed"; return 1; }
        if [ -e "$dest/$name" ]; then mkdir -p "$old"; mv "$dest/$name" "$old/$name" || { rm -rf "$new"; return 1; }; fi
        if ! mv "$new" "$dest/$name"; then
            [ ! -e "$old/$name" ] || mv "$old/$name" "$dest/$name"
            return 1
        fi
        say "$name: your saves are now those of $(date -r "$s" '+%d %b %H:%M')"
        [ ! -e "$old/$name" ] || say "the ones before are in $old/$name"
    done
    [ "$found" = 1 ] || { say "no saves in $src"; return 1; }
}

# What a kept copy holds of a title.
parts="saves storage settings.ini"

# True when the title folders <a> and <b> hold the same of those parts.
same() {
    for part in $parts; do
        if [ -e "$1/$part" ] || [ -e "$2/$part" ]; then diff -rq "$1/$part" "$2/$part" >/dev/null 2>&1 || return 1; fi
    done
}

# The newest copy of label <label> that has the title <name>, or nothing.
kept() { find "$dest/Backups" -maxdepth 2 -path "*-before-$1/$2" -type d 2>/dev/null | sort | tail -n 1; }

keep() {
    dest=$(folder)
    [ -d "$dest" ] || return 0
    dest=$(cd "$dest" && pwd -P)
    for item in "$dest"/*; do
        [ -d "$item/saves" ] || continue
        name=$(basename "$item"); last=$(kept "$1" "$name")
        [ -z "$last" ] || ! same "$item" "$last" || continue
        to="$dest/Backups/$stamp-before-$1/$name"
        mkdir -p "$to"
        for part in $parts; do
            [ ! -e "$item/$part" ] || [ -e "$to/$part" ] || copy "$item/$part" "$to/$part" || return 1
        done
        same "$item" "$to" || { say "the copy of $name differs from the saves"; return 1; }
        say "$name: a copy of your saves is in $to"
    done
}

back() {
    dest=$(folder); dest=$(cd "$dest" && pwd -P); found=0
    if [ -n "$1" ]; then from=$(cd "$1" && pwd -P); else from=$(find "$dest/Backups" -maxdepth 1 -name '*-before-arm64' -type d 2>/dev/null | sort | tail -n 1); fi
    [ -n "$from" ] || { say "no kept copy in $dest/Backups"; return 1; }
    for item in "$from"/*; do
        [ -d "$item/saves" ] || continue
        found=1; name=$(basename "$item")
        if same "$item" "$dest/$name"; then say "$name: these are your saves already"; continue; fi
        new="$dest/.bringing-$$-$name"; old="$dest/Backups/$stamp-before-back"
        rm -rf "$new"; mkdir -p "$new"
        for part in "$dest/$name"/*; do
            case " $parts " in *" $(basename "$part") "*) continue ;; esac
            [ ! -e "$part" ] || copy "$part" "$new/$(basename "$part")" || { rm -rf "$new"; return 1; }
        done
        for part in $parts; do
            [ ! -e "$item/$part" ] || copy "$item/$part" "$new/$part" || { rm -rf "$new"; return 1; }
        done
        same "$item" "$new" || { rm -rf "$new"; say "the copy differs; nothing was changed"; return 1; }
        if [ -e "$dest/$name" ]; then mkdir -p "$old"; mv "$dest/$name" "$old/$name" || { rm -rf "$new"; return 1; }; fi
        if ! mv "$new" "$dest/$name"; then
            [ ! -e "$old/$name" ] || mv "$old/$name" "$dest/$name"
            return 1
        fi
        say "$name: your saves are those of $(basename "$from") again; the ones since are in $old/$name"
    done
    [ "$found" = 1 ] || { say "no saves in $from"; return 1; }
}

lock() {
    mkdir -p "$support"
    i=0
    until mkdir "$support/.lock" 2>/dev/null; do
        # A lock left by a killed run.
        if [ -n "$(find "$support/.lock" -maxdepth 0 -mmin +10 2>/dev/null)" ]; then rmdir "$support/.lock" 2>/dev/null || true; fi
        i=$((i + 1))
        [ "$i" -le 30 ] || { say "another WinMac is moving saves; try again"; exit 1; }
        sleep 1
    done
    trap 'rmdir "$support/.lock" 2>/dev/null || true' EXIT
}

prepare() {
    dest=$(folder)
    mkdir -p "$dest"
    dest=$(cd "$dest" && pwd -P)
    touch "$imported"
    list=$(prefixes)
    while IFS= read -r data; do
        [ -n "$data" ] && [ "$data" != "$dest" ] || continue
        grep -Fxq "$data" "$imported" && continue
        label=$(printf '%s' "$data" | sed -E 's#.*/(wineprefix[^/]*)/drive_c/users/([^/]*)/.*#\1-\2#; s#[^A-Za-z0-9._-]#_#g')
        if ! merge "$data" "$label"; then
            say "could not copy the saves of $data; left them there"
            return 1
        fi
        printf '%s\n' "$data" >> "$imported"
        say "brought in the saves of $data (left in place as they were)"
    done <<EOF
$list
EOF
}

case "${1:-}" in
    path) folder ;;
    prepare)
        lock
        prepare
        folder
        ;;
    bring)
        [ $# -eq 2 ] && [ -d "$2" ] || { echo "usage: $0 bring <data folder of a session>" >&2; exit 2; }
        ! pgrep -qf 'winmac\.exe' || { say "the title is running: quit it first"; exit 1; }
        lock
        bring "$(cd "$2" && pwd -P)" || exit 1
        folder
        ;;
    keep)
        case "${2:-}" in ''|*[!A-Za-z0-9_-]*) echo "usage: $0 keep <label>" >&2; exit 2 ;; esac
        lock
        keep "$2"
        ;;
    back)
        [ $# -le 2 ] && { [ $# -eq 1 ] || [ -d "$2" ]; } || { echo "usage: $0 back [<folder in Backups>]" >&2; exit 2; }
        ! pgrep -qf 'winmac\.exe' || { say "the title is running: quit it first"; exit 1; }
        lock
        back "${2:-}" || exit 1
        folder
        ;;
    set|reset)
        if [ "$1" = set ]; then
            [ $# -eq 2 ] || { echo "usage: $0 set <folder>" >&2; exit 2; }
            case "$2" in /*) new=$2 ;; *) new="$PWD/$2" ;; esac
        else
            new="$support/Saves"
        fi
        lock
        prepare
        old=$(folder)
        mkdir -p "$new"
        new=$(cd "$new" && pwd -P)
        old=$(cd "$old" && pwd -P)
        case "$new/" in "$old"/*) [ "$new" = "$old" ] || { say "choose a folder outside the current saves folder"; exit 1; } ;; esac
        case "$old/" in "$new"/*) [ "$new" = "$old" ] || { say "choose a folder that is not around the current saves folder"; exit 1; } ;; esac
        if [ "$new" != "$old" ]; then
            dest=$new
            merge "$old" "previous-folder" || { say "could not copy into $new; still using $old"; exit 1; }
            say "copied $old into $new; the old folder is left as it was"
        fi
        if [ "$new" = "$(cd "$support" && pwd -P)/Saves" ]; then rm -f "$pointer"; else printf '%s\n' "$new" > "$pointer"; fi
        folder
        ;;
    *)
        sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//' >&2
        exit 2
        ;;
esac
