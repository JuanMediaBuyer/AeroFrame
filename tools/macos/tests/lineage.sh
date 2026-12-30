#!/bin/sh
# tools/metal/lineage.py on a made-up run: a chain that reaches the picture, one that ends in itself, memory taken for
# something else, a frame's image read in the next, a dispatch left out and a buffer nobody reads.
set -eu
here=$(cd "$(dirname "$0")/../../.." && pwd)
dir=$(mktemp -d "${TMPDIR:-/tmp}/lineage.XXXXXX"); trap 'rm -rf "$dir"' EXIT
python3 - "$dir/run.1" <<'P'
import sys
t = lambda at, w=864: "%x:%dx486x1/1,26" % (at, w)
one = ["C\tlight\t1x1x1\t\tW " + t(0x1000000), "C\tblur\t1x1x1\t\tR " + t(0x1000000) + "\tW " + t(0x2000000),
       "C\tprobe\t1x1x1\t\tR " + t(0x5000000) + "\tW " + t(0x3000000), "C\tkeep\t1x1x1\t\tR " + t(0x3000000) + "\tW " + t(0x5000000),
       "C\tgone\t0x0x0\tskipped\tR " + t(0x3000000) + "\tW " + t(0x2000000),
       # Its image's memory is taken by `other` before anything reads it.
       "C\tearly\t1x1x1\t\tW " + t(0x6000000), "C\tother\t1x1x1\t\tW " + t(0x6000000, 1000),
       "C\tcount\t1x1x1\t\tW 7000000+100",
       "C\tlast\t1x1x1\t\tR " + t(0x8000000) + "\tW " + t(0x9000000),
       "D\tvs+ps\tdraw\t\tR " + t(0x2000000) + "=26.4\tR " + t(0x6000000, 1000) + "\tR " + t(0x9000000) + "\tW a000000:1920x1080x1/1,87#ab",
       "C\thistory\t1x1x1\t\tR " + t(0x2000000) + "\tW " + t(0x8000000), "P\tab"]
open(sys.argv[1], "w").write("".join("F\t%d\nL\t%d\n%s\n" % (n, n, "\n".join(one)) for n in range(6)))
P
out=$(python3 "$here/tools/metal/lineage.py" "$dir/run.1")
ends=$(printf '%s\n' "$out" | awk '/ENDS ->/ {print $6}' | sort | tr '\n' ' ')
[ "$ends" = "count early keep probe " ] || { echo "ends: $ends"; printf '%s\n' "$out"; exit 1; }
printf '%s\n' "$out" | grep -q 'count .*buffer .*nobody' || { printf '%s\n' "$out"; exit 1; }
printf '%s\n' "$out" | grep -q 'left out already: 1 dispatches' || { printf '%s\n' "$out"; exit 1; }
python3 "$here/tools/metal/lineage.py" "$dir/run.1" --of blur | grep -q 'for history, vs+ps' || { echo "--of"; python3 "$here/tools/metal/lineage.py" "$dir/run.1" --of blur; exit 1; }
# The same work again: `lut` on the same numbers; `curve` on others each frame; `after` on an image written each frame.
python3 - "$dir/run.2" <<'P'
import sys
t = lambda at: "%x:%dx486x1/1,26" % (at, 864)
def one(n):
    return ["C\tlut\t1x1x1\t\tR b000000+40~aa@1.0\tW " + t(0x1000000) + "\tV 5", "C\tcurve\t1x1x1\t\tR b000100+40~%x@1.0\tW " % n + t(0x2000000) + "\tV 5",
            "C\tafter\t1x1x1\t\tR " + t(0x2000000) + "\tW " + t(0x3000000) + "\tV 5", "C\tloose\t1x1x1\tm\tR " + t(0x1000000) + "\tW " + t(0x4000000) + "\tV 5",
            # Another program writes its target too.
            "C\tshared\t1x1x1\t\tW " + t(0x5000000) + "\tV 5", "X\tclear\tW " + t(0x5000000)]
open(sys.argv[1], "w").write("".join("F\t%d\nL\t%d\n%s\n" % (n, n, "\n".join(one(n))) for n in range(8)))
P
out=$(python3 "$here/tools/metal/lineage.py" "$dir/run.2")
same=$(printf '%s\n' "$out" | awk '/the same again/ {print $11 ($12 ? "?" : "")}' | sort | tr '\n' ' ')
[ "$same" = "loose? lut " ] || { echo "same again: $same"; printf '%s\n' "$out"; exit 1; }
# A null descriptor links nobody; a shared heap read whole links what lies in it, and not with --heaps-apart; who reads
# what a program left out would have written is named, unless another wrote it since.
python3 - "$dir/run.3" <<'P'
import sys
t = lambda at: "%x:%dx486x1/1,26" % (at, 864)
one = ["C\tnull\t1x1x1\t\tW 0+0", "C\theaped\t1x1x1\t\tW 10100000+100", "C\tgone\t0x0x0\tskipped\tW " + t(0x1000000) + "\tW " + t(0x2000000),
       "C\tfills\t1x1x1\t\tW " + t(0x2000000), "D\tvs+ps\tdraw\t\tR 0+0\tR 10000000+8000000\tR " + t(0x1000000) + "\tR " + t(0x2000000) + "\tW a000000:1920x1080x1/1,87#ab", "P\tab"]
open(sys.argv[1], "w").write("".join("F\t%d\nL\t%d\n%s\n" % (n, n, "\n".join(one)) for n in range(6)))
P
ends() { python3 "$here/tools/metal/lineage.py" "$@" | awk '/ENDS ->/ {print $6}' | sort | tr '\n' ' '; }
[ "$(ends "$dir/run.3")|$(ends "$dir/run.3" --heaps-apart)" = "null |heaped null " ] || { ends "$dir/run.3"; ends "$dir/run.3" --heaps-apart; exit 1; }
left=$(python3 "$here/tools/metal/lineage.py" "$dir/run.3" | grep 'READ THOUGH LEFT OUT')
[ "$left" = "  READ THOUGH LEFT OUT: vs+ps reads 1000000 864x486x1/1,26 of gone" ] || { echo "$left"; exit 1; }
echo "lineage: ok"
