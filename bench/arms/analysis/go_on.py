"""Whether a model goes on past the tasks it has run on a benchmark: the plan's rule for Opus on MCP-Atlas after block 1.

A contrast is on track when its estimate over the tasks run so far would be significant at the planned task count if
it held: |estimate| >= 1.96 x its standard error x sqrt(tasks run / tasks planned). The study runs two clients, raw
and flong-next, and the one contrast is the registered primary: cost per successful run, flong-next against raw. A
run that also has the two in-between clients of the 2x2 (raw-compact, flong-next-full) goes on when any of three
is on track: the primary, typed stubs, and compact output (the 2x2's main effects, per-task contrasts of log cost).
Standard errors come from resampling tasks. The rule only ever stops a cell early for showing nothing, so it adds no
false positives; a cell it stops is reported with the interval its tasks give.

    python analysis/go_on.py results/<run> --bench atlas-all --model claude-opus-5-5 --planned 210
"""
import argparse, collections, json, math, random, statistics as st, sys

ENDS, BETWEEN = ["raw", "flong-next"], ["raw-compact", "flong-next-full"]
ap = argparse.ArgumentParser()
ap.add_argument("root"); ap.add_argument("--bench", required=True); ap.add_argument("--model", required=True)
ap.add_argument("--planned", type=int, required=True, help="tasks the model would run on this benchmark in all")
ap.add_argument("--cost", default="costUsdTiered"); ap.add_argument("--boot", type=int, default=10_000)
a = ap.parse_args()

groups = collections.defaultdict(dict)   # (task, rep) -> arm -> (cost, pass)
for line in open(f"{a.root.rstrip('/')}/{a.bench}/runs.jsonl"):
    r = json.loads(line)
    if r["model"] != a.model or r["arm"] not in ENDS + BETWEEN or r.get("harnessError"): continue
    if (r.get("grade") or {}).get("pending"): sys.exit(f"{r['task']} #{r['rep']} {r['arm']} has no grade yet: run src/judge-batch.mts first")
    groups[(r["task"], r["rep"])][r["arm"]] = (r[a.cost], 1 if r["pass"] else 0)
# The clients this model was run with: the two of the study, or the four of the 2x2 if either in-between one is there.
ARMS = ENDS + BETWEEN if any(arm in g for g in groups.values() for arm in BETWEEN) else ENDS
tasks = collections.defaultdict(list)
for (task, _), g in groups.items():
    if len(g) == len(ARMS): tasks[task].append(g)
left_out = sum(len(g) < len(ARMS) for g in groups.values())
if not tasks: sys.exit(f"no (task, run) of {a.model} on {a.bench} has all of {', '.join(ARMS)}")
if len(tasks) >= a.planned: sys.exit(f"{len(tasks)} tasks are run and --planned is {a.planned}: nothing is left to decide")

def estimates(sample):
    tot = {arm: [0.0, 0] for arm in ARMS}; typing = brevity = 0.0
    for runs in sample:
        lg = {}
        for arm in ARMS:
            for g in runs: tot[arm][0] += g[arm][0]; tot[arm][1] += g[arm][1]
            lg[arm] = math.log(sum(g[arm][0] for g in runs) / len(runs))
        if len(ARMS) == 4:
            r, f, rc, ff = (lg[arm] for arm in ARMS)
            typing += .5 * ((ff - r) + (f - rc)); brevity += .5 * ((rc - r) + (f - ff))
    (rc_, rp), (fc, fp) = tot["raw"], tot["flong-next"]
    out = {"cost per successful run": math.log((fc / fp) / (rc_ / rp)) if rp and fp else float("nan")}
    if len(ARMS) == 4: out |= {"typed stubs": typing / len(sample), "compact output": brevity / len(sample)}
    return out

names = sorted(tasks); rng = random.Random(7)
est = estimates([tasks[t] for t in names])
boots = collections.defaultdict(list)
for _ in range(a.boot):
    for k, v in estimates([tasks[t] for t in rng.choices(names, k=len(names))]).items():
        if not math.isnan(v): boots[k].append(v)
need = 1.96 * math.sqrt(len(names) / a.planned)
print(f"{a.model} on {a.bench}: {len(names)} of {a.planned} tasks run with {', '.join(ARMS)}" + (f" ({left_out} (task, run) without all {len(ARMS)} left out)" if left_out else ""))
print(f"on track: |estimate| / standard error >= {need:.2f}")
go = False
for k, v in est.items():
    if math.isnan(v) or len(boots[k]) < a.boot / 2: print(f"  {k:24s} no estimate: an arm has no successful run"); continue
    se = st.stdev(boots[k]); z = abs(v) / se; go |= z >= need
    print(f"  {k:24s} {100 * (math.exp(v) - 1):+6.1f}%   standard error {100 * se:4.1f} points   ratio {z:4.2f}   {'on track' if z >= need else 'not on track'}")
print("GO ON: run the remaining tasks" if go else f"STOP: nothing is on track; report this cell on its {len(names)} tasks")
