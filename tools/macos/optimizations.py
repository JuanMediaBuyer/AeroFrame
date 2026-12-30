#!/usr/bin/env python3
"""The list of what was found quicker, right or wrong for the M5 Air (optimizations.json) held against this checkout.

  optimizations.py check [--env <file>]   the profile, the sources and the commits; with --env also a start's environment
  optimizations.py check --log <log>      the same with the switches a kept session's log names, and what the menu set over them
  optimizations.py built [<checkout>]     the programs in target/: made from these sources, with every switch in them
  optimizations.py write                  docs/m5-air-optimizations.md from the list

A change that takes an accepted one out, turns a rejected one on, or adds a line to the profile that the list does not
know fails here (tests/optimizations.sh). To change one on purpose, change its entry with the evidence."""
import json, os, re, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.dirname(os.path.dirname(here))
data = json.load(open(f"{here}/optimizations.json"))
entries = data["entries"]
wrong = []


def pairs(path):
    return dict(l.rstrip("\n").split("=", 1) for l in open(path, errors="replace") if re.match(r"[A-Z][A-Z0-9_]*=", l))


def of_log(path):
    """A session's switches as its log names them; the last start counts."""
    env, menu = None, None
    for l in open(path, errors="replace"):
        if l.startswith("winmac switches:"):
            env = dict(w.split("=", 1) for w in l.split()[2:] if "=" in w)
        elif l.startswith("settings ") and " options set" in l:
            menu = l.split(" options set", 1)[1].strip(" :\n")
    if env is None:
        sys.exit(f"optimizations: {path} has no line `winmac switches:` (a session from before 25 December 2026)")
    print(f"log: {len(env)} switches" + (f"; the settings menu's own, which win: {menu}" if menu else ""))
    return env


def sources():
    out = {}
    for top in ("crates", "apps", "tools/metal", "tools/macos"):
        for d, dirs, files in os.walk(f"{root}/{top}"):
            dirs[:] = [x for x in dirs if x not in ("target", "tests", "profiles")]
            for f in files:
                if f.endswith((".rs", ".patch", ".h", ".m", ".sh", ".swift", ".py", ".metal")) and f != "optimizations.py":
                    out[os.path.relpath(f"{d}/{f}", root)] = open(f"{d}/{f}", errors="replace").read()
    return out


def git(*words):
    p = subprocess.run(["git", "-C", root, *words], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else None


def refused(name, value, env):
    got = env.get(name)
    return got is not None and (got == value or value == "*" and got != "")


def check(env_file=None, log=None):
    profile, text = pairs(f"{here}/{data['profile']}"), sources()
    whole = "\n".join(text.values())
    by = {e["id"]: e for e in entries}
    if len(by) != len(entries):
        wrong.append("two entries of one name")
    env = of_log(log) if log else pairs(env_file) if env_file else None
    if env and env.get("WINMAC_SET"):
        # winmac.sh adds the named set's lines where nothing is set.
        env = {**pairs(f"{here}/sets/{env['WINMAC_SET']}.txt"), **env}
    if env and env.get("WINMAC_FSR4") == "412":
        env["WINMAC_FSR4"] = "1"  # two names for one model
    known = {}
    # Commits by their subject: the ARM64 edition has the same changes under hashes of its own.
    subjects = set((git("log", "--format=%s") or "").split("\n")) if git("rev-parse", "--git-dir") and os.path.exists(f"{root}/.git") else None
    for e in entries:
        name = e["id"]
        for k in ("title", "status", "proof", "evidence", "back"):
            if not e.get(k):
                wrong.append(f"{name}: no {k}")
        if e["status"] == "on" and not e.get("arm64"):
            wrong.append(f"{name}: nothing said of the native ARM64 runtime (arm64)")
        for other in e.get("needs", []):
            if other not in by:
                wrong.append(f"{name} needs {other}, which is not in the list")
            elif e["status"] in ("on", "weighed", "option") and by[other]["status"] != "on":
                wrong.append(f"{name} needs {other}, which is {by[other]['status']}")
        for c in e["commit"] if subjects is not None else []:
            s = git("log", "-1", "--format=%s", c)
            if s is not None and s not in subjects:
                wrong.append(f"{name}: commit {c} ({s[:60]}) is not in this history")
            elif s is None and not git("rev-parse", "--is-shallow-repository") == "true":
                wrong.append(f"{name}: commit {c} is not known here")
        for path, word in e.get("code", []):
            if not any(word in t for p, t in text.items() if p == path or p.startswith(path + "/")):
                wrong.append(f"{name}: {word} is gone from {path}")
        for k, v in e.get("set", {}).items():
            if e["status"] == "on":
                if e["from"] == "profile":
                    known[k] = name
                    if profile.get(k) != v:
                        wrong.append(f"{name}: the profile has {k}={profile.get(k, '(nothing)')}, accepted is {v}")
                if env is not None and env.get(k) != v:
                    wrong.append(f"{name}: a start gives {k}={env.get(k, '(nothing)')}, accepted is {v}")
                if k.startswith("WINMAC") and not re.search(rf'{k}\b', whole):
                    wrong.append(f"{name}: nothing reads {k} any more")
            elif e["status"] in ("rejected", "forbidden"):
                for where, have in (("the profile", profile), ("a start", env or {})):
                    if refused(k, v, have):
                        wrong.append(f"{name} is {e['status']} and {where} has {k}={have[k]}")
            elif e["status"] == "weighed":
                if k in profile or env and env.get(k, "0") != "0":
                    wrong.append(f"{name} is still weighed and on outside evaluate.sh")
                if f"{k}" not in text["tools/macos/evaluate.sh"]:
                    wrong.append(f"{name}: evaluate.sh does not weigh {k}")
            elif e["status"] == "option" and e["from"] == "by hand":
                if profile.get(k) == v:
                    wrong.append(f"{name} is set by hand only, and the profile has {k}={v}")
                if not re.search(rf'{k}\b', whole):
                    wrong.append(f"{name}: nothing reads {k} any more")
            elif e["status"] == "option":
                have = pairs(f"{here}/{e['from']}").get(k)
                if have != v:
                    wrong.append(f"{name}: {e['from']} has {k}={have}, listed is {v}")
    for k in profile:
        # The output and its render size are the picture's own, checked by tests/mac-profile.sh.
        if k not in known and k not in ("WINMAC_OUTPUT", "WINMAC_RENDER_SCALE"):
            wrong.append(f"the profile's {k} is in no entry")
    if open(f"{root}/docs/m5-air-optimizations.md").read() != page():
        wrong.append("docs/m5-air-optimizations.md is not of this list: optimizations.py write")


def built(tree):
    # Each runtime of the checkout by itself: neither may lack what the other has.
    t = f"{tree}/target"
    if os.path.isdir(f"{t}/metal") or not os.path.isdir(f"{t}/metal-arm64"):
        runtime(tree, "Rosetta", [f"{t}/metal/x86_64", f"{t}/metal-fsr4/x86_64"], ["x86_64-pc-windows-gnullvm"])
    if os.path.isdir(f"{t}/metal-arm64"):
        runtime(tree, "ARM64", [f"{t}/metal-arm64/aarch64", f"{t}/metal-arm64-fsr4/aarch64"], ["arm64ec-pc-windows-msvc", "aarch64-pc-windows-msvc"])


def runtime(tree, which, bridges, targets):
    t = f"{tree}/target"
    src = [f"{tree}/tools/macos/metal-bridge.sh"] + [f"{d}/{f}" for d, _, fs in os.walk(f"{tree}/tools/metal/bridge") for f in fs if f.endswith((".h", ".m"))]
    newest = max(src, key=os.path.getmtime)
    names = {k: e["id"] for e in entries if e["status"] in ("on", "weighed") for k in e.get("set", {})}
    names.update({w: e["id"] for e in entries for _, w in e.get("code", []) if w.startswith("WINMAC_")})
    blob = b""
    for b in bridges:
        for f in (f"{b}-windows/winmac_metal.dll", f"{b}-unix/winmac_metal.so"):
            if not os.path.exists(f):
                wrong.append(f"{f} is not there"); continue
            if os.path.getmtime(f) < os.path.getmtime(newest):
                wrong.append(f"{f} is older than {os.path.relpath(newest, tree)}")
            if f.endswith(".so"):
                one = open(f, "rb").read()
                if "fsr4" in b and b"FSR off" not in one:
                    wrong.append(f"{f} does not tell when FSR 4 is replaced")
                blob += one
    exes = [f"{t}/{x}/release/winmac.exe" for x in targets]
    exes = [x for x in exes if os.path.exists(x)]
    if not exes:
        wrong.append(f"{which}: no winmac.exe"); return
    exe = max(exes, key=os.path.getmtime)
    blob += open(exe, "rb").read()
    text = sources()
    for k, name in sorted(names.items()):
        # Read by the launch scripts alone: nothing of it is in a program.
        inside = any(re.search(rf"\b{k}\b", s) for p, s in text.items() if p.startswith(("crates/", "apps/", "tools/metal/bridge")) or p == "tools/macos/metal-bridge.sh")
        if inside and k.encode() not in blob:
            wrong.append(f"{name}: {k} is in no {which} program of {tree}")
    print(f"built, {which}: {os.path.relpath(exe, tree)} and {len(bridges)} bridges, {len(names)} switches")


def page():
    say = {"on": "On", "option": "By choice", "weighed": "Off, weighed by `evaluate.sh`", "rejected": "Rejected: off", "forbidden": "Never to be turned on"}
    proof = {"play": "measured in play", "offline": "measured outside the game only", "correctness": "a fault mended or a safeguard", "picture": "a choice of picture", "none": "not measured by itself"}
    out = ["# What the M5 Air build is made of", "", "<!-- Written by tools/macos/optimizations.py write, from tools/macos/optimizations.json. Change that. -->", "",
           "Every change for the MacBook Air M5 with 16 GB, what shows that it works, and how to take it out. Times are frame times, on",
           "minus off, and do not add up to one another. `tools/macos/tests/optimizations.sh` fails when one of them is lost.", ""]
    for status, head in say.items():
        rows = [e for e in entries if e["status"] == status]
        out += [f"## {head}", "", "| Change | Switches | Evidence | Needs, limits | Commits | Back |", "|---|---|---|---|---|---|"]
        for e in rows:
            sw = "<br>".join(f"`{k}={v}`" for k, v in e.get("set", {}).items()) or "none"
            if status == "on" and e.get("from") != "profile":
                sw += f" ({e['from']})"
            need = "; ".join(x for x in (", ".join(f"`{n}`" for n in e.get("needs", [])), e.get("limits", "")) if x) or "none"
            out.append(f"| **{e['id']}**: {e['title']} | {sw} | {proof[e['proof']]}. {e['evidence']} | {need} | {' '.join(e['commit']) or 'none'} | {e['back']} |".replace("a|b", "a/b"))
        out.append("")
    # The native ARM64 runtime of the same checkout (docs/macos-arm64.md): one source, so most is the same by itself.
    on = [e for e in entries if e["status"] == "on"]
    same = [e["id"] for e in on if e.get("arm64") == "same"]
    out += ["## On the native ARM64 runtime", "", f"All {len(on)} accepted changes are in both runtimes. {len(same)} are the same code, built for each. The others:", "",
            "| Change | With `WINMAC_WINE_ARM64=1` |", "|---|---|"]
    out += [f"| **{e['id']}** | {e['arm64']} |" for e in entries if e.get("arm64", "same") != "same"]
    out.append("")
    return "\n".join(out)


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "write":
        open(f"{root}/docs/m5-air-optimizations.md", "w").write(page())
    elif what == "check":
        if len(sys.argv) not in (2, 4) or len(sys.argv) == 4 and sys.argv[2] not in ("--env", "--log"):
            sys.exit(__doc__)
        check(*([None, sys.argv[3]] if sys.argv[2:3] == ["--log"] else sys.argv[3:4]))
    elif what == "built":
        built(os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else root)
    else:
        sys.exit(__doc__)
    for w in wrong:
        print("optimizations: " + w, file=sys.stderr)
    sys.exit(1 if wrong else 0)
