"""The main run stopped early (pilots/pilot9-plan.md, amendment 3). This copies its records, keeping only the
(model, task, run) groups in which all four arms were scored, so every arm is compared on the same tasks and runs.
Transcripts are linked, not copied.

    python analysis/complete_groups.py results/pilot-v9 out_dir
"""
import collections, json, os, sys

src, dst = sys.argv[1].rstrip("/"), sys.argv[2].rstrip("/")
ARMS = {"raw", "raw-compact", "flong-full", "flong"}
for b in ("mcpmark", "atlas-all", "atlas"):
    latest = {}
    for r in map(json.loads, open(f"{src}/{b}/runs.jsonl")):
        if not r.get("harnessError"): latest[(r["model"], r["task"], r["rep"], r["arm"])] = r
    arms = collections.defaultdict(set)
    for (m, t, rep, a) in latest: arms[(m, t, rep)].add(a)
    keep = {k for k, v in arms.items() if v == ARMS}
    os.makedirs(f"{dst}/{b}", exist_ok=True)
    with open(f"{dst}/{b}/runs.jsonl", "w") as f:
        for (m, t, rep, a), r in latest.items():
            if (m, t, rep) in keep: f.write(json.dumps(r) + "\n")
    if not os.path.exists(f"{dst}/{b}/transcripts"): os.symlink(os.path.abspath(f"{src}/{b}/transcripts"), f"{dst}/{b}/transcripts")
    print(f"{b}: {len(keep)} complete groups over {len({t for _, t, _ in keep})} tasks; {len(latest) - 4 * len(keep)} scored records left out")
