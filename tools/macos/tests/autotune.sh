#!/bin/bash
# autotune.py on made-up machines: it finds the gain that is there, lets the others go, and says nothing when the machine
# itself moves, when a picture changes, when it is hot, or of what was turned down before.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
python3 -I - "$here" <<'P'
import importlib.util, math, random, sys
s = importlib.util.spec_from_file_location("autotune", sys.argv[1] + "/autotune.py"); a = importlib.util.module_from_spec(s); s.loader.exec_module(a)
quiet, cool = (lambda *_: None), (lambda: None)
plan = {"workloads": [{"id": "w", "metrics": {"median": "", "P95": ""}, "decide": ["median"]}, {"id": "h", "metrics": {"median": ""}, "held": True}],
        "candidates": [{"id": n} for n in ("good", "same", "slow", "tail", "held", "wrong")]
        + [{"id": "old", "set": {"WINMAC_ARENA_AHEAD": "1"}}, {"id": "again", "set": {"WINMAC_ARENA_AHEAD": 1}, "again": "another allocator"},
           {"id": "never", "set": {"WINMAC_METAL_PRESENT_DEPTH": 3}, "again": "please"}]}
effect = {"good": {"median": .95}, "slow": {"median": 1.06}, "tail": {"median": .94, "P95": 1.12}, "held": {"median": .94, "h": 1.08}}
def machine(noise, seed, drift=lambda c: 1.0):
    r = random.Random(seed)
    def run(work, c):
        e = effect.get(c["id"], {})
        t = {m: 10 * r.gauss(1, noise) * drift(c) * (e.get("h", 1) if work["id"] == "h" else e.get(m, 1)) for m in work["metrics"]}
        return t, ["other" if c["id"] == "wrong" else "picture"]
    return run
def tune(**k):
    k = {"run": machine(.004, 1), "look": cool, **k}
    return a.Tuner(plan, {}, {}, say=quiet, rest=quiet, **k).go(5)
r = tune(); v = {k: d["verdict"] for k, d in r["candidates"].items()}
assert v == {"good": "wins", "same": "out", "slow": "out", "tail": "out", "held": "out", "wrong": "out", "again": "out"}, r
assert set(r["refused"]) == {"old", "never"} and r["control"] == "ok" and r["rounds"] <= 12
# Twenty machines that change nothing: no gain is told of any.
effect.clear()
wins = sum(d["verdict"] == "wins" for n in range(20) for d in tune(run=machine(.01, n))["candidates"].values())
assert wins <= 1, wins
# The base against itself comes out quicker: a broken run, and nothing is told of anyone.
class Twice:
    def __init__(self): self.m, self.n = machine(.001, 3), 0
    def __call__(self, work, c): return self.m(work, c)
t = a.Tuner(plan, {}, {}, say=quiet, rest=quiet, look=cool, run=Twice()); real = a.verdict
a.verdict = lambda pairs, *k: ("wins", "made up"); r = t.go(5); a.verdict = real
assert r["control"].startswith("FAILED") and all(d["verdict"] != "wins" for d in r["candidates"].values())
assert a.verdict({"w median": [-.05, -.051, -.049, -.05]}, ["w median"], .05, .01, .02)[0] == "wins"
assert a.verdict({"w median": [-.05, .05, -.04, .06]}, ["w median"], .05, .01, .02)[0] == "open"
assert a.interval([1, 2], .05) is None
assert [round(a.number(x), 6) for x in ("5.84", "1.2ms", "808.3µs", " 33ns", "2s")] == [5.84, 1.2, .8083, 33e-6, 2000]
# Student's t at three and ten degrees: 3.182 and 2.228.
for n, t in ((4, 3.182), (11, 2.228)):
    x = [i - (n - 1) / 2 for i in range(n)]; m, lo, hi = a.interval(x, .05)
    import statistics as st
    assert abs(hi / (st.stdev(x) / math.sqrt(n)) / t - 1) < .02, (n, hi)
r = tune(look=lambda: (True, "thermal pressure 2")); assert r["stopped"] == "thermal pressure 2" and r["rounds"] == 0
try: tune(run=lambda work, c: ({}, [])); raise AssertionError("a workload without a number went on")
except SystemExit as e: assert "the base gave []" in str(e)
seen = iter([(False, "warm")] * 3); r = tune(look=lambda: next(seen, None)); assert r["stopped"] is None and r["rounds"] >= 4
P
if grep -q 'wineprefix-play' <<< "$(OFFLINE_PREFIX=/x/wineprefix-play bash "$here/offline-bench.sh" /none t 2>&1)"; then exit 1; fi
[ "$(OFFLINE_PREFIX=/x/wineprefix-play bash "$here/offline-bench.sh" /none t 2>&1)" = "offline-bench: not in play's prefix" ]
echo "autotune: ok"
