"""Stage 3: after a start has ended, list the episodes to run again and say where the stage stands.

    python stage3_thrown.py <bench/arms> <root> <transcripts folder>

Writes <root>/<lane>/again-<segment>.jsonl: every record so far that was thrown away or lost (stage3_rows.py), one a
line. The runner keeps those records and runs their episodes again (--again), at the level they had.
"""
import collections, json, os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from stage3_rows import episodes, results

arms, root, transcripts = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3]
rows = episodes(arms, root, transcripts)
again = collections.defaultdict(list)
for r in rows:
    if r["state"] in ("thrown", "lost"): again[r["lane"], r["segment"]].append({k: r[k] for k in ("model", "task", "rep", "arm", "at")})
for lane, segment in {(r["lane"], r["segment"]) for r in rows}:
    path = f"{root}/{lane}/again-{segment}.jsonl"
    if again[lane, segment]: open(path, "w").write("".join(json.dumps(a) + "\n" for a in again[lane, segment]))
    elif os.path.exists(path): os.remove(path)

kept = results(rows)
states = collections.Counter(r["state"] for r in rows)
print(f"records {len(rows)}: " + ", ".join(f"{s} {states[s]}" for s in ("kept", "thrown", "lost", "error")) + f"; episodes with a result: {len(kept)}")
for r in rows:
    if r["state"] != "kept": print(f"   {r['state']:6} {r['lane']} {r['task']} #{r['rep']} {r['arm']} ({r['effort']}): {r['why']}")
ungraded = sum(not r["graded"] for r in kept.values())
if ungraded: print(f"{ungraded} of these episodes' answers are not graded yet (judge_args.py): they are counted below as not passed")
cell = collections.defaultdict(list)
for r in kept.values(): cell[r["arm"], r["effort"]].append(r)
print("client, effort: episodes, passes, cost per episode (cents), output tokens, thinking tokens, seconds (means)")
mean = lambda xs: sum(xs) / len(xs)
for (arm, effort), v in sorted(cell.items()):
    print(f"   {arm:11} {effort:7} {len(v):4} {sum(r['pass'] for r in v):4}  {100 * mean([r['cost'] for r in v]):.3f}  {mean([r['out'] for r in v]):7.0f}  {mean([r['thinking'] for r in v]):7.0f}  {mean([r['seconds'] for r in v]):5.0f}")
mixed = [r for r in kept.values() if r["flong"] != next(iter(kept.values()))["flong"] and r["arm"] != "tools"]
if mixed: print(f"WARNING: {len(mixed)} episodes were made with another flong build than the first")
