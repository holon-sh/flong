"""Stage 4: after a start has ended, list the episodes to run again and say where the model stands.

    python stage4_thrown.py <root> <transcripts folder>

stage3_thrown.py's step for a stage 4 root, with one more reason to throw an episode away: its session ran on
another model than its record names. A session's model is set where the session starts, as its effort is, and
nothing on the runner's side can see it. Writes <root>/<lane>/again-clients.jsonl.
"""
import collections, json, os, sys

here = os.path.dirname(os.path.realpath(__file__))
arms = os.path.dirname(here)
sys.path[:0] = [here, os.path.join(arms, "analysis")]
import session_tokens
from stage3_rows import episodes, results

BENCH = {"l": "MCPMark", "a": "MCP-Atlas"}


def rows_of(root, transcripts):
    """stage3_rows.episodes, with a kept row thrown if its session's model is not its record's."""
    ran, measure_all = {}, session_tokens.measure_all

    def keeping(paths):
        measured, rest = measure_all(paths)
        for m in measured:
            if m["relay"]: ran[os.path.realpath(m["relay"]), m["episode"]] = m["model"]
        return measured, rest

    session_tokens.measure_all = keeping
    try: rows = episodes(arms, root, transcripts)
    finally: session_tokens.measure_all = measure_all
    for r in rows:
        if r["state"] == "kept" and ran.get((r["relay"], r["episode"])) != r["model"]:
            r.update(state="thrown", why=f"its session ran on {ran.get((r['relay'], r['episode']))}")
    return rows


if __name__ == "__main__":
    root, transcripts = os.path.realpath(sys.argv[1]), sys.argv[2]
    rows = rows_of(root, transcripts)
    again = collections.defaultdict(list)
    for r in rows:
        if r["state"] in ("thrown", "lost"): again[r["lane"], r["segment"]].append({k: r[k] for k in ("model", "task", "rep", "arm", "at")})
    for lane, segment in {(r["lane"], r["segment"]) for r in rows}:
        path = f"{root}/{lane}/again-{segment}.jsonl"
        if again[lane, segment]: open(path, "w").write("".join(json.dumps(a) + "\n" for a in again[lane, segment]))
        elif os.path.exists(path): os.remove(path)

    kept = results(rows)
    planned = collections.Counter(line.split("\t")[0] for line in open(f"{root}/blocks.tsv").read().splitlines()[1:])
    for letter, bench in BENCH.items():
        mine = [r for r in rows if r["lane"].startswith(letter)]
        if not mine: continue
        states = collections.Counter(r["state"] for r in mine)
        have = [r for r in kept.values() if r["lane"].startswith(letter)]
        print(f"{bench}: records {len(mine)}: " + ", ".join(f"{s} {states[s]}" for s in ("kept", "thrown", "lost", "error"))
              + f"; episodes with a result: {len(have)} of {2 * planned[{'l': 'mcpmark', 'a': 'atlas'}[letter]]}")
        for r in mine:
            if r["state"] != "kept": print(f"   {r['state']:6} {r['lane']} {r['task']} #{r['rep']} {r['arm']}: {r['why']}")
        ungraded = sum(not r["graded"] for r in have)
        if ungraded: print(f"   {ungraded} of these episodes' answers are not graded yet (judge_args.py): they are counted below as not passed")
        cell = collections.defaultdict(list)
        for r in have: cell[r["arm"]].append(r)
        mean = lambda xs: sum(xs) / len(xs)
        print("   client: episodes, passes, cost per episode (cents), output tokens, thinking tokens, seconds (means)")
        for arm, v in sorted(cell.items()):
            print(f"   {arm:11} {len(v):4} {sum(r['pass'] for r in v):4}  {100 * mean([r['cost'] for r in v]):.3f}  {mean([r['out'] for r in v]):7.0f}  {mean([r['thinking'] for r in v]):7.0f}  {mean([r['seconds'] for r in v]):5.0f}")
