#!/usr/bin/env python3
"""Lists, takes out and replaces the compiled shader libraries of a GPU trace (.gputrace, from WINMAC_METAL_CAPTURE or
Apple's gpucapture), so that another version of a shader can be timed, and its results compared, on a real frame's data
without the title running. tools/macos/trace-ab.py does the whole comparison.

    trace-swap.py list <trace> [--functions]
    trace-swap.py extract <trace> <folder>
    trace-swap.py swap <trace> <new trace> <library in the trace>=<other.metallib> [...]

The new trace is a clone (APFS: no disk space but for what differs); the trace itself is never written to. A library is
named by its entry in the trace or by the SHA-256 of its bytes (or its first 8 digits or more). The replacement must hold
functions of the same names that take the same arguments: nothing here checks that.

What the format is (worked out from macOS 27's traces; the tool refuses what it does not recognise): `index` starts with
"xdic"; its entries are {u32 size, u32 size stored, u64 offset, u64 kind}, kind 1 being a zlib stream in `store0` at the
offset, and its last part the entries' names."""
import argparse, hashlib, os, re, struct, subprocess, sys, zlib


def entries(trace):
    """Every zlib entry of the index: (offset of the entry in the index, size, stored, offset in store0)."""
    d = open(os.path.join(trace, 'index'), 'rb').read()
    if d[:4] != b'xdic':
        sys.exit(f'{trace}: not a trace this tool knows (no "xdic" index)')
    store = os.path.getsize(os.path.join(trace, 'store0'))
    out, at, end = [], 0, len(d) - 24
    while at <= end:
        size, stored, off, kind = struct.unpack_from('<IIQQ', d, at)
        if kind == 1 and stored and size and off + stored <= store:
            out.append((at, size, stored, off))
        at += 4
    return d, out


def libraries(trace):
    """The entries that are Metal libraries: {sha256: [(entry offsets), bytes]}."""
    d, all_entries = entries(trace)
    libs, seen = {}, {}
    with open(os.path.join(trace, 'store0'), 'rb') as f:
        for at, size, stored, off in all_entries:
            if (off, stored) not in seen:
                f.seek(off)
                raw = f.read(stored)
                data = None
                if raw[:1] == b'\x78':
                    try:
                        z = zlib.decompressobj()
                        if z.decompress(raw, 4) == b'MTLB':
                            data = zlib.decompress(raw)
                    except zlib.error:
                        data = None
                seen[(off, stored)] = data if data is not None and len(data) == size else None
            data = seen[(off, stored)]
            if data is not None:
                libs.setdefault(hashlib.sha256(data).hexdigest(), [[], data])[0].append(at)
    return d, libs


def functions(data):
    """Function names of a library: the NAME tags of its function list."""
    return [m.group(1).decode('ascii', 'replace') for m in re.finditer(rb'NAME..([ -~]+)\0', data)]


def pick(libs, what):
    found = [h for h in libs if h.startswith(what.lower())] if len(what) >= 8 else []
    if len(found) != 1:
        sys.exit(f'{what}: {len(found)} libraries of the trace match (give 8 digits or more of the SHA-256)')
    return found[0]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    s = p.add_subparsers(dest='do', required=True)
    a = s.add_parser('list'); a.add_argument('trace'); a.add_argument('--functions', action='store_true')
    a = s.add_parser('extract'); a.add_argument('trace'); a.add_argument('folder')
    a = s.add_parser('swap'); a.add_argument('trace'); a.add_argument('new'); a.add_argument('pairs', nargs='+')
    a = p.parse_args()
    d, libs = libraries(a.trace)
    if a.do == 'list':
        for h, (at, data) in sorted(libs.items()):
            print(h[:16], len(data), *(functions(data) if a.functions else []))
        print(f'{len(libs)} libraries', file=sys.stderr)
        return
    if a.do == 'extract':
        os.makedirs(a.folder, exist_ok=True)
        for h, (at, data) in libs.items():
            with open(os.path.join(a.folder, h + '.metallib'), 'wb') as f:
                f.write(data)
        print(f'{len(libs)} libraries in {a.folder}')
        return
    if os.path.exists(a.new):
        sys.exit(f'{a.new} is there already')
    todo = []
    for pair in a.pairs:
        what, _, path = pair.partition('=')
        data = open(path, 'rb').read()
        if data[:4] != b'MTLB':
            sys.exit(f'{path}: not a Metal library')
        h = pick(libs, what)
        old, new = set(functions(libs[h][1])), set(functions(data))
        if not old <= new:
            sys.exit(f'{path}: has no function {sorted(old - new)}')
        todo.append((h, data))
    subprocess.run(['cp', '-Rc', a.trace, a.new], check=True)
    d = bytearray(d)
    with open(os.path.join(a.new, 'store0'), 'r+b') as f:
        for h, data in todo:
            packed = zlib.compress(data, 9)
            off = f.seek(0, 2)
            f.write(packed)
            for at in libs[h][0]:
                struct.pack_into('<IIQ', d, at, len(data), len(packed), off)
            print(f'{h[:16]}: {len(libs[h][1])} bytes replaced by {len(data)}')
    with open(os.path.join(a.new, 'index'), 'wb') as f:
        f.write(d)


if __name__ == '__main__':
    main()
