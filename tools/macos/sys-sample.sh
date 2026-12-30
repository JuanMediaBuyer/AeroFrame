# Sourced (bench.sh, evaluate.sh): `sample` prints, every ten seconds until it is stopped, what the Mac is doing beside
# the title: memory decompressed, swapped and paged in so far, the CPU's speed limit, and the busiest processes.
# And once a second what the memory did in it: a stall of a second is lost in ten. MiB; `wired` is all that is wired, so
# a drop of gigabytes in it is the GPU driver giving the title's memory up.
# With tools/metal/power-sample built ($power_sample), its lines too: the GPU's clock and power and each thread's energy.
# shellcheck shell=bash
seconds() {
    vm_stat 1 | perl -ne '
        BEGIN { $| = 1; $up = getppid; @names = () }
        exit if getppid != $up;
        if (/^\s*free\s/) { @names = split; next }
        next unless @names && /^\s*\d/;
        my @v = split; next if @v != @names;
        next unless $seen++; # the first line is since the Mac started
        my %v; @v{@names} = map { s/K$/000/r } @v;
        my @t = gmtime; my $mib = sub { int(($v{$_[0]} // 0) * 16384 / 1048576) };
        printf "-- %02d:%02d:%02d free=%d wired=%d pagein=%d decompressed=%d compressed=%d swapin=%d swapout=%d\n", @t[2, 1, 0],
            map { $mib->($_) } qw(free wired pageins dcomprs comprs swapins swapouts);
    '
}
sample() {
    seconds & local each=$! power='' of=''
    # A trap alone would have the signal handled and the loop go on.
    trap 'kill $each $power 2>/dev/null; exit 0' EXIT TERM INT
    echo "macOS $(sw_vers -productVersion); $(pmset -g | awk '/lowpowermode/ {print "low power mode " $2}'); $(pmset -g batt | head -1)"
    while sleep 10; do
        echo "== $(date -u +%H:%M:%S) $(sysctl -n vm.swapusage | awk '{print "swap_used=" $6}') $(vm_stat | awk -F'[:. ]+' '/Decompressions/ {d=$2} /Swapins/ {i=$2} /Swapouts/ {o=$2} /Pageins/ {p=$2} END {print "decompressed=" d " swapins=" i " swapouts=" o " pageins=" p}') thermal=$(pmset -g therm | awk '/CPU_Speed_Limit/ {print $3; f=1} END {if (!f) print 100}')"
        ps -Aro pid=,pcpu=,comm= | awk 'NR <= 5 {n = $3; for (i = 4; i <= NF; i++) n = n " " $i; sub(".*/", "", n); print "process", $1, $2, n}'
        pid="$(ps -Aro pid=,comm= | awk '/winmac.exe|game_scarlett/ {print $1; exit}')"
        if [ -n "$pid" ] && [ "$pid" != "$of" ] && [ -x "${power_sample:-}" ]; then
            [ -z "$power" ] || kill "$power" 2>/dev/null
            "$power_sample" 10 "$pid" 2>/dev/null & power=$!; of=$pid
        fi
        [ -z "$pid" ] || ps -M -p "$pid" 2>/dev/null | awk 'NR > 1 {c = NF >= 10 ? $4 : $2; if (c + 0 >= 5) {n++; s += c; if (c + 0 >= 60) h++}} END {printf "threads over 5%%: %d, over 60%%: %d, together %.0f%%\n", n, h, s}'
    done
}
