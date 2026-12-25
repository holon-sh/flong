"""Inspect progress of a Gemini 4 model root after a pass, write again-clients.jsonl for thrown/lost episodes, and summarize results.

    python gemini_thrown.py <root> [<transcripts folder>]
"""
import collections, json, os, sys

HERE = os.path.dirname(os.path.realpath(__file__))
ARMS = os.path.dirname(HERE)
sys.path[:0] = [HERE, os.path.join(ARMS, "analysis")]
from stage3_rows import results
from stage4_thrown import rows_of

BENCH = {"l": "MCPMark", "a": "MCP-Atlas"}

if __name__ == "__main__":
    root = os.path.realpath(sys.argv[1])
    transcripts = sys.argv[2] if len(sys.argv) > 2 else os.path.join(root, "transcripts")
    rows = rows_of(root, transcripts)
    again = collections.defaultdict(list)
    for r in rows:
        if r["state"] in ("thrown", "lost"):
            again[r["lane"], r["segment"]].append({k: r[k] for k in ("model", "task", "rep", "arm", "at")})
    for lane, segment in {(r["lane"], r["segment"]) for r in rows}:
        path = f"{root}/{lane}/again-{segment}.jsonl"
        if again[lane, segment]:
            open(path, "w").write("".join(json.dumps(a) + "\n" for a in again[lane, segment]))
        elif os.path.exists(path):
            os.remove(path)

    kept = results(rows)
    reps = len(open(f"{root}/efforts").read().strip().split(",")) if os.path.exists(f"{root}/efforts") else 3
    arms_n = len(open(f"{root}/arms").read().strip().split(",")) if os.path.exists(f"{root}/arms") else 2
    planned = collections.Counter(line.split("\t")[0] for line in open(f"{root}/blocks.tsv").read().splitlines()[1:])
    for letter, bench in BENCH.items():
        mine = [r for r in rows if r["lane"].startswith(letter)]
        if not mine:
            continue
        states = collections.Counter(r["state"] for r in mine)
        have = [r for r in kept.values() if r["lane"].startswith(letter)]
        bkey = {"l": "mcpmark", "a": "atlas"}[letter]
        print(
            f"{bench}: records {len(mine)}: "
            + ", ".join(f"{s} {states[s]}" for s in ("kept", "thrown", "lost", "error"))
            + f"; episodes with a result: {len(have)} of {arms_n * reps * planned[bkey]}"
        )
        for r in mine:
            if r["state"] != "kept":
                print(f"   {r['state']:6} {r['lane']} {r['task']} #{r['rep']} {r['arm']} ({r.get('effort')}): {r['why']}")
        ungraded = sum(not r["graded"] for r in have)
        if ungraded:
            print(f"   {ungraded} episodes' answers are not graded yet (judge_args.py)")
        cell = collections.defaultdict(list)
        for r in have:
            cell[r["arm"], r["effort"]].append(r)
        mean = lambda xs: sum(xs) / len(xs)
        print("   client      effort  eps pass  cents/ep     out   think   sec")
        for (arm, effort), v in sorted(cell.items()):
            print(
                f"   {arm:11} {str(effort):7} {len(v):3} {sum(r['pass'] for r in v):4}  "
                f"{100 * mean([r['cost'] for r in v]):8.3f} {mean([r['out'] for r in v]):7.0f} "
                f"{mean([r['thinking'] for r in v]):7.0f} {mean([r['seconds'] for r in v]):5.0f}"
            )
