"""Copies a run's records, keeping only the (model, task, run) groups in which every arm that model ran was scored,
so every arm is compared on the same tasks and runs (pilot 9 stopped early; in pilot 10 Sonnet ran four arms and
Haiku five). Transcripts are linked, not copied.

    python analysis/complete_groups.py results/pilot-v9 out_dir
"""
import collections, json, os, sys

src, dst = sys.argv[1].rstrip("/"), sys.argv[2].rstrip("/")
for b in ("mcpmark", "atlas-all", "atlas"):
    if not os.path.exists(f"{src}/{b}/runs.jsonl"): continue  # a run need not have every set
    latest = {}
    for r in map(json.loads, open(f"{src}/{b}/runs.jsonl")):
        if not r.get("harnessError"): latest[(r["model"], r["task"], r["rep"], r["arm"])] = r
    arms = collections.defaultdict(set)
    for (m, t, rep, a) in latest: arms[(m, t, rep)].add(a)
    ran = collections.defaultdict(set)  # every arm each model ran
    for (m, t, rep, a) in latest: ran[m].add(a)
    keep = {k for k, v in arms.items() if v == ran[k[0]]}
    os.makedirs(f"{dst}/{b}", exist_ok=True)
    with open(f"{dst}/{b}/runs.jsonl", "w") as f:
        for (m, t, rep, a), r in latest.items():
            if (m, t, rep) in keep: f.write(json.dumps(r) + "\n")
    if not os.path.exists(f"{dst}/{b}/transcripts"): os.symlink(os.path.abspath(f"{src}/{b}/transcripts"), f"{dst}/{b}/transcripts")
    kept = sum(len(ran[m]) for (m, _, _) in keep)
    print(f"{b}: {len(keep)} complete groups over {len({t for _, t, _ in keep})} tasks; {len(latest) - kept} scored records left out")
