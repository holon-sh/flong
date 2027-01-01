"""The workflow's arguments for one start of stage 3 (episodes_workflow.js): per lane, each segment's relay folder
and its episodes' effort levels in order, as the runner's --plan gives them.

    python stage3_args.py <root> <lanes file> <pass> <out.json> [<lane script>]

Run it before stage3_start.sh with the same root, lanes file, pass and lane script: both ask the runner for the same
plan. The lane script is stage3_lane.sh (MCPMark) unless another is named: stage3_atlas_lane.sh for MCP-Atlas.
"""
import collections, json, os, subprocess, sys

root, lanes_file, tag, out = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
here = os.path.dirname(os.path.realpath(__file__))
lane_script = sys.argv[5] if len(sys.argv) > 5 else "stage3_lane.sh"
letter = {"low": "l", "medium": "m", "high": "h"}
lanes, count = [], collections.Counter()
for line in open(lanes_file):
    if not line.strip(): continue
    name, tasks = line.split()
    r = subprocess.run(["sh", f"{here}/{lane_script}", root, name, tasks, tag, "plan"], capture_output=True, text=True)
    if r.returncode: sys.exit(f"{name}: {r.stderr.strip()[-600:]}")
    segments = []
    for row in r.stdout.splitlines():
        parts = row.split()
        if len(parts) < 3: continue  # a segment with nothing left to run
        segment, relay, efforts = parts
        if os.path.exists(relay): sys.exit(f"{relay} exists: pass {tag} has been started for {name}; give another pass")
        segments.append({"dir": relay, "episodes": "".join(letter[e] for e in efforts.split(","))})
        for e in efforts.split(","): count[segment, e] += 1
    if segments: lanes.append({"name": name, "segments": segments})
brief = subprocess.run(["node", "src/session-relay.mts", "brief", "/LANEDIR", "77777"], capture_output=True, text=True, check=True, cwd=os.path.dirname(here)).stdout
json.dump({"brief": brief, "lanes": lanes, "model": "haiku", "agentType": "model-standin"}, open(out, "w"), indent=1)
print(f"{len(lanes)} lanes, {sum(count.values())} episodes:", ", ".join(f"{s} {e} {n}" for (s, e), n in sorted(count.items())))
