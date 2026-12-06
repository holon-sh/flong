"""The main run's pre-registered sensitivity checks (pilots/pilot9-plan.md) on the primary comparison,
flong against raw JSON in cost per successful run, per set and model:
  - each task left out in turn (the range of the estimate);
  - without episodes in which the call limit refused a call (with their pair);
  - at the flat price (costUsd) instead of the billed one (costUsdTiered);
  - on the 9 MCP-Atlas tasks whose reference trajectory uses no tool broken in this network.

    python analysis/sensitivity.py results/pilot-v9 [--cost costUsd] [--pair raw,flong-next] [--json out.json]

--cost names the primary price (default costUsdTiered; pilots before 9 record only costUsd).
"""
import collections, json, math, random, sys

root = sys.argv[1].rstrip("/")
B = 10_000
COST = sys.argv[sys.argv.index("--cost") + 1] if "--cost" in sys.argv else "costUsdTiered"
# --pair a,b names the primary comparison (pilot 10: raw,flong-next); the default is pilots 7 and 9's raw,flong.
PAIR = tuple(sys.argv[sys.argv.index("--pair") + 1].split(",")) if "--pair" in sys.argv else ("raw", "flong")
RUNNABLE = {"688ba1b3e95696e72dd93e8a", "68993ef3cf3e953b8ab83fd3", "6897a6002b64a8c831efa2fb", "686d2c79e1db37ea23ddd9fa", "689e0b1d9c8e2ac413c1f23b",
            "6897a6002b64a8c831efa317", "689e0b1d9c8e2ac413c1f202", "689cd6f8522029b7ad7b2026", "6896416f7b30e5d8ccd7c8c6"}

def runs(bench):
    try: return [r for r in map(json.loads, open(f"{root}/{bench}/runs.jsonl")) if not r.get("harnessError")]
    except FileNotFoundError: return []

def pairs(rs, a=PAIR[0], b=PAIR[1]):
    by = collections.defaultdict(dict)
    for r in rs: by[(r["task"], r["rep"])][r["arm"]] = r
    out = collections.defaultdict(list)
    for (t, _), g in by.items():
        if a in g and b in g: out[t].append((g[a], g[b]))
    return out

def per_success(ps, cost):
    sa, sb = sum(x["pass"] for x, _ in ps), sum(y["pass"] for _, y in ps)
    return float("nan") if not sa or not sb else (sum(y[cost] for _, y in ps) / sb) / (sum(x[cost] for x, _ in ps) / sa) - 1

def boot(per, cost, seed=7):
    rng = random.Random(seed); ts = sorted(per)
    xs = sorted(x for x in (per_success([p for t in (rng.choice(ts) for _ in ts) for p in per[t]], cost) for _ in range(B)) if not math.isnan(x))
    est = per_success([p for t in ts for p in per[t]], cost)
    return [est, xs[int(0.025 * len(xs))], xs[int(0.975 * len(xs)) - 1]]

out = {}
pct = lambda x: f"{100 * x:+.1f}%"
for bench in ("mcpmark", "atlas-all", "atlas"):
    rs = runs(bench)
    for model in sorted({r["model"] for r in rs}):
        m = [r for r in rs if r["model"] == model]; per = pairs(m)
        if len(per) < 2: continue
        cell = out[f"{bench}|{model}"] = {}
        cell["primary"] = boot(per, COST)
        loto = [per_success([p for u in per if u != t for p in per[u]], COST) for t in per]
        cell["leave_one_task_out"] = [min(loto), max(loto)]
        capped = sum(r.get("refusedCalls", 0) > 0 for r in m)
        cell["capped_episodes"] = capped
        cell["without_capped"] = boot(pairs([r for r in m if not r.get("refusedCalls")]), COST) if capped else cell["primary"]
        cell["flat_price"] = boot(per, "costUsd")
        if bench != "mcpmark":
            sub = {t: v for t, v in per.items() if t in RUNNABLE}
            cell["runnable_tasks"] = boot(sub, COST) + [len(sub)]
        print(f"{bench}|{model}: primary {pct(cell['primary'][0])} [{pct(cell['primary'][1])}, {pct(cell['primary'][2])}]; "
              f"leave one task out {pct(cell['leave_one_task_out'][0])} to {pct(cell['leave_one_task_out'][1])}; "
              f"without {capped} capped {pct(cell['without_capped'][0])}; flat price {pct(cell['flat_price'][0])}"
              + (f"; {cell['runnable_tasks'][3]} runnable tasks {pct(cell['runnable_tasks'][0])} [{pct(cell['runnable_tasks'][1])}, {pct(cell['runnable_tasks'][2])}]" if "runnable_tasks" in cell else ""))
if "--json" in sys.argv: json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1, default=float)
