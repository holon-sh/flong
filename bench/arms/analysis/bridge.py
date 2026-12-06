"""Bridge from raw JSON's cost to flong's, per cell: dollars per 1,000 runs spent reading API
descriptions, in the turns after a tool-name error, and on everything else. Uses analysis/ceiling.py's
pricing (each result written to the cache once and re-read on every later turn; a recovery turn is
priced at the episode's mean output per turn plus its context re-read), at each model's prices.

    python analysis/bridge.py results/<run> out.json
"""
import json, os, sys, glob, importlib.util, collections

root, out = sys.argv[1].rstrip("/"), sys.argv[2]
argv, sys.argv = sys.argv, ["ceiling"]  # ceiling.py's main loop reads sys.argv[1:]; give it none
spec = importlib.util.spec_from_file_location("ceiling", "analysis/ceiling.py"); ceiling = importlib.util.module_from_spec(spec); spec.loader.exec_module(ceiling)
sys.argv = argv

res = {}
for bench in ("mcpmark", "atlas-all", "atlas"):
    if not os.path.exists(f"{root}/{bench}/runs.jsonl"): continue
    recs = {}
    for l in open(f"{root}/{bench}/runs.jsonl"):
        r = json.loads(l)
        if not r.get("harnessError"): recs[(r["model"], r["task"].replace("/", "_"), r["rep"], r["arm"])] = r
    for model in sorted({k[0] for k in recs}):
        cell = res[f"{bench}|{model}"] = {}
        for pair in (("raw", "flong"), ("raw", "raw-compact"), ("raw", "flong-full"), ("raw-py", "flong-py"), ("raw-py", "flong-next-py")):
            for arm in pair:
                rows = []
                for f in glob.glob(f"{root}/{bench}/transcripts/{model}__*__{arm}.json"):
                    _, task, rep, _ = f.rsplit("/", 1)[1][:-5].split("__")
                    r = recs.get((model, task, int(rep), arm))
                    if r: rows.append(ceiling.episode(f, r))
                if not rows: continue
                n = len(rows); cost = sum(r[0] for r in rows) / n * 1000; desc = sum(r[1] for r in rows) / n * 1000; guess = sum(r[2] for r in rows) / n * 1000
                cell[arm] = {"n": n, "cost": cost, "desc": desc, "guess": guess, "else": cost - desc - guess}
            if not all(arm in cell for arm in pair): continue
            raw, fl = (cell[arm] for arm in pair)
            d = fl["cost"] - raw["cost"]
            print(f"{bench:9} {model[7:-4]:6} {pair[0]} ${raw['cost']:.2f} -> {pair[1]} ${fl['cost']:.2f} per 1k runs: desc {fl['desc'] - raw['desc']:+.2f}  names {fl['guess'] - raw['guess']:+.2f}  else {fl['else'] - raw['else']:+.2f}" + (f"  (desc = {100 * (fl['desc'] - raw['desc']) / d:.0f}% of the change)" if d < 0 else ""))
json.dump(res, open(out, "w"), indent=1)
