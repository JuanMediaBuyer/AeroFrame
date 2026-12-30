#!/usr/bin/env python3
"""Where the GPU time of a recorded frame goes, and what other versions of its shaders cost, without the title running.
For a .gputrace that WINMAC_METAL_TRACE wrote (docs/frame-trace.md); replays it with macOS 27's gpudebug.

    trace-ab.py costs <trace> [--names <file>] [--rows 40] [--save <file.json>]
    trace-ab.py ab <trace> <other trace> [...] [--rounds 5] [--names <file>] [--watch <program>] [--save <file.json>]
    trace-ab.py same <trace> <other trace> <path>...     compares what two traces leave in these resources
    trace-ab.py check <trace> [--sample 12] [--limit 900]  whether it is whole and replays the same twice; 0 if so
    trace-ab.py mend <trace> <new>                       a clone that replays without GPU faults (below)
    trace-ab.py keys <folder of .dxil> <names in> <names out>

`ab` takes traces made by tools/metal/trace-swap.py and measures them in turns (first to last, then last to first, and so
on), so that a GPU that warms up slows each alike. A difference counts only where it is larger than what a trace differs
from itself: give the unchanged trace twice (a clone: `cp -Rc`) to see that. A replay runs encoders one after another at
a fixed GPU clock state; its sum is not the title's frame time, its differences are the shaders' own.

gpudebug names no shaders for a frame as large as the title's (200 passes and more): `costs` and `ab` then go by the passes of its
timeline, each with its label, and a program's cost shows only where a pass holds little else.

The title's descriptors hold the ids Metal gave its textures. Apple's replay gives the same ids to those that were there when
the frame began, but others to the few made within it: shaders then read a texture that is not there, the GPU faults, and a
replay takes minutes or for ever. `mend` points those descriptors, in a clone, at a texture of the same description that was
there. Pictures of such a frame differ in those few textures; what it costs does not. The trace itself is only read.

<names> has a line `<key> <name>` per program. A key is the first 16 digits of the converted library's name in the
title's cache; `keys` makes them for containers named <program>.dxil, the names taken from lines `<program> <name>`."""
import argparse, array, collections, hashlib, json, os, re, signal, statistics, struct, subprocess, sys, time

TOOL = '/usr/bin/gpudebug'


class Replay:
    """One gpudebug session on a trace. One at a time: with three open every gpudebug command may wait for ever."""

    def __init__(self, trace):
        out = subprocess.run([TOOL, '-t', trace, '-c', 'status'], capture_output=True, text=True, timeout=600)
        found = re.search(r'Session (\d+) created', out.stdout + out.stderr)
        if not found:
            sys.exit(f'{trace}: gpudebug opened no session: {(out.stdout + out.stderr).strip()[:400]}')
        self.id, self.trace = found.group(1), trace

    def __enter__(self):
        return self

    def __exit__(self, *_):
        subprocess.run([TOOL, '--terminate', self.id], capture_output=True)

    def text(self, *commands, wait=900):
        args = [x for c in commands for x in ('-c', c)]
        return subprocess.run([TOOL, '-q', '-s', self.id, *args], capture_output=True, text=True, timeout=wait).stdout

    def rows(self, *commands, wait=900):
        """The JSON values that the commands print, one after another."""
        args = [x for c in commands for x in ('-c', c)]
        text = subprocess.run([TOOL, '-q', '--json', '-s', self.id, *args], capture_output=True, text=True, timeout=wait).stdout
        decoder, at, out = json.JSONDecoder(), 0, []
        while (at := text.find('{', at)) >= 0:
            try:
                value, at = decoder.raw_decode(text, at)
                out.append(value)
            except ValueError:
                at += 1
        return out

    def table(self, path):
        """The children of a node: [(name, [values])]; none until the replay has worked them out."""
        # `go` lists the first 20 only.
        found = [v['children'] for v in self.rows(f'go {path}', 'list --all') if 'children' in v]
        return listed(found[-1]) if found else []

    def profile(self, state, order):
        for tries in range(6):
            try:
                out = self.text(f'profile run --gpu-state {state} --exec {order}')
            except subprocess.TimeoutExpired:
                sys.exit(f'{self.trace}: the profile did not end within 15 minutes')
            # One profile at a time on the whole Mac; an ended session gives it back after some seconds.
            if 'Failed to start GPU profiling session' not in out:
                break
            time.sleep(5)
        if 'collected' not in out:
            sys.exit(f'{self.trace}: no profile: {out.strip()[-400:]}')
        for tries in range(60):
            shaders = self.table('/performance/shaders')
            if shaders:
                return shaders
            if tries >= 10 and self.table('/performance/timeline/encoders'):
                return []
            time.sleep(0.5)
        sys.exit(f'{self.trace}: the profile has no costs')

    def timeline(self):
        """What `measure` gives of a frame whose shaders gpudebug does not name: the frame's milliseconds and its passes."""
        said = ' '.join(self.text('go /performance', 'info timeline').split())
        found = re.search(r'GPU time:? *([\d.,]+) *(ns|µs|us|ms|s)\b', said)
        rows = [(n, (v[0] or '').strip('"'), milliseconds(v[3])) for n, v in self.table('/performance/timeline/encoders')]
        longest = max((ms for *_, ms in rows), default=0)
        total = milliseconds(' '.join(found.groups())) if found else longest
        # A pass without work is listed as long as the whole frame.
        took = lambda ms: ms if ms < 0.98 * total else 0.0
        return total, [(n, label, 0.0, [0.0, 0.0, took(ms)] if 'Render' not in label else [0.0, took(ms), 0.0]) for n, label, ms in rows]


def listed(children):
    """[(name, [five values])]: gpudebug leaves out the empty ones at a row's end (a render pass has no compute time)."""
    out = []
    for c in children:
        v = [x and x.get('value') for x in c.get('values') or []]
        out.append((c['name'], v + [None] * (5 - len(v))))
    return out


def number(text):
    found = re.match(r'\s*([\d.,]+)', text or '')
    return float(found.group(1).replace(',', '.')) if found else 0.0


def milliseconds(text):
    found = re.match(r'\s*([\d.,]+)\s*(ns|µs|us|ms|s)\b', str(text or ''))
    return number(found.group(1)) * {'ns': 1e-6, 'µs': 1e-3, 'us': 1e-3, 'ms': 1, 's': 1e3}[found.group(2)] if found else 0.0


def libraries_of(replay, pipelines):
    """{pipeline: [library labels]}, from each pipeline's own page."""
    out, todo = {}, sorted(pipelines)
    for at in range(0, len(todo), 200):
        part = todo[at:at + 200]
        for value in replay.rows(*[f'info {p}' for p in part]):
            text = ' '.join(str(v) for k, v in value.items() if k not in ('label', 'name'))
            out['@' + value.get('name', '?')] = re.findall(r'\(\S+ "([^"]*)"\)', text)
    return out


def measure(replay, state, order):
    """One profile: the frame's milliseconds, and each encoder's and shader's."""
    shaders = replay.profile(state, order)
    if not shaders:
        total, encoders = replay.timeline()
        return {'total': total, 'encoders': encoders, 'shaders': []}
    encoders = []
    for name, v in replay.table('/performance/encoders'):
        encoders.append((name, (v[0] or '').strip('"'), float(v[1] or 0), [number(x) for x in v[2:5]]))
    total = sum(sum(e[3]) for e in encoders)
    found = []
    for name, v in shaders:
        pipeline = (v[1] or '').split(' ')[0]
        found.append((re.sub(r'\d+$', '', name), v[0], pipeline, float(v[2] or 0), int(number(v[3]))))
    return {'total': total, 'encoders': encoders, 'shaders': found}


def by_program(sample, libraries, names):
    """{(stage, program): ms}. The replay gives each shader's share of the whole."""
    out = collections.Counter()
    for stage, function, pipeline, share, _ in sample['shaders']:
        # Only the bridge's converted libraries are labelled with a key; the others go by their function.
        labels = [x for x in libraries.get(pipeline, []) if re.fullmatch('[0-9a-f]{16}', x)]
        # A pipeline's libraries come in the order of its stages.
        at = 1 if stage.startswith('frag') and len(labels) > 1 else 0
        key = labels[at] if labels else ''
        out[(stage, names.get(key, key or function))] += sample['total'] * share / 100
    return out


def read_names(path):
    if not path:
        return {}
    with open(path) as f:
        return dict(line.split(None, 1) for line in map(str.strip, f) if ' ' in line)


def costs(a):
    names = read_names(a.names)
    with Replay(a.trace) as r:
        s = measure(r, a.gpu_state, a.exec)
        libraries = libraries_of(r, {x[2] for x in s['shaders'] if x[2]})
        detail = {}
        # A frame of the title has hundreds; those printed are enough.
        dear = sorted(s['encoders'], key=lambda e: -sum(e[3]))[:a.rows]
        for name, *_ in dear if s['shaders'] else []:
            for value in r.rows(f'info /performance/encoders/{name}'):
                detail[name] = value
    programs = by_program(s, libraries, names)
    stages = [sum(e[3][k] for e in s['encoders']) for k in range(3)]
    print(f'{len(s["encoders"])} encoders, {s["total"]:.2f} ms: vertex and mesh {stages[0]:.2f}, fragment {stages[1]:.2f}, compute {stages[2]:.2f}')
    print('\nencoders')
    for name, label, share, ms in sorted(s['encoders'], key=lambda e: -sum(e[3]))[:a.rows]:
        d = detail.get(name, {})
        limits = ', '.join(f'{k} {v}' for k, v in d.items() if k not in ('Commands', 'Cost', 'Duration', 'Encoder type', 'Compute', 'Vertex', 'Fragment'))
        print(f'  {name:7} {sum(ms):7.3f} ms  {label[:44]:44}  {limits}')
    print('\nshaders' if s['shaders'] else '\nno shader is named in a frame of this size: the passes are all there is (render passes stand under fragment)')
    for (stage, program), ms in programs.most_common(a.rows):
        print(f'  {ms:7.3f} ms  {stage:6} {program}')
    if a.save:
        with open(a.save, 'w') as f:
            json.dump({'sample': s, 'encoders': detail, 'programs': [[*k, v] for k, v in programs.items()]}, f)


def ab(a):
    names, traces = read_names(a.names), [a.trace, *a.others]
    samples, libraries = [[] for _ in traces], [None] * len(traces)
    for round_ in range(a.rounds):
        order = range(len(traces)) if round_ % 2 == 0 else reversed(range(len(traces)))
        for k in order:
            with Replay(traces[k]) as r:
                # The first replay of a session compiles its shaders and brings its memory in.
                measure(r, a.gpu_state, a.exec)
                s = measure(r, a.gpu_state, a.exec)
                if libraries[k] is None:
                    libraries[k] = libraries_of(r, {x[2] for x in s['shaders'] if x[2]})
            samples[k].append((s['total'], by_program(s, libraries[k], names)))
            print(f'round {round_ + 1}, {os.path.basename(traces[k])}: {s["total"]:.3f} ms', file=sys.stderr)
    base = statistics.median(t for t, _ in samples[0])
    for k, t in enumerate(traces):
        all_ = [x for x, _ in samples[k]]
        print(f'{"ABCDEFGH"[k % 8]} {os.path.basename(t):40} {statistics.median(all_):8.3f} ms ({min(all_):.3f} to {max(all_):.3f}), {statistics.median(all_) - base:+.3f}')
    print('\nmedian ms of the programs that differ most (a changed program has another key: name them to see both)')
    rows = []
    for p in {p for s in samples for _, x in s for p in x}:
        ms = [statistics.median([x.get(p, 0.0) for _, x in s]) for s in samples]
        spread = max(max(x.get(p, 0.0) for _, x in s) - min(x.get(p, 0.0) for _, x in s) for s in samples)
        rows.append((max(abs(m - ms[0]) for m in ms), p, ms, spread))
    watched = [r for r in rows if any(w in r[1][1] for w in a.watch or [])]
    for diff, p, ms, spread in watched + [r for r in sorted(rows, key=lambda r: -r[0]) if r not in watched][:a.rows]:
        print(f'  {" ".join(f"{m:8.3f}" for m in ms)}  spread {spread:.3f}  {p[0]:6} {p[1]}')
    if a.save:
        with open(a.save, 'w') as f:
            json.dump([[(t, [[*k, v] for k, v in x.items()]) for t, x in s] for s in samples], f)


def fetched(replay, paths):
    """{path and file name: bytes} of what these resources hold after the replay."""
    files = {}
    for path in paths:
        parent, _, leaf = path.rpartition('/')
        for value in replay.rows(f'go {parent}', f'fetch {leaf}'):
            for one in value.get('files', []):
                # gpudebug writes the next trace's under the same names: read at once, and leave nothing behind.
                with open(one['path'], 'rb') as f:
                    files[f'{path} {one["filename"]}'] = f.read()
                os.remove(one['path'])
    return files


def same(a):
    found = []
    for trace in (a.trace, a.other):
        with Replay(trace) as r:
            found.append(fetched(r, a.paths))
    if not found[0]:
        sys.exit('gpudebug fetched nothing: is each path one with a fetch action?')
    differ = 0
    for n in sorted(found[0].keys() | found[1].keys()):
        x, y = found[0].get(n, b''), found[1].get(n, b'')
        if x == y:
            print(f'{n}: the same {len(x)} bytes')
        else:
            differ += 1
            print(f'{n}: DIFFERS ({len(x)} and {len(y)} bytes, {sum(p != q for p, q in zip(x, y))} not the same)')
    return 1 if differ else 0


def sampled(tables, count):
    """Up to `count` resources to compare: the largest texture of each size and format, large ones first, then buffers."""
    size = lambda text: [int(x) for x in re.findall(r'\d+', text or '')[:2]]
    seen, picked = set(), []
    for name, v in sorted(tables.get('textures', []), key=lambda t: [-x for x in size(' '.join(map(str, t[1])))]):
        what = ' '.join(str(x) for x in v[1:] if x)
        if what not in seen:
            seen.add(what)
            picked.append(f'/resources/textures/{name}')
    picked += [f'/resources/buffers/{name}' for name, _ in tables.get('buffers', [])]
    return picked[:count]


def records(data):
    """(offset, length, kind) of each record of a trace's stream, whole."""
    at = 8
    while at + 8 <= len(data):
        size, kind = struct.unpack_from('<II', data, at)
        if size < 16 or at + size > len(data):
            return
        yield at, size, kind
        at += size


def textures_in(data):
    """Of one stream: {texture: {id, what}}, {buffer: length}, {buffer: the stem of its files}, {buffers with an address}."""
    word = lambda at: struct.unpack_from('<Q', data, at)[0]
    textures, length, files, placed = collections.defaultdict(dict), {}, {}, set()
    for at, size, kind in records(data):
        if kind == 0xffffd80d:
            textures[word(at + 40)]['id'] = word(at + 48)
        elif kind == 0xffffd809:
            textures[word(at + 40)]['what'] = data[at + 48:at + size].split(b'\0')[0]
        elif kind == 0xffffd80c:
            placed.add(word(at + 40))
        elif kind == 0xffffd811:
            length[word(at + 40)] = word(at + 48)
        elif kind == 0xffffd803:
            stem = re.search(rb'(MTLBuffer-\d+)-\d+', data[at:at + size])
            if stem:
                files[word(at + size - 8)] = stem.group(1).decode()
    return textures, length, files, placed


def mend(a):
    source, new = a.trace.rstrip('/'), a.new.rstrip('/')
    if os.path.exists(new):
        sys.exit(f'{new} is there already')
    names = os.listdir(source)
    first = next((n for n in names if n.startswith('device-resources')), None)
    if first is None or 'unsorted-capture' not in names:
        sys.exit(f'{source}: not a trace of a frame as Metal 4 writes it')

    def stream(name):
        with open(f'{source}/{name}', 'rb') as f:
            return textures_in(f.read())
    before, length, files, placed = stream(first)
    made = stream('unsorted-capture')[0]
    there = {t['id'] for t in before.values() if 'id' in t}
    twins = {}
    for t in before.values():
        if 'id' in t and 'what' in t:
            twins.setdefault(t['what'], t['id'])
    # Made within the frame, under an id that nothing from before it has.
    want = {t['id']: twins.get(t.get('what')) for t in made.values() if 'id' in t and t['id'] not in there}
    subprocess.check_call(['cp', '-Rc', source, new])
    done, left = 0, set()
    # Descriptors are 24 bytes: address, texture id, the rest. The title's heaps of them are its buffers of 48 MiB.
    for stem in sorted({files[b] for b in placed if length.get(b) == 48 << 20 and b in files}) if want else []:
        for name in names:
            if not re.fullmatch(re.escape(stem) + r'-\d+', name):
                continue
            with open(f'{source}/{name}', 'rb') as f:
                raw = f.read()
            words, changed = array.array('Q', raw[:len(raw) // 8 * 8]), 0
            for k in range(1, len(words), 3):
                if words[k] in want:
                    twin = want[words[k]]
                    if twin is None:
                        left.add(words[k])
                    else:
                        words[k], changed = twin, changed + 1
            if changed:
                os.remove(f'{new}/{name}')
                with open(f'{new}/{name}', 'wb') as f:
                    f.write(words.tobytes() + raw[len(raw) // 8 * 8:])
                done += changed
    print(f'{len(want)} textures made within the frame; {done} descriptors of them now name one of the same kind' + (f'; {len(left)} have none' if left else ''))
    return 0


def check(a):
    def late(*_):
        sys.exit(f'NOT GOOD: the replay did not end within {a.limit} seconds')
    # Raised where the session is open, so that it is ended.
    signal.signal(signal.SIGALRM, late)
    signal.alarm(a.limit)
    try:
        return checked(a)
    finally:
        signal.alarm(0)


def checked(a):
    runs = []
    for turn in range(2):
        with Replay(a.trace) as r:
            if turn == 0:
                buffers = [n for n, _ in r.table('/commands')]
                # A path that is not there leaves gpudebug where it was: only what the list names is opened.
                there = [n for n, _ in r.table('/resources')]
                tables = {k: r.table(f'/resources/{k}') for k in ('textures', 'buffers', 'heaps') if k in there}
                paths = sampled(tables, a.sample)
                print(f'{len(buffers)} command buffers; ' + ', '.join(f'{len(v)} {k}' for k, v in tables.items()))
                if not buffers:
                    print('NOT WHOLE: no work was recorded')
                    return 1
            held = fetched(r, paths)
            # The first replay of a session compiles its shaders and brings its memory in.
            measure(r, 'high', 'serial')
            runs.append((held, measure(r, 'high', 'serial')))
    (x, s), (y, t) = runs
    wrong = []
    # gpudebug lists them by what they cost: two of the same cost change places.
    if sorted(e[:2] for e in s['encoders']) != sorted(e[:2] for e in t['encoders']) or not s['encoders']:
        wrong.append(f'the encoders differ: {len(s["encoders"])} and {len(t["encoders"])}')
    differ = [n for n in sorted(x.keys() | y.keys()) if x.get(n) != y.get(n)]
    if not x:
        wrong.append('gpudebug fetched none of its resources')
    if differ:
        # Atomic counters and lists filled by many threads come out in another order each time: that is the frame's own.
        said = f'{len(differ)} of {len(x)} resources hold other bytes the second time (`same` cannot judge these): ' + ', '.join(n.split(' ')[0] for n in differ[:6])
        if 2 * len(differ) > len(x):
            wrong.append(said)
        else:
            print(said)
    print(f'{len(s["encoders"])} encoders, {s["total"]:.2f} and {t["total"]:.2f} ms; {len(x) - len(differ)} of {len(x)} resources the same in both replays')
    if min(s['total'], t['total']) > 0 and abs(s['total'] - t['total']) > 0.05 * min(s['total'], t['total']):
        print('the two times are more than 5 % apart: compare versions in more rounds (ab --rounds 9)')
    print('NOT GOOD: ' + '; '.join(wrong) if wrong else 'WHOLE: it replays the same twice')
    return 1 if wrong else 0


def keys(a):
    """The bridge's ir_cache_key of each container, for a GPU of Apple family 10 with its default converter flags."""
    names = read_names(a.names_in)
    with open(a.names_out, 'w') as f:
        for file in sorted(os.listdir(a.folder)):
            if not file.endswith('.dxil'):
                continue
            with open(os.path.join(a.folder, file), 'rb') as g:
                dxil = g.read()
            program = file[:-5]
            for mode in (0, 1, 2):
                for dual in (0, 1):
                    key = hashlib.sha256(struct.pack('<5I', mode, dual, a.family, a.flags, 0) + dxil).hexdigest()
                    f.write(f'{key[:16]} {names.get(program[:16], program[:16])}\n')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    s = p.add_subparsers(dest='do', required=True)
    for name in ('costs', 'ab'):
        c = s.add_parser(name)
        c.add_argument('trace')
        if name == 'ab':
            c.add_argument('others', nargs='+')
            c.add_argument('--rounds', type=int, default=5)
            c.add_argument('--watch', action='append', help='show programs whose name holds this')
        c.add_argument('--names')
        c.add_argument('--save')
        c.add_argument('--rows', type=int, default=40 if name == 'costs' else 12)
        c.add_argument('--gpu-state', default='high', choices=['default', 'low', 'medium', 'high'])
        c.add_argument('--exec', default='serial', choices=['serial', 'overlapping'])
    c = s.add_parser('same')
    c.add_argument('trace')
    c.add_argument('other')
    c.add_argument('paths', nargs='+')
    c = s.add_parser('check')
    c.add_argument('trace')
    c.add_argument('--sample', type=int, default=12)
    c.add_argument('--limit', type=int, default=900)
    c = s.add_parser('mend')
    c.add_argument('trace')
    c.add_argument('new')
    c = s.add_parser('keys')
    c.add_argument('folder')
    c.add_argument('names_in')
    c.add_argument('names_out')
    c.add_argument('--family', type=int, default=1010)
    c.add_argument('--flags', type=lambda x: int(x, 0), default=0x696)
    a = p.parse_args()
    if a.do not in ('keys', 'mend') and not os.path.exists(TOOL):
        sys.exit(f'{TOOL} is not here: it comes with macOS 27')
    return {'costs': costs, 'ab': ab, 'same': same, 'check': check, 'mend': mend, 'keys': keys}[a.do](a)


if __name__ == '__main__':
    sys.exit(main())
