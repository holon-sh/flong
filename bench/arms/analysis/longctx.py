"""Sensitivity of Haiku costs to Haiku 5.5's long-prompt tier ($0.50 in / $2.50 out above 100K prompt tokens,
5x the base; the harness prices every request at the base tier). Per-turn prompt size is estimated from the
transcript: prompt_k = base + chars before turn k / 3.5, with base (system + tool definitions) set per episode
so that the turns' prompts sum to the recorded input + cache read + cache write tokens. Requests above 100K are
repriced at 5x (input, cache and output alike). Records keep only per-episode totals, so this is an estimate.

    cd bench/arms && python3 <this> results/pilot-v7
"""
import json, glob, sys, collections, statistics as st
root = sys.argv[1].rstrip("/")
for bench in ("mcpmark", "atlas-all", "atlas"):
    recs = {}
    for l in open(f"{root}/{bench}/runs.jsonl"):
        r = json.loads(l)
        if not r.get("harnessError") and r["model"] == "claude-haiku-5-5": recs[(r["task"].replace("/", "_"), r["rep"], r["arm"])] = r
    agg = collections.defaultdict(lambda: collections.Counter())
    for f in glob.glob(f"{root}/{bench}/transcripts/claude-haiku-5-5__*.json"):
        _, task, rep, arm = f.rsplit("/", 1)[1][:-5].split("__"); r = recs.get((task, int(rep), arm))
        if not r: continue
        t = json.load(open(f)); before = []; chars = len(t["prompt"])
        for m in t["messages"][1:]:
            if m["role"] == "assistant":
                before.append(chars)
                for b in m["content"]: chars += len(json.dumps(b))
            else:
                chars += len(m["content"]) if isinstance(m["content"], str) else len(json.dumps(m["content"]))
        K = len(before) or 1
        total_in = r["inputTokens"] + r["cacheReadTokens"] + r["cacheWriteTokens"]
        base = max(0, (total_in - sum(c / 3.5 for c in before)) / K)
        prompts = [base + c / 3.5 for c in before]
        over = [p > 100_000 for p in prompts]
        share = sum(p for p, o in zip(prompts, over) if o) / max(1, sum(prompts))  # share of input tokens in long requests
        out_share = sum(over) / K  # output assumed even across turns
        p_in = r["costUsd"] - r["outputTokens"] * 0.5e-6
        repriced = p_in * (1 + 4 * share) + r["outputTokens"] * 0.5e-6 * (1 + 4 * out_share)
        a = agg[arm]; a["episodes"] += 1; a["requests"] += K; a["over"] += sum(over); a["eps_over"] += any(over)
        a["cost"] += r["costUsd"]; a["repriced"] += repriced
    for arm in ("tools", "raw", "flong"):
        a = agg[arm]
        print(f"{bench:9} {arm:5} episodes {a['episodes']:3}  requests over 100K: {a['over']:4} of {a['requests']:5} ({100*a['over']/a['requests']:.1f}%) in {a['eps_over']} episodes;  cost per 1k runs ${1000*a['cost']/a['episodes']:.2f} -> ${1000*a['repriced']/a['episodes']:.2f} ({100*(a['repriced']/a['cost']-1):+.1f}%)")
