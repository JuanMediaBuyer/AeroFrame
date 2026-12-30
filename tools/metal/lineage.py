#!/usr/bin/env python3
"""Reads the files `WINMAC_METAL_LINEAGE` writes (crates/winmac-gpu/src/metal/lineage.rs): which programs' results reach the
picture, and which end in nothing.

    python3 tools/metal/lineage.py bench-logs/<name>.lineage.1 [--log bench-logs/<name>.log] [--of <program>] [--all]

--log   takes the programs' names and GPU times from that run's log (WINMAC_PROGRAM_NAMES=1, WINMAC_METAL_GPU_TIMES=2)
--of    one program (a part of its name or hash): what it reads and from whom, what it writes and for whom
--all   every program with where its results go, not those alone that end in nothing
--heaps-apart   a read of a buffer of 64 MB or more (a shared heap handed over whole, for a program that picks from it by
        address) links nobody: it covers everything that lies in it. A program that ends in nothing only this way may be
        read through it: look at the reader's code

A program reaches the picture when something it wrote is read, before other work takes the memory for something else, by a
program that reaches it. That is worked out for programs, not single dispatches, over all the frames of the file, so what
one frame leaves for the next counts. It also names the programs that do again what an earlier frame's run did, on unchanged inputs. What this cannot see, and says:
  buffer   the program writes a buffer no GPU work reads: the title's CPU may read it
  bindless a program that picks descriptors or addresses by number runs after it and might read it
Where a program was left out, it names those that read what it would have written and nothing else wrote.
"""
import argparse, collections, re, sys

BITS = {**dict.fromkeys(range(1, 5), 128), **dict.fromkeys(range(5, 9), 96), **dict.fromkeys(range(9, 23), 64), **dict.fromkeys(range(23, 48), 32),
        **dict.fromkeys(range(48, 60), 16), **dict.fromkeys(range(60, 66), 8), 66: 1, 67: 32, **dict.fromkeys((70, 71, 72, 79, 80, 81), 4),
        **dict.fromkeys((73, 74, 75, 76, 77, 78, 82, 83, 84, 94, 95, 96, 97, 98, 99), 8), **dict.fromkeys((85, 86), 16), **dict.fromkeys(range(87, 94), 32)}


HEAP = 64 << 20


class Place:
    """One access: `key` is the resource, `at`..`end` its memory, `slot` the table place it was named by."""
    __slots__ = ("key", "at", "end", "buffer", "view", "slot", "texture", "held")

    def __init__(self, text):
        text, _, self.texture = text.partition("#")
        text, _, self.slot = text.partition("@")
        res, _, self.view = text.partition("=")
        res, _, self.held = res.partition("~")
        self.buffer = "+" in res
        if self.buffer:
            at, size = res.split("+")
            self.at, size = int(at, 16), int(size, 16)
            self.key = (self.at, "buffer")
        else:
            at, shape = res.split(":")
            self.at = int(at, 16)
            self.key = (self.at, shape)
            dims, rest = shape.split("/")
            mips, fmt = map(int, rest.split(","))
            w, h, d = map(int, dims.split("x"))
            size = w * h * d * BITS.get(fmt, 128) // 8
            # Smaller levels, and the layout's 64 KB blocks.
            size = (size * 4 // 3 if mips > 1 else size) + 65535 & ~65535
        self.end = self.at + max(size, 1)

    def name(self):
        return "%x %s" % (self.at, "buffer of %d" % (self.end - self.at) if self.buffer else self.key[1])


class Event:
    __slots__ = ("kind", "who", "groups", "flags", "reads", "writes", "frame", "n", "values")


def parse(lines, places=None, heaps=True):
    places, frame, n = {} if places is None else places, 0, 0
    for line in lines:
        f = line.rstrip("\r\n").split("\t")
        if f[0] == "F":
            frame += 1
        if f[0] not in "CDXP" or not f[0]:
            continue
        e = Event()
        e.kind, e.who, e.frame, e.n = f[0], f[1], frame, n
        n += 1
        head = {"C": 4, "D": 4}.get(f[0], 2)
        e.groups, e.flags = (f[2], f[3]) if head == 4 else ("", "")
        of = lambda what: [p for p in (places.get(x[2:]) or places.setdefault(x[2:], Place(x[2:])) for x in f[head:] if x.startswith(what))
                           if p.at >= 0x10000]  # a null descriptor is no place
        e.reads, e.writes = of("R "), of("W ")
        if not heaps:
            e.reads = [p for p in e.reads if not p.buffer or p.end - p.at < HEAP]
        e.values = next((x[2:] for x in f[head:] if x.startswith("V ")), None)
        yield e


def graph(events):
    """Program -> {reader: resources}, the programs that write a buffer nobody reads, and what is shown."""
    cells = collections.defaultdict(dict)  # 1 MiB of memory -> {resource: [at, end, writers]}
    edges = collections.defaultdict(lambda: collections.defaultdict(set))
    wrote, read, shown, handles = {}, set(), set(), {}

    def cell(p):
        first, last = p.at >> 20, p.end - 1 >> 20
        return range(first, last + 1)

    for e in events:
        if e.kind == "P":
            shown.add(e.who)
            continue
        if "skipped" in e.flags:
            continue
        seen = {}
        # What it writes it may read too, where that is still the same resource; a copy or a clear does not.
        both = e.writes if e.kind != "X" or e.who.startswith(("ambient air", "ambient cloth", "ambient hold")) else []
        for p, written in [(p, False) for p in e.reads] + [(p, True) for p in both]:
            for c in cell(p):
                for key, (at, end, writers) in cells[c].items():
                    if at < p.end and p.at < end and (not written or key == p.key or p.buffer and key[1] == "buffer"):
                        seen[key] = writers
        for key, writers in seen.items():
            for w in writers:
                if w != e.who:
                    edges[w][e.who].add(key)
                    read.add((w, key))
        for p in e.writes:
            wrote.setdefault((e.who, p.key), p)
            if p.texture:
                handles.setdefault(p.texture, set()).add(e.who)
            whole = e.who in ("clear target", "copy whole")
            found = None
            for c in cell(p):
                for key in list(cells[c]):
                    at, end, writers = cells[c][key]
                    if key == p.key:
                        found = writers
                    elif p.at <= at and end <= p.end and not p.buffer:
                        del cells[c][key]  # the memory is another resource's now
            writers = {} if found is None or whole else found
            writers[e.who] = e.n
            for c in cell(p):
                old = cells[c].get(p.key)
                cells[c][p.key] = (p.at, max(p.end, old[1] if old else 0), writers)
    ends = {who for (who, key), p in wrote.items() if p.buffer and (who, key) not in read}
    live = set().union(*(handles.get(t, set()) for t in shown)) if shown else set()
    return edges, wrote, ends, live


def gaps(events):
    """(program left out, program that ran) -> resources the second read as the first would have left them."""
    cells = collections.defaultdict(dict)  # 1 MiB of memory -> {resource: [at, end, who]}
    found = collections.defaultdict(set)
    for e in events:
        if e.kind == "P":
            continue
        out = "skipped" in e.flags
        for p in e.reads if not out else []:
            if p.buffer and p.end - p.at >= HEAP:
                continue
            for c in range(p.at >> 20, (p.end - 1 >> 20) + 1):
                for key, (at, end, who) in cells[c].items():
                    if at < p.end and p.at < end and who != e.who:
                        found[who, e.who].add(key)
        for p in e.writes:
            for c in range(p.at >> 20, (p.end - 1 >> 20) + 1):
                for key in [k for k, (at, end, _) in cells[c].items() if at < p.end and p.at < end]:
                    del cells[c][key]
                if out:
                    cells[c][p.key] = (p.at, p.end, e.who)
    return found


def reach(edges, live):
    back = collections.defaultdict(set)
    for w, readers in edges.items():
        for r in readers:
            back[r].add(w)
    todo, live = list(live), set(live)
    while todo:
        for w in back[todo.pop()]:
            if w not in live:
                live.add(w)
                todo.append(w)
    return live


def repeats(events):
    """Program -> [runs, runs that did again what an earlier frame's had done, those of them that rest on something unseen].

    The same again: the same groups, root constants, buffers with the same bytes in them and images nothing has written
    since, into places nothing else has written since. What such a run writes is no change, so chains of them are found.
    A program that adds to what it finds in its target looks the same."""
    last = {}  # resource -> number of its last write, and by which dispatch
    cells = collections.defaultdict(dict)  # 1 MiB of memory -> {resource: (at, end)}
    doubtful = set()  # resources whose last writer's sameness rests on something unseen
    before, found = {}, collections.defaultdict(lambda: [0, 0, 0])

    def newest(p, but=None):
        n = -1
        for c in range(p.at >> 20, (p.end - 1 >> 20) + 1):
            for key, (at, end) in cells[c].items():
                if at < p.end and p.at < end and last[key][1] != but:
                    n = max(n, last[key][0])
        return n

    for e in events:
        if e.kind == "P" or "skipped" in e.flags:
            continue
        me, same = None, False
        if e.kind == "C" and e.values is not None:
            me = (e.who, e.groups, e.values, tuple((p.key, p.end, p.view, p.slot, p.held) for p in e.reads),
                  tuple((p.key, p.end, p.view, p.slot) for p in e.writes))
            count = found[e.who]
            count[0] += 1
            was = before.get(me)
            same = was is not None and was[0] < e.frame and all(newest(p) <= was[1] for p in e.reads) and all(newest(p, me) <= was[1] for p in e.writes)
            if same:
                unsure = bool(set("mhMH?") & set(e.flags)) or e.groups == "indirect" or any(
                    p.key in doubtful or p.buffer and (not p.held or p.held[-1] in "!?") for p in e.reads)
                count[1] += 1
                count[2] += unsure
                (doubtful.update if unsure else doubtful.difference_update)(p.key for p in e.writes)
            before[me] = (e.frame, e.n)
        for p in () if same else e.writes:
            doubtful.discard(p.key)
            last[p.key] = (e.n, me)
            for c in range(p.at >> 20, (p.end - 1 >> 20) + 1):
                cells[c][p.key] = (p.at, max(p.end, cells[c].get(p.key, (0, 0))[1]))
    return found


def times(path):
    names, pipes, ms, frames = {}, {}, collections.Counter(), []
    on = False
    for line in open(path, errors="replace"):
        line = re.sub(r"\x1b\[[0-9;]*m", "", line)
        if m := re.search(r'program first seen stage="\w+" hash="([0-9a-f]+)" program=(\S+)', line):
            names[m[1]] = m[2]
        elif m := re.search(r"compute pipeline made handle=(\S+) shaders=\[compute ([0-9a-f]+)\]", line):
            pipes[int(m[1].strip('"'), 0)] = m[2]
        elif "GPU_TIMES=2) starts" in line:
            on = True
        elif "GPU_TIMES=2) ends" in line:
            on = False
        elif m := re.search(r"by pipeline (0x[0-9a-f]+): ([\d.]+) ms in", line):
            ms[pipes.get(int(m[1], 16), m[1])] += float(m[2])
        elif on and (m := re.search(r"metal frame summary frame=(\d+)", line)):
            frames.append(int(m[1]))
    n = frames[-1] - frames[0] if len(frames) > 1 else 0
    return names, {h: v / n for h, v in ms.items()} if n else {}


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("files", nargs="+")
    a.add_argument("--log")
    a.add_argument("--of")
    a.add_argument("--all", action="store_true")
    a.add_argument("--heaps-apart", action="store_true")
    o = a.parse_args()
    names, ms = times(o.log) if o.log else ({}, {})
    name = lambda who: "+".join(names.get(h, h) for h in who.split("+"))
    ended, seen_in, spent = collections.Counter(), collections.Counter(), {}
    for path in o.files:
        events = list(parse(open(path), heaps=not o.heaps_apart))
        # The lists of the first two frames were recorded before the notes began.
        kept = [e for e in events if e.frame > 2]
        edges, wrote, ends, shown = graph(kept)
        live = reach(edges, shown)
        runs = collections.Counter(e.who for e in kept if e.kind == "C" and "skipped" not in e.flags)
        frames = max((e.frame for e in kept), default=2) - 2
        loose = {e.who for e in kept if set("mh?") & set(e.flags) and "skipped" not in e.flags}
        print("%s: %d events in %d frames, %d compute programs, %d shown target(s)" % (path, len(kept), frames, len(runs), len(shown)))
        if not shown:
            print("  nothing is known to be shown: a present's texture was no draw's target; every program looks unread")
        again = repeats(kept)
        same = sorted((w for w in again if again[w][1] * 2 >= again[w][0]), key=lambda w: -ms.get(w, 0.0))
        for who in same:
            n, twice, unsure = again[who]
            sure = "" if not unsure else "bindless or a size not known"
            print("  %6.3f ms  the same again in %d of %d runs  %-60s %s" % (ms.get(who, 0.0), twice, n, name(who)[:60], sure))
        firm = [w for w in same if not again[w][2]]
        print("  work done again on unchanged inputs: %d programs, %.2f ms a frame; seen whole: %d, %.2f ms" % (
            len(same), sum(ms.get(w, 0.0) for w in same), len(firm), sum(ms.get(w, 0.0) for w in firm)))
        print("  left out already: %d dispatches a frame" % (sum("skipped" in e.flags for e in kept) / max(frames, 1)))
        for (who, reader), keys in sorted(gaps(kept).items()):
            print("  READ THOUGH LEFT OUT: %s reads %s of %s" % (name(reader)[:60], ", ".join("%x %s" % k for k in sorted(keys, key=str)[:3]), name(who)[:60]))
        if o.of:
            for who in sorted(set(runs) | set(edges)):
                if o.of not in who and o.of not in name(who):
                    continue
                print("\n%s (%s), %.1f a frame, %s" % (name(who), who, runs[who] / max(frames, 1), "reaches the picture" if who in live else "ENDS IN NOTHING"))
                for (w, key), p in wrote.items():
                    if w == who:
                        print("  writes %s [%s]  for %s" % (p.name(), p.slot, ", ".join(sorted(name(r) + ("" if r in live else " (ends)") for r, k in edges[who].items() if key in k)) or "nobody"))
                for w, readers in edges.items():
                    if who in readers:
                        print("  reads what %s wrote: %s" % (name(w), ", ".join("%x %s" % k for k in sorted(readers[who], key=str)[:4])))
            continue
        for who in runs:
            seen_in[who] += 1
            spent[who] = ms.get(who, 0.0)
            if o.all or who not in live:
                ended[who] += who not in live
                note = [w for w, on in (("buffer", who in ends), ("bindless", who in loose)) if on]
                to = sorted(edges[who], key=lambda r: -len(edges[who][r]))[:4]
                print("  %6.3f ms %6.1f a frame  %-60s %-15s %s -> %s" % (spent[who], runs[who] / max(frames, 1), name(who)[:60], ",".join(note), "" if who in live else "ENDS", ", ".join(name(r)[:36] for r in to) or "nobody"))
    if not o.of:
        always = [w for w in ended if ended[w] == len(o.files) and seen_in[w]]
        print("ends in nothing in every file: %d programs, %.2f ms a frame of the profiled time" % (len(always), sum(spent[w] for w in always)))


if __name__ == "__main__":
    main()
