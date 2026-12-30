#!/usr/bin/env python3
"""A bounded search over builds and settings on workloads that run without the title.

    python3 tools/macos/autotune.py <plan.json> [--minutes 12] [--exe name=path ...] [--bridge name=folder ...] [--out file]

The plan (tools/macos/autotune/*.json) names workloads, which are benchmarks of the test programs run under load, and
candidates: another build (`exe`), another bridge (`bridge`) or settings (`set`). Every round runs the base and all that are
still in, in an order of chance, so what is compared is a pair a minute or two apart. After four rounds a candidate that can
no longer be better by the least that is worth it is let go. What is left at the end wins only if
  - a deciding time is quicker with the interval widened for the number of candidates, by `worth` (1 %) or more,
  - no other time, and not the processor time used (power and heat), is slower by more than `guard` (2 %),
  - the picture or sum a workload prints is the base's, and
  - the base run against itself in the same rounds (`itself`) shows no such gain: else the whole run says nothing.
Workloads marked `held` were not trained on or chosen by: they only judge.

A candidate that optimizations.json has as rejected or forbidden is refused, unless the plan says under `again` what is
different now. It waits for a cool machine before each round and stops at serious thermal pressure, at memory pressure, with
under 10 GB of disk, while something compiles, and never beside the title. It changes no setting: a win is a proposal, for
turns in play (evaluate.sh) to confirm.
"""
import argparse
import json
import math
import os
import random
import re
import resource
import statistics as st
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def shell(*words):
    return subprocess.run(words, capture_output=True, text=True, errors="replace").stdout


def pressure():
    """Why nothing should be measured now: (stop for good, the reason), or None."""
    heat = re.search(r"(\d+)\s*$", shell("notifyutil", "-g", "com.apple.system.thermalpressurelevel"))
    heat = int(heat[1]) if heat else 0
    if heat >= 2:
        return True, f"thermal pressure {heat}"
    if int(shell("sysctl", "-n", "kern.memorystatus_vm_pressure_level").strip() or 1) > 1:
        return True, "memory pressure"
    disk = os.statvfs(HERE)
    if disk.f_bavail * disk.f_frsize < 10 << 30:
        return True, "under 10 GB of disk"
    names = shell("ps", "-axo", "comm=")
    if re.search(r"(^|/)(rustc|clang|ld64|rust-lld)$", names, re.M):
        return True, "something compiles"
    if "winmac.exe" in shell("ps", "-axo", "args="):
        return True, "the title is running"
    return (False, "warm") if heat else None


def known(path=os.path.join(HERE, "optimizations.json")):
    """Settings that were turned down: (NAME, value) -> why."""
    out = {}
    with open(path) as f:
        for e in json.load(f)["entries"]:
            if e["status"] in ("rejected", "forbidden"):
                for k, v in e.get("set", {}).items():
                    out[k, v] = f"{e['status']} as {e['id']}: {e.get('evidence', '')}"
    return out


def refused(candidate, turned_down):
    """Why this candidate may not run, or None."""
    for k, v in candidate.get("set", {}).items():
        why = turned_down.get((k, str(v))) or turned_down.get((k, "*"))
        if why and (why.startswith("forbidden") or not candidate.get("again")):
            return f"{k}={v} is {why}"
    return None


def interval(logs, share):
    """The mean of paired log ratios and its interval at `share` error in all, by Student's t; None under three pairs."""
    n = len(logs)
    if n < 3:
        return None
    mean, s = st.mean(logs), st.stdev(logs) / math.sqrt(n)
    # Student's quantile from the normal's (Cornish and Fisher), good to a percent from three degrees on.
    z, v = st.NormalDist().inv_cdf(1 - share / 2), n - 1
    t = z + (z**3 + z) / (4 * v) + (5 * z**5 + 16 * z**3 + 3 * z) / (96 * v**2) + (3 * z**7 + 19 * z**5 + 17 * z**3 - 15 * z) / (384 * v**3)
    return mean, mean - t * s, mean + t * s


def verdict(pairs, decide, share, worth, guard):
    """("wins"|"out"|"open", why) from each metric's paired log ratios."""
    better, reasons = False, []
    for name, logs in pairs.items():
        i = interval(logs, share)
        if i is None:
            return "open", "too few pairs"
        mean, low, high = i
        if low > math.log1p(guard) or (mean > math.log1p(guard) and high > math.log1p(2 * guard)):
            return "out", f"{name} {100 * math.expm1(mean):+.1f} %"
        if name in decide:
            if high < 0 and mean < -worth:
                better = True
                reasons.append(f"{name} {100 * math.expm1(mean):+.1f} %")
            elif low < -worth:
                reasons.append(f"{name} may be")
    if better:
        return "wins", ", ".join(reasons)
    return ("open", ", ".join(reasons)) if reasons else ("out", "no deciding time can be better by enough")


def number(text):
    """A number, or one with a unit of time in ms: Rust prints 1.2ms and then 812.4µs."""
    m = re.fullmatch(r"\s*([\d.]+)\s*(s|ms|µs|us|ns)?\s*", text)
    return float(m[1]) * {"s": 1e3, "ms": 1, None: 1, "µs": 1e-3, "us": 1e-3, "ns": 1e-6}[m[2]]


class Tuner:
    def __init__(self, plan, exes, bridges, say=print, run=None, look=pressure, rest=time.sleep):
        self.plan, self.exes, self.bridges, self.say, self.look, self.rest = plan, exes, bridges, say, look, rest
        self.run, self.warm = run or self.run_bench, False
        self.worth, self.guard = plan.get("worth", 0.01), plan.get("guard", 0.02)

    def run_bench(self, work, candidate):
        """One run of a workload: its metrics, and what it prints that must stay the same."""
        env = dict(os.environ)
        env.update({k: str(v) for k, v in {**self.plan.get("env", {}), **work.get("env", {}), **candidate.get("set", {})}.items()})
        exe = self.exes[candidate.get("exe", "base")][work.get("program", "gpu")]
        bridge = self.bridges.get(candidate.get("bridge", "base"), "")
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        words = ["bash", os.path.join(HERE, "offline-bench.sh"), exe, work["test"]] + ([bridge] if bridge else [])
        if not self.warm:
            # The first program in a prefix starts Wine's services, which would keep a pipe of ours open after it.
            subprocess.run(words, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=90)
            self.warm = True
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
        try:
            text = subprocess.run(words, env=env, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8", errors="replace",
                                  timeout=work.get("timeout", 90)).stdout
        except subprocess.TimeoutExpired:
            self.say(f"{work['id']} did not end")
            text = ""
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        out = {}
        for name, pattern in work["metrics"].items():
            # A match holds one number or a list of samples, whose median counts; several matches are added up.
            values = [st.median(map(number, x.split(","))) for x in re.findall(pattern, text)]
            if values:
                out[name] = 1 / sum(values) if name in work.get("higher", []) else sum(values)
        if out and work.get("cpu", True):
            out["cpu s"] = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
        same = re.findall(work["same"], text) if "same" in work else []
        return out, same

    def ready(self, until):
        """Waits for a cool machine; the reason to stop, or None."""
        while True:
            why = self.look()
            if why is None:
                return None
            if why[0] or time.monotonic() > until:
                return why[1]
            self.rest(5)

    def go(self, minutes, seed=1):
        turned_down, chance, began = known(), random.Random(seed), time.monotonic()
        until, result = began + 60 * minutes, {"stopped": None, "refused": {}, "candidates": {}}
        inside = [{"id": "itself"}]
        for c in self.plan["candidates"]:
            why = refused(c, turned_down)
            if why:
                result["refused"][c["id"]] = why
                self.say(f"refused {c['id']}: {why}")
            else:
                inside.append(c)
        base = {"id": "base", **self.plan.get("base", {})}
        logs = {c["id"]: {} for c in inside}
        values, state = {}, {}
        # As many comparisons as candidates: each has its share of one error in twenty.
        share, rounds, longest = 0.05 / max(1, len(inside) - 1), 0, 0.0
        while rounds < self.plan.get("rounds", 12) and [c for c in inside if c["id"] != "itself"]:
            now = time.monotonic()
            if now + longest > until:
                result["stopped"] = f"{minutes} minutes were up"
                break
            why = self.ready(until)
            if why:
                result["stopped"] = why
                break
            for work in self.plan["workloads"]:
                got = {}
                here = [c for c in inside if c["id"] == "itself" or work["id"] in c.get("on", [w["id"] for w in self.plan["workloads"]])]
                for c in chance.sample([base] + here, len(here) + 1):
                    got[c["id"]] = self.run(work, base if c["id"] == "itself" else c)
                first, same = got["base"]
                if set(first) - {"cpu s"} != set(work["metrics"]):
                    # The plan's or the runner's fault, not a candidate's.
                    raise SystemExit(f"{work['id']}: the base gave {sorted(first)} for {sorted(work['metrics'])}")
                for c in here:
                    metrics, printed = got[c["id"]]
                    if printed != same or set(metrics) != set(first):
                        state[c["id"]] = ("out", f"{work['id']} printed something else: {printed} for {same}, {sorted(metrics)}")
                        continue
                    for k, v in metrics.items():
                        name = f"{work['id']} {k}" + (" (held)" if work.get("held") else "")
                        values.setdefault(name, {}).setdefault(c["id"], []).append(v)
                        logs[c["id"]].setdefault(name, []).append(math.log(max(v, 1e-9) / max(first[k], 1e-9)))
                for k, v in first.items():
                    values.setdefault(f"{work['id']} {k}" + (" (held)" if work.get("held") else ""), {}).setdefault("base", []).append(v)
            rounds += 1
            longest = max(longest, time.monotonic() - now)
            for c in list(inside):
                if state.get(c["id"], ("",))[0] != "out":
                    decide = [f"{w['id']} {m}" for w in self.plan["workloads"] if not w.get("held") for m in w.get("decide", w["metrics"])]
                    state[c["id"]] = verdict(logs[c["id"]], decide, share, self.worth, self.guard) if logs[c["id"]] else ("out", "nothing measured")
                if c["id"] != "itself" and state[c["id"]][0] == "out" and (rounds >= 4 or "printed" in state[c["id"]][1]):
                    inside.remove(c)
                    self.say(f"round {rounds}: {c['id']} is out: {state[c['id']][1]}")
        control = state.get("itself", ("open", ""))[0] == "wins"
        for c in self.plan["candidates"]:
            if c["id"] in result["refused"]:
                continue
            s, why = state.get(c["id"], ("open", "not run"))
            result["candidates"][c["id"]] = {"verdict": "nothing told" if s == "open" or control else s, "why": why,
                                             "change %": {k: self.show(v, share) for k, v in logs[c["id"]].items()}}
        result.update(rounds=rounds, control="FAILED: the base beat itself, this run says nothing" if control else "ok",
                      itself={k: self.show(v, share) for k, v in logs["itself"].items()}, seconds=round(time.monotonic() - began),
                      base={k: {"median": st.median(v["base"]), "runs": len(v["base"])} for k, v in values.items() if v.get("base")})
        return result

    @staticmethod
    def show(logs, share):
        i = interval(logs, share)
        return [round(100 * math.expm1(x), 2) for x in i] if i else [round(100 * math.expm1(st.mean(logs)), 2)]


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("plan")
    a.add_argument("--minutes", type=float, default=12)
    a.add_argument("--exe", action="append", default=[], help="name=gpu test program[,hle test program]")
    a.add_argument("--bridge", action="append", default=[], help="name=folder")
    a.add_argument("--out")
    o = a.parse_args()
    if not 1 <= o.minutes <= 60:
        sys.exit("--minutes: 1 to 60")
    with open(o.plan) as f:
        plan = json.load(f)
    exes = {n: dict(zip(("gpu", "hle"), p.split(","))) for n, _, p in (e.partition("=") for e in o.exe)}
    bridges = {n: p for n, _, p in (b.partition("=") for b in o.bridge)}
    for c in [plan.get("base", {})] + plan["candidates"]:
        if c.get("exe", "base") not in exes or c.get("bridge", "base") not in {*bridges, "base"}:
            sys.exit(f"no --exe or --bridge for {c or 'base'}")
    r = Tuner(plan, exes, bridges).go(o.minutes)
    if o.out:
        with open(o.out, "w") as f:
            json.dump(r, f, indent=1)
    print(f"{r['rounds']} rounds in {r['seconds']} s, control {r['control']}" + (f"; stopped: {r['stopped']}" if r["stopped"] else ""))
    names = list(r["base"])
    for n in names:
        print(f"  {n}: base {r['base'][n]['median']:.3f}; itself {r['itself'].get(n)}")
        for c, d in r["candidates"].items():
            if n in d["change %"]:
                print(f"      {c}: {d['change %'][n]} %")
    for c, d in r["candidates"].items():
        print(f"{c}: {d['verdict']} ({d['why']})")


if __name__ == "__main__":
    main()
