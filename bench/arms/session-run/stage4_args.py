"""The workflow's arguments for one start of stage 4 (episodes_workflow.js): per lane its relay folder and one
medium-effort session per episode the runner's --plan lists, on the root's model.

    python stage4_args.py <root> <lanes file> <pass> <out.json>

Run it before stage4_start.sh with the same root, lanes file and pass: both ask the runner for the same plan. The
brief is taken from the study's checkout and refused unless it is the frozen one (PROTOCOL.md, "Who answers").
"""
import hashlib, json, os, subprocess, sys

ARMS = "/Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms"
FROZEN = "8b828182cffe784ba3bc82808b1deccd80dddf6b4e7ae54ea7018f0fc6056d5f"
ALIAS = {"claude-sonnet-5-5": "sonnet", "claude-opus-5-5": "opus"}

root, lanes_file, tag, out = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
here = os.path.dirname(os.path.realpath(__file__))
model = open(f"{root}/model").read().strip() if os.path.exists(f"{root}/model") else None
if model not in ALIAS: sys.exit(f"{root}/model names no stage 4 model: run stage4_lanes.py first")
lanes, episodes = [], 0
for line in open(lanes_file):
    if not line.strip(): continue
    name, tasks = line.split()
    r = subprocess.run(["sh", f"{here}/stage4_lane.sh", root, name, tasks, tag, "plan"], capture_output=True, text=True)
    if r.returncode: sys.exit(f"{name}: {r.stderr.strip()[-600:]}")
    for row in r.stdout.splitlines():
        segment, relay, efforts = row.split()
        if os.path.exists(relay): sys.exit(f"{relay} exists: pass {tag} has been started for {name}; give another pass")
        if set(efforts.split(",")) != {"medium"}: sys.exit(f"{name}: the plan asks for {efforts}, and stage 4 runs at medium")
        n = len(efforts.split(","))
        lanes.append({"name": name, "segments": [{"dir": relay, "episodes": "m" * n}]}); episodes += n
brief = subprocess.run(["node", "src/session-relay.mts", "brief", "/LANEDIR", "77777"], capture_output=True, text=True, check=True, cwd=ARMS).stdout
if hashlib.sha256(brief.encode()).hexdigest() != FROZEN: sys.exit(f"the brief {ARMS} prints is not the frozen one (sha256 {hashlib.sha256(brief.encode()).hexdigest()[:16]})")
json.dump({"brief": brief, "lanes": lanes, "model": ALIAS[model], "effort": "medium", "agentType": "model-standin"}, open(out, "w"), indent=1)
print(f"{model}: {len(lanes)} lanes, {episodes} episodes at medium")
