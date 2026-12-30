#!/bin/sh
# tools/macos/saves-folder.sh: Rosetta 2 and native ARM64 prefixes share one saves folder, and no save is lost on the
# way: the newest copy is used, every other copy that differs is kept in Backups/, a prefix's own copy stays.
set -eu
repo=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(cd "$(mktemp -d "${TMPDIR:-/tmp}/saves folder.XXXXXX")" && pwd -P)  # A space, as in Application Support.
trap 'rm -rf "$work"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

root="$work/check out"
mkdir -p "$root/tools/macos"
cp "$repo/tools/macos/saves-folder.sh" "$root/tools/macos/"
export HOME="$work/home"
support="$HOME/Library/Application Support/WinMac"
run() { sh "$root/tools/macos/saves-folder.sh" "$@" 2>>"$work/log"; }

data() { echo "$root/target/$1/drive_c/users/$2/AppData/Local/winmac/data"; }
rosetta=$(data wineprefix-play crossover)
arm=$(data wineprefix-arm64-play-crossarch "$(id -un)")
# save <data dir> <slot> <text> <touch time>
save() {
    mkdir -p "$1/7952987A/saves/0009/$2"
    printf '%s' "$3" > "$1/7952987A/saves/0009/$2/0"
    touch -t "$4" "$1/7952987A/saves/0009/$2/0"
}
template='; jump = SPACE
; sprint = SHIFT
'

# 1. Saves only under Rosetta, an ARM64 prefix that started with none (what players hit): the folder gets Rosetta's.
save "$rosetta" slot1 rosetta-progress 202612191656
printf 'upscaler = temporal\n' > "$rosetta/7952987A/settings.ini"
printf '%sreload = C\n' "$template" > "$rosetta/controls.ini"
mkdir -p "$arm/7952987A/saves/0009" "$arm/7952987A/temp"
printf 'upscaler = fsr4\n' > "$arm/7952987A/settings.ini"
printf '%s' "$template" > "$arm/controls.ini"
touch -t 202612192042 "$arm/controls.ini"
folder=$(run prepare)
[ "$folder" = "$support/Saves" ] || fail "default folder is $folder"
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = rosetta-progress ] || fail "Rosetta saves not brought in"
grep -q temporal "$folder/7952987A/settings.ini" || fail "settings did not follow the saves"
grep -q '^reload = C' "$folder/controls.ini" || fail "customized controls replaced by the template"
[ "$(cat "$rosetta/7952987A/saves/0009/slot1/0")" = rosetta-progress ] || fail "Rosetta prefix changed"
[ -d "$arm/7952987A" ] || fail "ARM64 prefix changed"
[ "$(run path)" = "$folder" ] || fail "path differs from prepare"

# 2. A prefix is brought in once: its old saves never replace what was played since.
save "$folder" slot1 played-later 202612200900
touch -t 202612210000 "$rosetta/7952987A/saves/0009/slot1/0"
run prepare >/dev/null
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = played-later ] || fail "a prefix was brought in twice"

# 3. A new prefix with newer saves wins; the folder's copy goes to Backups/.
fex=$(data wineprefix-arm64-play "$(id -un)")
save "$fex" slot1 fex-newest 202612221200
run prepare >/dev/null
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = fex-newest ] || fail "newer saves not used"
find "$folder/Backups" -path '*before-wineprefix-arm64-play-*/7952987A/saves/0009/slot1/0' -exec grep -l played-later {} + | grep -q . \
    || fail "the replaced saves were not kept"

# 4. A new prefix with older saves: the folder keeps its own; the prefix's copy is kept in Backups/.
other="$root/other prefix"
mkdir -p "$other/drive_c/users/crossover/AppData/Local/winmac/data"
save "$other/drive_c/users/crossover/AppData/Local/winmac/data" slot1 old-elsewhere 202612010000
WINEPREFIX="$other" run prepare >/dev/null
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = fex-newest ] || fail "older saves replaced newer ones"
find "$folder/Backups" -name 0 -exec grep -l old-elsewhere {} + | grep -q . || fail "older saves were not kept"

# 5. Identical saves (a cloned prefix) add no backup.
before=$(find "$folder/Backups" -type f | wc -l)
clone="$root/clone"
mkdir -p "$clone/drive_c/users/crossover/AppData/Local/winmac"
cp -Rp "$folder" "$clone/drive_c/users/crossover/AppData/Local/winmac/data"
rm -rf "$clone/drive_c/users/crossover/AppData/Local/winmac/data/Backups"
WINEPREFIX="$clone" run prepare >/dev/null
[ "$(find "$folder/Backups" -type f | wc -l)" = "$before" ] || fail "identical saves were backed up"

# 6. set copies into another folder, keeps the old one and is remembered; reset goes back without losing anything.
moved="$work/External Drive/WinMac Saves"
[ "$(run set "$moved")" = "$moved" ] || fail "set did not print the new folder"
[ "$(run path)" = "$moved" ] || fail "the new folder was not remembered"
[ "$(cat "$moved/7952987A/saves/0009/slot1/0")" = fex-newest ] || fail "saves not copied to the new folder"
[ -f "$folder/7952987A/saves/0009/slot1/0" ] || fail "the old folder was emptied"
save "$moved" slot2 on-the-drive 202612230000
[ "$(run reset)" = "$folder" ] || fail "reset did not go back"
[ ! -e "$support/saves-folder" ] || fail "reset left the pointer"
[ "$(cat "$folder/7952987A/saves/0009/slot2/0")" = on-the-drive ] || fail "reset lost saves made in the other folder"
run set "$folder/inside" >/dev/null 2>&1 && fail "accepted a folder inside the saves folder"

# 7. A folder that cannot be written is refused; nothing is recorded.
mkdir -p "$work/locked"; chmod 500 "$work/locked"
run set "$work/locked/x" >/dev/null 2>&1 && fail "set into an unwritable folder succeeded"
[ "$(run path)" = "$folder" ] || fail "a failed set changed the folder"
chmod 700 "$work/locked"

# 8. bring: a test session's newer saves become your own, with your own settings; yours before are kept; older ones and
# a second time change nothing; the session's folder stays as it was.
test_run="$work/bench data/eval-1"
save "$test_run" slot1 four-hours 202612240213
mkdir -p "$test_run/7952987A/storage"; echo session > "$test_run/7952987A/storage/settings.xml"
printf 'upscaler = default\n' > "$test_run/7952987A/settings.ini"
printf 'upscaler = mine\n' > "$folder/7952987A/settings.ini"
if pgrep -qf 'winmac\.exe'; then echo "saves folder: ok (bring left out: the title is running)"; exit 0; fi
[ "$(run bring "$test_run")" = "$folder" ] || fail "bring did not print the folder"
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "the session's saves were not brought in"
[ ! -e "$folder/7952987A/saves/0009/slot2" ] || fail "bring mixed two games"
[ "$(cat "$folder/7952987A/storage/settings.xml")" = session ] || fail "the title's storage did not follow"
grep -q mine "$folder/7952987A/settings.ini" || fail "bring replaced the player's settings"
[ "$(cat "$folder"/Backups/*-before-eval-1/7952987A/saves/0009/slot1/0)" = fex-newest ] || fail "the saves before bring were not kept"
[ "$(cat "$test_run/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "bring changed the session's folder"
run bring "$test_run" >/dev/null || fail "bringing the same saves again failed"
save "$work/older" slot1 long-ago 202611010000
run bring "$work/older" >/dev/null && fail "bring took older saves"
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "a refused bring changed the saves"
run bring "$folder/Backups" >/dev/null && fail "bring took a folder inside the saves folder"
run prepare >/dev/null
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "the next start did not keep what was brought in"
[ -z "$(find "$folder" -maxdepth 1 -name '.bringing-*')" ] || fail "bring left a half-made copy"

# 9. keep: a copy before each start of the other runtime, none when nothing changed since; back puts it in place again,
# keeps what was played since and leaves the copy where it was.
[ -z "$(run keep arm64)" ] || fail "keep printed something for the caller"
one=$(find "$folder/Backups" -maxdepth 1 -name '*-before-arm64' | wc -l | tr -d ' '); [ "$one" = 1 ] || fail "keep made $one copies"
kept=$(find "$folder/Backups" -maxdepth 1 -name '*-before-arm64')
[ "$(cat "$kept/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "the kept copy lacks the saves"
grep -q mine "$kept/7952987A/settings.ini" || fail "the kept copy lacks the settings"
sleep 1; run keep arm64
[ "$(find "$folder/Backups" -maxdepth 1 -name '*-before-arm64' | wc -l | tr -d ' ')" = 1 ] || fail "the same saves were kept twice"
save "$folder" slot1 played-on-arm64 202612270900
[ "$(run back)" = "$folder" ] || fail "back did not print the folder"
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "back did not put the saves in place"
grep -q mine "$folder/7952987A/settings.ini" || fail "back lost the settings"
[ "$(cat "$folder"/Backups/*-before-back/7952987A/saves/0009/slot1/0)" = played-on-arm64 ] || fail "what was played since was not kept"
[ "$(cat "$kept/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "back moved the kept copy"
sleep 1; save "$folder" slot1 played-again 202612271000; run keep arm64
[ "$(find "$folder/Backups" -maxdepth 1 -name '*-before-arm64' | wc -l | tr -d ' ')" = 2 ] || fail "changed saves were not kept"
run back "$kept" >/dev/null || fail "back refused a named copy"
[ "$(cat "$folder/7952987A/saves/0009/slot1/0")" = four-hours ] || fail "back did not take the named copy"
run keep 'a/b' 2>/dev/null && fail "keep took a label with a slash"
run back "$folder/7952987A" >/dev/null 2>&1 && fail "back took a folder without a title in it"
chmod 500 "$folder/Backups"; save "$folder" slot1 newer 202612271100
run keep arm64 >/dev/null 2>&1 && { chmod 700 "$folder/Backups"; fail "keep said yes without a copy"; }
chmod 700 "$folder/Backups"
[ -z "$(find "$folder" -maxdepth 1 -name '.bringing-*')" ] || fail "back left a half-made copy"
echo "saves folder: ok"
