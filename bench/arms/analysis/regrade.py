"""A copy of one or more result roots in which every MCP-Atlas answer carries one judge's grade, so every analysis
uses the same grader. The grades come from judge files written by src/judge-second.mts (one row per answer, keyed
bench|model|task|rep|arm, with second, secondPass and perClaim).

    python analysis/regrade.py out_root judge.jsonl[,judge2.jsonl] results/<run> [results/<run2> ...]

For each MCP-Atlas set (atlas-all, atlas): the latest scored record per key (as judge-second.mts reads them) takes
pass, score and grade from its judge row; the original grade is kept under grade.firstJudge. A scored record with no
judge row is left out and counted. Harness-error records are copied as they are (every analysis skips them).
MCPMark records are copied unchanged. Several roots are merged set by set (pilot 7 and its Opus cells, say).
Transcripts are not copied: each set's transcripts folder is a link to the first root's, or a folder of links when
the roots are merged.
"""
import collections, json, os, sys

out, judges, roots = sys.argv[1].rstrip("/"), sys.argv[2].split(","), [r.rstrip("/") for r in sys.argv[3:]]
key = lambda r: f"{r['bench']}|{r['model']}|{r['task']}|{r['rep']}|{r['arm']}"
rows = {}
for f in judges:
    for row in map(json.loads, open(f)): rows[row["key"]] = row

for bench in ("mcpmark", "atlas-all", "atlas"):
    present = [r for r in roots if os.path.exists(f"{r}/{bench}/runs.jsonl")]
    if not present: continue
    os.makedirs(f"{out}/{bench}", exist_ok=True)
    counts = collections.Counter()
    with open(f"{out}/{bench}/runs.jsonl", "w") as f:
        for root in present:
            records = [json.loads(l) for l in open(f"{root}/{bench}/runs.jsonl")]
            if bench == "mcpmark":
                for r in records: f.write(json.dumps(r) + "\n")
                counts["copied"] += len(records)
                continue
            latest = {}
            for r in records:
                if r.get("harnessError"):
                    f.write(json.dumps(r) + "\n"); counts["harness errors copied"] += 1
                else: latest[key(r)] = r
            for k, r in latest.items():
                row = rows.get(k)
                if row is None: counts["scored, no judge row: left out"] += 1; continue
                r = dict(r)
                r["grade"] = {"judge": row.get("judge"), "perClaim": row.get("perClaim"), "usd": row.get("usd"), "firstJudge": r.get("grade")}
                r["pass"], r["score"] = bool(row["secondPass"]), row["second"]
                f.write(json.dumps(r) + "\n"); counts["regraded"] += 1
    # Transcripts: a link to the one root's folder, or a folder of links to every root's files.
    t = f"{out}/{bench}/transcripts"
    if not os.path.lexists(t):
        if len(present) == 1: os.symlink(os.path.abspath(f"{present[0]}/{bench}/transcripts"), t)
        else:
            os.makedirs(t)
            for root in present:
                src = os.path.abspath(f"{root}/{bench}/transcripts")
                for name in os.listdir(src):
                    if not os.path.lexists(f"{t}/{name}"): os.symlink(f"{src}/{name}", f"{t}/{name}")
    print(f"{bench}: " + ", ".join(f"{v} {k}" for k, v in counts.items()))
