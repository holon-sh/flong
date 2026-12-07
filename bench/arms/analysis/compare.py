"""Per benchmark and model, the protocol's comparisons (flong vs raw JSON and vs native tools, Holm-corrected
on cost per successful run) plus per-run cost, per-task geometric mean, tasks cheaper, exact McNemar,
tokens, turns and time. Arms: tools, raw, flong.

    python analysis/compare.py results/<run> [--json out.json]
"""
import json, math, random, statistics as st, sys, collections
from math import comb

root = sys.argv[1].rstrip("/")
# --cost costUsdTiered prices each request as billed (pilot 9 on); the default is the flat price every pilot recorded.
COST = sys.argv[sys.argv.index("--cost") + 1] if "--cost" in sys.argv else "costUsd"
B = 10_000
NAMES = {"tools": "native tools", "raw": "raw JSON", "raw-compact": "raw JSON, compact", "raw-names": "raw JSON, compact, forgiving names", "flong-next": "flong, new build", "flong-full": "flong, full docs", "flong-next-full": "flong, new build, full docs", "flong-pr": "flong, a proposed build", "flong": "flong", "raw-py": "raw JSON, Python", "flong-py": "flong, Python", "flong-next-py": "flong next, Python"}

def runs(bench):
    try: return [r for r in map(json.loads, open(f"{root}/{bench}/runs.jsonl")) if not r.get("harnessError")]
    except FileNotFoundError: return []

def pairs(rs, a, b):
    by = collections.defaultdict(dict)
    for r in rs: by[(r["task"], r["rep"])][r["arm"]] = r
    out = collections.defaultdict(list)
    for (t, _), g in by.items():
        if a in g and b in g: out[t].append((g[a], g[b]))
    return out

def boot(per, stat, seed=7):
    rng = random.Random(seed); ts = sorted(per)
    xs = sorted(x for x in (stat([p for t in (rng.choice(ts) for _ in ts) for p in per[t]]) for _ in range(B)) if not math.isnan(x))
    est = stat([p for t in ts for p in per[t]])
    p = 2 * min(sum(x >= 0 for x in xs), sum(x <= 0 for x in xs)) / len(xs)
    return est, xs[int(0.025 * len(xs))], xs[int(0.975 * len(xs)) - 1], min(1.0, p)

def per_run(ps): return sum(y[COST] for _, y in ps) / sum(x[COST] for x, _ in ps) - 1
def per_success(ps):
    sa, sb = sum(x["pass"] for x, _ in ps), sum(y["pass"] for _, y in ps)
    return float("nan") if not sa or not sb else (sum(y[COST] for _, y in ps) / sb) / (sum(x[COST] for x, _ in ps) / sa) - 1

def geo(per, seed=7):
    rng = random.Random(seed); ts = sorted(per)
    lr = {t: math.log(sum(y[COST] for _, y in per[t]) / sum(x[COST] for x, _ in per[t])) for t in ts}
    xs = sorted(math.exp(st.mean(lr[rng.choice(ts)] for _ in ts)) - 1 for _ in range(B))
    return math.exp(st.mean(lr.values())) - 1, xs[int(0.025 * B)], xs[int(0.975 * B) - 1]

def mcnemar(per):
    b = sum(y["pass"] and not x["pass"] for ps in per.values() for x, y in ps)  # B passes, A fails
    c = sum(x["pass"] and not y["pass"] for ps in per.values() for x, y in ps)
    n = b + c
    return b, c, (min(1.0, 2 * sum(comb(n, i) for i in range(min(b, c) + 1)) / 2 ** n) if n else 1.0)

def sign(k, n): return min(1.0, 2 * sum(comb(n, i) for i in range(min(k, n - k) + 1)) / 2 ** n) if n else 1.0

out = {}
pct = lambda x: f"{100 * x:+.1f}%"
for bench in ("mcpmark", "atlas-all", "atlas"):
    rs = runs(bench)
    for model in sorted({r["model"] for r in rs}):
        m = [r for r in rs if r["model"] == model]; key = f"{bench}|{model}"; cell = out[key] = {"arms": {}, "pairs": {}}
        print(f"===== {key}  ({len(m)} episodes)")
        for arm in NAMES:
            a = [r for r in m if r["arm"] == arm]
            if not a: continue
            tok = lambda r: r["inputTokens"] + r["cacheReadTokens"] + r["cacheWriteTokens"] + r["outputTokens"]
            cell["arms"][arm] = s = {"runs": len(a), "passed": sum(r["pass"] for r in a),
                "coverage": st.mean(r["score"] for r in a) if all("score" in r for r in a) else None,
                "usd_per_1000": 1000 * st.mean(r[COST] for r in a), "tokens": st.mean(map(tok, a)),
                "output": st.mean(r["outputTokens"] for r in a), "turns": st.mean(r["turns"] for r in a),
                "median_s": st.median(r["seconds"] for r in a), "mean_s": st.mean(r["seconds"] for r in a),
                "hit_limit": sum(r["stop"] in ("max_turns", "max_tool_calls", "max_tokens") for r in a)}
            cov = f"{s['coverage']:.3f}" if s["coverage"] is not None else "-"
            print(f"  {arm:6} runs {s['runs']:3} passed {s['passed']:3} cov {cov} $/1k {s['usd_per_1000']:.2f} tokens {s['tokens']:,.0f} out {s['output']:,.0f} turns {s['turns']:.1f} median_s {s['median_s']:.0f} limit {s['hit_limit']}")
        for a, b in (("raw", "flong-next"), ("raw-compact", "raw-names"), ("raw-names", "flong"), ("flong", "flong-next"), ("raw-names", "flong-next"), ("raw", "raw-names"), ("raw", "flong"), ("tools", "flong"), ("tools", "raw"), ("raw", "raw-compact"), ("raw", "flong-full"), ("raw-compact", "flong"), ("flong-full", "flong"), ("raw", "flong-next-full"), ("raw-compact", "flong-next"), ("flong-next-full", "flong-next"), ("tools", "flong-next"), ("raw", "flong-pr"), ("flong-next", "flong-pr"), ("raw-py", "flong-py"), ("raw-py", "flong-next-py"), ("flong-py", "flong-next-py")):
            per = pairs(m, a, b)
            if len(per) < 2: continue
            ps, pr, g, (bm, cm, pm) = boot(per, per_success), boot(per, per_run), geo(per), mcnemar(per)
            per_task = {t: sum(y[COST] for _, y in v) / sum(x[COST] for x, _ in v) for t, v in per.items()}
            ratios = list(per_task.values())
            k = sum(x < 1 for x in ratios)
            cell["pairs"][f"{b} vs {a}"] = {"per_success": ps, "per_run": pr, "geo": g, "cheaper": [k, len(ratios), sign(k, len(ratios))], "mcnemar": [bm, cm, pm], "per_task": per_task}
            print(f"  {b} vs {a}: per success {pct(ps[0])} [{pct(ps[1])}, {pct(ps[2])}] p={ps[3]:.4f} | per run {pct(pr[0])} [{pct(pr[1])}, {pct(pr[2])}] | geo {pct(g[0])} [{pct(g[1])}, {pct(g[2])}] | cheaper {k}/{len(ratios)} | passes B-only {bm} A-only {cm} McNemar p={pm:.3f}")
        for full, short in (("flong-full", "flong"), ("flong-next-full", "flong-next")):
            if not all(a in cell["arms"] for a in ("raw", "raw-compact", full, short)): continue
            # The 2x2: brevity (full -> short) and typing (JSON + callTool -> flong's client), as mean per-task log cost ratios.
            arms4 = ("raw", "raw-compact", full, short)
            per = collections.defaultdict(lambda: collections.defaultdict(list))
            for r in m: per[r["task"]][r["arm"]].append(r[COST])
            ts = sorted(t for t in per if all(per[t][a] for a in arms4))
            lg = {t: {a: math.log(st.mean(per[t][a])) for a in arms4} for t in ts}
            effects = {"brevity": lambda d: ((d["raw-compact"] - d["raw"]) + (d[short] - d[full])) / 2,
                       "typing": lambda d: ((d[full] - d["raw"]) + (d[short] - d["raw-compact"])) / 2,
                       "interaction": lambda d: (d[short] - d[full]) - (d["raw-compact"] - d["raw"])}
            rng = random.Random(7); fac = cell["factorial" if short == "flong" else f"factorial {short}"] = {}
            for name, f in effects.items():
                est = st.mean(f(lg[t]) for t in ts)
                xs = sorted(st.mean(f(lg[rng.choice(ts)]) for _ in ts) for _ in range(B))
                fac[name] = [math.exp(est) - 1, math.exp(xs[int(0.025 * B)]) - 1, math.exp(xs[int(0.975 * B) - 1]) - 1]
            print(f"  2x2 with {short} (per-task mean cost):", {k: f"{pct(v[0])} [{pct(v[1])}, {pct(v[2])}]" for k, v in fac.items()})
        prim = sorted([(n, cell["pairs"][n]["per_success"][3]) for n in ("flong vs raw", "flong vs tools") if n in cell["pairs"]], key=lambda x: x[1])
        if len(prim) == 2:
            h = [min(1, 2 * prim[0][1]), max(min(1, 2 * prim[0][1]), prim[1][1])]
            cell["holm"] = {n: q for (n, _), q in zip(prim, h)}
            print("  Holm-adjusted p (cost per success):", {n: round(q, 4) for n, q in cell["holm"].items()})
if "--json" in sys.argv: json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1, default=float)
