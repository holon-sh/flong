"""Numbers for the paper comparing flong (the flong-next arm of pilot 6) with raw JSON in code mode,
with native tool calling as the reference. Same statistic as src/summarize.mts: an arm's total cost
over the paired runs, as a ratio between arms, with 10,000 bootstrap draws of whole tasks.

    python analysis/paper.py results/pilot-v6
"""
import json, math, random, statistics as st, sys, collections

root = sys.argv[1].rstrip("/")
RUNNABLE = {t["id"] for t in json.load(open(".work/atlas/tasks.json")) if t["runnable"] in (True, "True")}
ARMS = {"tools": "native tools", "raw": "raw JSON", "flong-next": "flong"}

def load(cond):
    return [r for r in map(json.loads, open(f"{root}/{cond}/runs.jsonl")) if r["arm"] in ARMS and not r.get("harnessError")]

def boot(tasks, stat, n=10_000, seed=7):
    rng = random.Random(seed)
    xs = sorted(stat([rng.choice(tasks) for _ in tasks]) for _ in range(n))
    return stat(tasks), xs[int(0.025 * n)], xs[int(0.975 * n) - 1]

def paired(rs, a, b, only=None):
    by = collections.defaultdict(dict)
    for r in rs:
        if only is None or r["task"] in only: by[(r["task"], r["rep"])][r["arm"]] = r
    tasks = sorted({t for t, _ in by})
    per = {t: [(g[a], g[b]) for (tt, _), g in by.items() if tt == t and a in g and b in g] for t in tasks}
    sample = lambda ts: [p for t in ts for p in per[t]]
    cost = lambda ts: sum(y["costUsd"] for _, y in sample(ts)) / sum(x["costUsd"] for x, _ in sample(ts)) - 1
    passd = lambda ts: st.mean(y["pass"] - x["pass"] for x, y in sample(ts))
    score = lambda ts: st.mean(y["score"] - x["score"] for x, y in sample(ts))
    toks = lambda r: r["inputTokens"] + r["cacheReadTokens"] + r["cacheWriteTokens"] + r["outputTokens"]
    tokd = lambda ts: sum(toks(y) for _, y in sample(ts)) / sum(toks(x) for x, _ in sample(ts)) - 1
    ps = sample(tasks)
    return {"tasks": len(tasks), "pairs": len(ps), "cost": boot(tasks, cost), "tokens": boot(tasks, tokd), "pass_pp": boot(tasks, passd), "score": boot(tasks, score),
            "only_a": sum(x["pass"] and not y["pass"] for x, y in ps), "only_b": sum(y["pass"] and not x["pass"] for x, y in ps),
            "per_task": {t: sum(y["costUsd"] for _, y in per[t]) / sum(x["costUsd"] for x, _ in per[t]) for t in tasks}}

out = {}
for cond in ("atlas", "atlas-all"):
    rs = load(cond); c = out[cond] = {"arms": {}, "comparisons": {}}
    for arm in ARMS:
        a = [r for r in rs if r["arm"] == arm]
        c["arms"][arm] = {"runs": len(a), "passed": sum(r["pass"] for r in a), "score": st.mean(r["score"] for r in a),
            "usd_per_run": st.mean(r["costUsd"] for r in a), "usd_per_success": sum(r["costUsd"] for r in a) / max(1, sum(r["pass"] for r in a)),
            "uncached_in": st.mean(r["inputTokens"] for r in a), "cache_write": st.mean(r["cacheWriteTokens"] for r in a),
            "cache_read": st.mean(r["cacheReadTokens"] for r in a), "output": st.mean(r["outputTokens"] for r in a),
            "turns": st.mean(r["turns"] for r in a), "programs": st.mean(r["programs"] for r in a), "reads": st.mean(r["reads"] for r in a),
            "median_seconds": st.median(r["seconds"] for r in a), "median_tool_calls": st.median(r["toolCalls"] for r in a),
            "hit_limit": sum(r["stop"] in ("max_turns", "max_tool_calls", "max_tokens") for r in a)}
    for a, b in (("raw", "flong-next"), ("tools", "raw"), ("tools", "flong-next")):
        c["comparisons"][f"{b} vs {a}"] = paired(rs, a, b)
    c["comparisons"]["flong-next vs raw, 9 runnable tasks"] = paired(rs, "raw", "flong-next", RUNNABLE)
    c["comparisons"]["flong-next vs raw, 16 other tasks"] = paired(rs, "raw", "flong-next", {r["task"] for r in rs} - RUNNABLE)

pct = lambda x: f"{100 * x:+.1f}%"
for cond, c in out.items():
    print(f"== {cond}")
    for arm, m in c["arms"].items():
        print(f"  {arm:11} " + " ".join(f"{k}={v:.4g}" if isinstance(v, float) else f"{k}={v}" for k, v in m.items()))
    for k, m in c["comparisons"].items():
        e, lo, hi = m["cost"]; te, tlo, thi = m["tokens"]; p, plo, phi = m["pass_pp"]; s, slo, shi = m["score"]
        print(f"  {k:38} tasks {m['tasks']:2} cost {pct(e)} [{pct(lo)}, {pct(hi)}]  tokens {pct(te)} [{pct(tlo)}, {pct(thi)}]  pass {100*p:+.1f}pp [{100*plo:+.1f}, {100*phi:+.1f}]  score {s:+.3f} [{slo:+.3f}, {shi:+.3f}]  only a {m['only_a']} only b {m['only_b']}")
    pt = c["comparisons"]["flong-next vs raw"]["per_task"]
    print("  per-task cost ratio flong/raw:", " ".join(f"{t[-6:]}{'*' if t in RUNNABLE else ''}={v:.2f}" for t, v in sorted(pt.items(), key=lambda kv: kv[1])))
    print("  tasks where flong is cheaper:", sum(v < 1 for v in pt.values()), "of", len(pt))
json.dump(out, open(f"{root}/paper.json", "w"), indent=1, default=float)
