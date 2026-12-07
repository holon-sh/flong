"""The primary comparison with a second judge's pass/fail in place of the first judge's (a planned sensitivity check).
For each MCP-Atlas set and model: cost per successful run (billed), each pair of arms, under the first judge and under
the second, over the (task, run) groups in which every arm has a second grade, with 95% intervals over tasks. Also
the pass rate per arm under each judge, and whether each comparison keeps its direction.

    python analysis/judge_sensitivity.py results/<run>[,results/<run2>] judge.jsonl[,judge2.jsonl] [--pair raw,flong-next ...] [--cost costUsd] [--json out.json]

Also the two judges' pass/fail agreement and Cohen's kappa over every answer both graded, per cell and overall.
Several roots are merged set by set (pilot 7 and its Opus cells).
"""
import collections, json, os, random, sys

roots, judge_files = [r.rstrip("/") for r in sys.argv[1].split(",")], sys.argv[2].split(",")
args = sys.argv[3:]
PAIRS = [tuple(args[i + 1].split(",")) for i, a in enumerate(args) if a == "--pair"] or [("raw", "flong"), ("raw", "flong-next")]
# --cost costUsd for runs that recorded only the flat price (pilot 7); billed cost otherwise.
COST, B = (args[args.index("--cost") + 1] if "--cost" in args else "costUsdTiered"), 10_000
key = lambda r: f"{r['bench']}|{r['model']}|{r['task']}|{r['rep']}|{r['arm']}"
second = {j["key"]: j["secondPass"] for f in judge_files for j in map(json.loads, open(f))}

def per_success(ps, judge):
    sa, sb = sum(x[judge] for x, _ in ps), sum(y[judge] for _, y in ps)
    return float("nan") if not sa or not sb else (sum(y[COST] for _, y in ps) / sb) / (sum(x[COST] for x, _ in ps) / sa) - 1

def boot(per, judge, seed=7):
    rng, ts = random.Random(seed), sorted(per)
    xs = sorted(x for x in (per_success([p for t in (rng.choice(ts) for _ in ts) for p in per[t]], judge) for _ in range(B)) if x == x)
    return per_success([p for t in ts for p in per[t]], judge), xs[int(0.025 * len(xs))], xs[int(0.975 * len(xs)) - 1]

def kappa(pairs):
    n = len(pairs); agree = sum(a == b for a, b in pairs)
    p1, p2 = sum(a for a, _ in pairs) / n, sum(b for _, b in pairs) / n
    pe = p1 * p2 + (1 - p1) * (1 - p2)
    return agree, n, (agree / n - pe) / (1 - pe) if pe < 1 else 1.0

out, every = {}, []
for bench in ("atlas-all", "atlas"):
    rs = [r for root in roots if os.path.exists(f"{root}/{bench}/runs.jsonl") for r in map(json.loads, open(f"{root}/{bench}/runs.jsonl")) if not r.get("harnessError")]
    if not rs: continue
    latest = {key(r): r for r in rs}  # a record run again replaces the earlier one, as in judge-second.mts
    for model in sorted({r["model"] for r in latest.values()}):
        groups = collections.defaultdict(dict)
        for r in latest.values():
            if r["model"] == model: groups[(r["task"], r["rep"])][r["arm"]] = dict(r, first=bool(r["pass"]), second=second.get(key(r)))
        arms = sorted({a for g in groups.values() for a in g})
        full = {k: g for k, g in groups.items() if len(g) == len(arms) and all(x["second"] is not None for x in g.values())}
        both = [(x["first"], bool(x["second"])) for g in groups.values() for x in g.values() if x["second"] is not None]
        every += both
        agree, n, k = kappa(both)
        cell = out[f"{bench}|{model}"] = {"groups": [len(full), len(groups)], "agreement": [agree, n, k], "pass": {}, "pairs": {}}
        for a in arms:
            xs = [g[a] for g in full.values()]
            cell["pass"][a] = [sum(x["first"] for x in xs) / len(xs), sum(x["second"] for x in xs) / len(xs)]
        print(f"{bench}|{model}: {len(full)} of {len(groups)} groups fully graded by both judges; pass/fail agreement {agree}/{n} ({100 * agree / n:.1f}%), kappa {k:.3f}")
        print("  pass rate, first/second: " + ", ".join(f"{a} {p[0]:.2f}/{p[1]:.2f}" for a, p in cell["pass"].items()))
        for a, b in PAIRS:
            if a not in arms or b not in arms: continue
            per = collections.defaultdict(list)
            for (t, _), g in full.items(): per[t].append((g[a], g[b]))
            f, s = boot(per, "first"), boot(per, "second")
            cell["pairs"][f"{b} vs {a}"] = {"first": f, "second": s}
            same = "same direction" if (f[0] > 0) == (s[0] > 0) else "changes direction"
            print(f"  {b} vs {a}, cost per success: first judge {100*f[0]:+.1f}% [{100*f[1]:+.1f}, {100*f[2]:+.1f}]"
                  f" | second {100*s[0]:+.1f}% [{100*s[1]:+.1f}, {100*s[2]:+.1f}] | {same}")
if every:
    agree, n, k = kappa(every)
    out["all"] = {"agreement": [agree, n, k]}
    print(f"all answers: pass/fail agreement {agree}/{n} ({100 * agree / n:.1f}%), kappa {k:.3f}")
if "--json" in args: json.dump(out, open(args[args.index("--json") + 1], "w"), indent=1)
