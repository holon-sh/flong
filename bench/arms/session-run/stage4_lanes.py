"""Stage 4 (Sonnet, then Opus): a model's root folder and its lanes. The commands of a pass are below.

    python stage4_lanes.py <root> haiku|sonnet|opus [<effort>,<effort> [<arm>,<arm>]]

Writes <root>/model, with efforts given <root>/efforts (the runs at low and high), with arms given <root>/arms (the
clients a lane runs in place of raw,flong-next: pilots/pilot13-plan.md), and three lanes files for each benchmark. A benchmark's tasks are taken in the order of the
SHA-256 of their ids (the rule of stage3_atlas_lanes.py), cut into three blocks, and dealt to the lanes in turn:
13 lanes l01.. for MCPMark's 51 tasks, 6 lanes a01.. for MCP-Atlas's 115. lanes-<benchmark>-to-b<k>.txt holds
blocks 1 to k, so a lane's tasks stand in block order: a start with to-b3 runs block 1 first in every lane, and a
start with to-b1 ends after block 1 (Opus on MCP-Atlas, which goes on only if stage4_go_on.py says so). The order
has no model in it, so Sonnet's blocks are Opus's. <root>/blocks.tsv lists every task's benchmark, block and lane.

One pass of a cell, with R the root, L one of its lanes files and P a pass name not yet used in R:

    python stage4_args.py R L P R/args-P.json
    sh stage4_start.sh R L P                                   in the background
    Workflow episodes_workflow.js with the content of R/args-P.json
    cp <the workflow's folder>/agent-*.jsonl R/transcripts/
    cp <the workflow's folder>/journal.jsonl R/transcripts/P.journal.jsonl
    python stage4_thrown.py R R/transcripts                    the episodes the next pass runs again

A cell is done when stage4_args.py finds nothing left for its to-b3 file. MCPMark runs one cell at a time, and
never beside stage 3's MCPMark lanes: a filesystem task's work folder is named for the task, not for the run.

MCP-Atlas answers are graded afterwards by sessions, as stage 3's are, from R/a*/out-clients/atlas/runs.jsonl
(judge_args.py, judge_start.sh, judge_apply.py). Opus on MCP-Atlas: passes with lanes-atlas-to-b1.txt until none
is left, grade, then

    python stage4_go_on.py R R/transcripts                     last line "GO ON: ..." or "STOP: ..."

and only after GO ON the passes with lanes-atlas-to-b3.txt.
"""
import hashlib, json, os, sys

ARMS = "/Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms"
MODELS = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-5", "opus": "claude-opus-5-5"}
LANES = {"mcpmark": ("l", 13), "atlas": ("a", 6)}
BLOCKS = 3


def tasks_of(bench):
    if bench == "mcpmark":
        here = os.path.dirname(os.path.realpath(__file__))
        return [t for line in open(f"{here}/stage3-lanes.txt") if line.strip() for t in line.split()[1].split(",")]
    return [t["id"] for t in json.load(open(f"{ARMS}/.work/atlas/tasks.json")) if t.get("installed")]


def layout(bench):
    """[(task, block, lane)] in the order the tasks are dealt."""
    letter, lanes = LANES[bench]
    ids = sorted(tasks_of(bench), key=lambda i: hashlib.sha256(i.encode()).hexdigest())
    # Block k ends at task k x n / 3, rounded down: 38 of MCP-Atlas's 115 in block 1, where go_on.py's mark is the
    # protocol's 1.13 standard errors.
    ends = [k * len(ids) // BLOCKS for k in range(1, BLOCKS)]
    return [(t, 1 + sum(i >= e for e in ends), f"{letter}{i % lanes + 1:02}") for i, t in enumerate(ids)]


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4, 5) or sys.argv[2] not in MODELS: sys.exit(__doc__)
    root, model = os.path.realpath(sys.argv[1]), MODELS[sys.argv[2]]
    os.makedirs(f"{root}/transcripts", exist_ok=True)
    if os.path.exists(f"{root}/model") and open(f"{root}/model").read().strip() != model:
        sys.exit(f"{root} is {open(f'{root}/model').read().strip()}'s root: give {sys.argv[2]} another")
    open(f"{root}/model", "w").write(model + "\n")
    if len(sys.argv) >= 4: open(f"{root}/efforts", "w").write(sys.argv[3] + "\n")
    if len(sys.argv) == 5: open(f"{root}/arms", "w").write(sys.argv[4] + "\n")
    rows = []
    for bench in LANES:
        dealt = layout(bench)
        rows += [(bench, *d) for d in dealt]
        for k in range(1, BLOCKS + 1):
            lanes = {}
            for task, block, lane in dealt:
                if block <= k: lanes.setdefault(lane, []).append(task)
            open(f"{root}/lanes-{bench}-to-b{k}.txt", "w").write("".join(f"{lane} {','.join(lanes[lane])}\n" for lane in sorted(lanes)))
        sizes = [sum(b == k for _, b, _ in dealt) for k in range(1, BLOCKS + 1)]
        print(f"{bench}: {len(dealt)} tasks, {2 * len(dealt)} episodes, blocks of {', '.join(map(str, sizes))}, {LANES[bench][1]} lanes")
    open(f"{root}/blocks.tsv", "w").write("benchmark\ttask\tblock\tlane\n" + "".join("\t".join(map(str, r)) + "\n" for r in rows))
    print(f"{root}: {model}")
