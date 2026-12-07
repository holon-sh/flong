"""Cost per run without the first request's prompt prefix (an added sensitivity check, written after pilot 10's data
showed it was needed). Arms whose instructions are identical (raw-compact and raw-names) share cached prompt prefixes
across episodes, so they pay less to write the first request's prefix for a reason unrelated to the clients. This
recomputes each episode's cost from its per-request usage (perTurn), leaving out the input side of its first request,
and compares arms as the geometric mean over tasks of per-task cost ratios, and in cost per successful run (the primary
measure), each with a 95% interval over tasks.

    python analysis/prefix_sensitivity.py results/<run, complete groups> [--json out.json]
"""
import collections, json, math, os, random, statistics as st, sys

root = sys.argv[1].rstrip("/")
PRICE = {"claude-haiku-5-5": (0.1, 0.5, 0.01), "claude-sonnet-5-5": (2, 10, 0.1), "claude-opus-5-5": (4, 20, 0.2)}
TIER = {"claude-haiku-5-5": (100_000, 5)}
STEPS = (("raw", "flong-next"), ("raw", "raw-compact"), ("raw-compact", "raw-names"), ("raw-names", "flong"), ("flong", "flong-next"), ("raw-names", "flong-next"),
         ("raw", "flong"), ("raw-compact", "flong"), ("flong-full", "flong"), ("raw", "flong-full"),  # the main run's 2x2
         ("raw-compact", "flong-next"), ("flong-next-full", "flong-next"), ("raw", "flong-next-full"))  # pilot 11's
FACTORIAL = {"brevity": ((1, "raw-compact"), (1, "flong"), (-1, "raw"), (-1, "flong-full")),
             "typing": ((1, "flong-full"), (1, "flong"), (-1, "raw"), (-1, "raw-compact")),
             "interaction": ((2, "raw"), (2, "flong"), (-2, "raw-compact"), (-2, "flong-full"))}  # each sum is halved below; the same effects as compare.py's 2x2

def cost_without_prefix(r):
    pin, pout, pread = PRICE[r["model"]]
    above, factor = TIER.get(r["model"], (math.inf, 1))
    def c(i, rd, w, o): return (i * pin + w * pin * 1.25 + rd * pread + o * pout) / 1e6 * (factor if i + rd + w > above else 1)
    turns = r["perTurn"]
    i, rd, w, o = turns[0]
    return sum(c(*t) for t in turns) - c(i, rd, w, o) + c(0, 0, 0, o)  # keep the first request's output

out = {}
for bench in ("mcpmark", "atlas-all", "atlas"):
    p = f"{root}/{bench}/runs.jsonl"
    if not os.path.exists(p): continue
    rs = [r for r in map(json.loads, open(p)) if not r.get("harnessError") and r.get("perTurn")]
    for model in sorted({r["model"] for r in rs}):
        per = collections.defaultdict(lambda: collections.defaultdict(list))
        passes = collections.defaultdict(lambda: collections.defaultdict(list))
        for r in rs:
            if r["model"] == model:
                per[r["task"]][r["arm"]].append(cost_without_prefix(r)); passes[r["task"]][r["arm"]].append(bool(r.get("pass")))
        cell = out[f"{bench}|{model}"] = {}
        for a, b in STEPS:
            ts = [t for t in per if per[t][a] and per[t][b]]
            if len(ts) < 2: continue
            lr = {t: math.log(st.mean(per[t][b])) - math.log(st.mean(per[t][a])) for t in ts}
            rng = random.Random(7); xs = sorted(st.mean(lr[rng.choice(ts)] for _ in ts) for _ in range(10_000))
            cell[f"{b} vs {a}"] = [math.exp(st.mean(lr.values())) - 1, math.exp(xs[250]) - 1, math.exp(xs[9749]) - 1]
            # The primary measure: total cost over passes, the ratio of b to a, with a 95% interval over tasks.
            def per_success(sample):
                ca, cb = sum(sum(per[t][a]) for t in sample), sum(sum(per[t][b]) for t in sample)
                pa, pb = sum(sum(passes[t][a]) for t in sample), sum(sum(passes[t][b]) for t in sample)
                return (cb / pb) / (ca / pa) - 1 if pa and pb else None
            rng = random.Random(7); ys = sorted(y for y in (per_success([rng.choice(ts) for _ in ts]) for _ in range(10_000)) if y is not None)
            cell.setdefault("per_success", {})[f"{b} vs {a}"] = [per_success(ts), ys[int(0.025 * len(ys))], ys[int(0.975 * len(ys)) - 1]]
        for full, short in (("flong-full", "flong"), ("flong-next-full", "flong-next")):
            ts = [t for t in per if all(per[t][x] for x in ("raw", "raw-compact", short, full))]
            if len(ts) < 2: continue
            swap = {"flong": short, "flong-full": full}
            for name, terms in FACTORIAL.items():
                lr = {t: sum(w * math.log(st.mean(per[t][swap.get(x, x)])) for w, x in terms) / 2 for t in ts}
                rng = random.Random(7); xs = sorted(st.mean(lr[rng.choice(ts)] for _ in ts) for _ in range(10_000))
                cell[name if short == "flong" else f"{name} ({short})"] = [math.exp(st.mean(lr.values())) - 1, math.exp(xs[250]) - 1, math.exp(xs[9749]) - 1]
        print(f"{bench}|{model}: " + "; ".join(f"{k} {100*v[0]:+.1f}% [{100*v[1]:+.1f}, {100*v[2]:+.1f}]" for k, v in cell.items() if k != "per_success"))
        print("  per success: " + "; ".join(f"{k} {100*v[0]:+.1f}% [{100*v[1]:+.1f}, {100*v[2]:+.1f}]" for k, v in cell["per_success"].items() if k in ("flong vs raw", "flong-next vs raw")))
if "--json" in sys.argv: json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)
