"""Opus on MCP-Atlas after block 1: whether it runs blocks 2 and 3 (PROTOCOL.md, "Blocks and stopping").

    python stage4_go_on.py <root> <transcripts folder> [--incomplete]

Block 1's episodes must each have a kept, graded result (stage4_thrown.py, judge_apply.py); --incomplete decides
without the ones it lists, for an episode the runner has given up on. Writes each MCP-Atlas episode's result to
<root>/go-on/atlas/runs.jsonl, its cost the one stage 4 reports (from the answering session's token counts, where
the runner's own record holds the relay's estimate), and runs analysis/go_on.py on that file with the benchmark's
task count as --planned. The last line is go_on.py's: "GO ON: ..." or "STOP: ...".
"""
import json, os, subprocess, sys

here = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, here)
from stage3_rows import results


def merged(rows):
    """One go_on.py record per MCP-Atlas episode with a kept result."""
    return [{"model": r["model"], "task": r["task"], "rep": r["rep"], "arm": r["arm"], "costUsdTiered": r["cost"], "pass": r["pass"],
             **({} if r["graded"] else {"grade": {"pending": True}})} for r in results(rows).values() if r["lane"].startswith("a")]


if __name__ == "__main__":
    from stage4_thrown import rows_of
    root, transcripts, incomplete = os.path.realpath(sys.argv[1]), sys.argv[2], "--incomplete" in sys.argv[3:]
    model = open(f"{root}/model").read().strip()
    blocks = [line.split("\t") for line in open(f"{root}/blocks.tsv").read().splitlines()[1:]]
    planned = [task for bench, task, block, lane in blocks if bench == "atlas"]
    first = [task for bench, task, block, lane in blocks if bench == "atlas" and block == "1"]
    records = merged(rows_of(root, transcripts))
    have = {(r["task"], r["arm"]) for r in records if not r.get("grade")}
    missing = [f"{task} {arm}" for task in first for arm in ("raw", "flong-next") if (task, arm) not in have]
    if missing:
        print(f"{len(missing)} of block 1's {2 * len(first)} episodes have no kept, graded result: " + "; ".join(missing[:8]) + (" ..." if len(missing) > 8 else ""), flush=True)
        if not incomplete: sys.exit("finish block 1 and its grading first (--incomplete decides without them)")
        records = [r for r in records if not r.get("grade")]
    os.makedirs(f"{root}/go-on/atlas", exist_ok=True)
    open(f"{root}/go-on/atlas/runs.jsonl", "w").write("".join(json.dumps(r) + "\n" for r in records))
    command = [sys.executable, os.path.join(os.path.dirname(here), "analysis", "go_on.py"), f"{root}/go-on", "--bench", "atlas", "--model", model, "--planned", str(len(planned))]
    print(" ".join(command), flush=True)
    sys.exit(subprocess.run(command).returncode)
