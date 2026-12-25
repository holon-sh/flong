"""Set up a Gemini 4 model's root folder and lane files for MCPMark (51 tasks, 13 lanes) and MCP-Atlas (115 tasks, 6 lanes).

    python gemini_setup.py <root> hydrogen|neon|carbon [<effort>,... [<arm>,...]]

Defaults:
  hydrogen -> low,high,medium,low,high (5 reps/task/arm: 2 low, 1 medium, 2 high)
  neon     -> low,medium,high          (3 reps/task/arm: 1 low, 1 medium, 1 high)
  carbon   -> low,medium,high          (3 reps/task/arm: 1 low, 1 medium, 1 high)
"""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.realpath(__file__))
MODELS = {
    "hydrogen": ("gemini-4-hydrogen", "low,high,medium,low,high"),
    "neon": ("gemini-4-neon", "low,medium,high"),
    "carbon": ("gemini-4-carbon", "low,medium,high"),
}
BLOCKS = 3


def mcpmark_lanes():
    out = []
    for line in open(os.path.join(HERE, "stage3-lanes.txt"), encoding="utf-8"):
        if line.strip():
            lane, tasks = line.split()
            out.append((lane, tasks.split(",")))
    return out


def atlas_tasks():
    frozen = os.path.join(HERE, "study-atlas-tasks.json")
    return [r["task"] for r in json.load(open(frozen, encoding="utf-8"))]


def layout_atlas(ids):
    ordered = sorted(ids, key=lambda i: hashlib.sha256(i.encode()).hexdigest())
    ends = [k * len(ordered) // BLOCKS for k in range(1, BLOCKS)]
    return [(t, 1 + sum(i >= e for e in ends), f"a{i % 6 + 1:02}") for i, t in enumerate(ordered)]


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4, 5) or sys.argv[2] not in MODELS:
        sys.exit(__doc__)
    root = os.path.realpath(sys.argv[1])
    model, default_efforts = MODELS[sys.argv[2]]
    efforts = sys.argv[3] if len(sys.argv) >= 4 else default_efforts
    os.makedirs(os.path.join(root, "transcripts"), exist_ok=True)
    if os.path.exists(f"{root}/model") and open(f"{root}/model").read().strip() != model:
        sys.exit(f"{root} already belongs to {open(f'{root}/model').read().strip()}")
    open(f"{root}/model", "w").write(model + "\n")
    open(f"{root}/efforts", "w").write(efforts + "\n")
    if len(sys.argv) == 5:
        open(f"{root}/arms", "w").write(sys.argv[4] + "\n")

    reps = len(efforts.split(","))
    rows = []

    # Preserve exact stage3-lanes.txt 13-lane assignment for MCPMark.
    m_lanes = mcpmark_lanes()
    with open(f"{root}/lanes-mcpmark.txt", "w") as f:
        for lane, tasks in m_lanes:
            f.write(f"{lane} {','.join(tasks)}\n")
            for t in tasks:
                rows.append(("mcpmark", t, 1, lane))
    m_tasks = sum(len(ts) for _, ts in m_lanes)
    print(f"mcpmark: {m_tasks} tasks, {2 * reps * m_tasks} episodes ({reps} reps/arm), {len(m_lanes)} lanes")

    # Deal exact 115 MCP-Atlas tasks across 6 lanes in 3 blocks so each wave stays <80 ungraded answers/lane.
    dealt = layout_atlas(atlas_tasks())
    rows += [("atlas", *d) for d in dealt]
    for k in range(1, BLOCKS + 1):
        lanes = {}
        for task, block, lane in dealt:
            if block <= k:
                lanes.setdefault(lane, []).append(task)
        with open(f"{root}/lanes-atlas-to-b{k}.txt", "w") as f:
            for lane in sorted(lanes):
                f.write(f"{lane} {','.join(lanes[lane])}\n")
    sizes = [sum(b == k for _, b, _ in dealt) for k in range(1, BLOCKS + 1)]
    print(f"atlas: {len(dealt)} tasks, {2 * reps * len(dealt)} episodes ({reps} reps/arm), blocks of {', '.join(map(str, sizes))}, 6 lanes")

    with open(f"{root}/blocks.tsv", "w") as f:
        f.write("benchmark\ttask\tblock\tlane\n" + "".join("\t".join(map(str, r)) + "\n" for r in rows))
    print(f"{root}: {model} ({efforts})")
