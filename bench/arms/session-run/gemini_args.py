"""Generate workflow arguments JSON for one pass of a Gemini 4 model root.

    python gemini_args.py <root> <lanes file> <pass> <out.json>
"""
import collections, json, os, subprocess, sys

HERE = os.path.dirname(os.path.realpath(__file__))
ARMS = os.path.dirname(HERE)
DISPLAY = {
    "gemini-4-hydrogen": "Gemini Hydrogen",
    "gemini-4-neon": "Gemini Neon",
    "gemini-4-carbon": "Gemini Carbon",
}
LETTER = {"low": "l", "medium": "m", "high": "h"}

root, lanes_file, tag, out = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
model = open(f"{root}/model").read().strip() if os.path.exists(f"{root}/model") else None
if model not in DISPLAY:
    sys.exit(f"{root}/model names no Gemini 4 model: run gemini_setup.py first")
levels = set(open(f"{root}/efforts").read().strip().split(",")) if os.path.exists(f"{root}/efforts") else {"low", "medium", "high"}

lanes, count = [], collections.Counter()
for line in open(lanes_file, encoding="utf-8"):
    if not line.strip():
        continue
    name, tasks = line.split()
    r = subprocess.run(["sh", f"{HERE}/gemini_lane.sh", root, name, tasks, tag, "plan"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"{name}: {r.stderr.strip()[-600:]}")
    for row in r.stdout.splitlines():
        parts = row.split()
        if len(parts) < 3:
            continue
        segment, relay, efforts = parts
        if os.path.exists(relay):
            sys.exit(f"{relay} exists: pass {tag} has already been started for {name}; give another pass")
        eff_list = efforts.split(",")
        if not set(eff_list) <= levels:
            sys.exit(f"{name}: plan asks for {efforts}, but {root} runs at {','.join(sorted(levels))}")
        lanes.append({"name": name, "segments": [{"dir": relay, "episodes": "".join(LETTER[e] for e in eff_list)}]})
        for e in eff_list:
            count[e] += 1

brief = subprocess.run(["node", "src/session-relay.mts", "brief", "/LANEDIR", "77777"], capture_output=True, text=True, check=True, cwd=ARMS).stdout
payload = {
    "brief": brief,
    "lanes": lanes,
    "model_base": DISPLAY[model],
    "agent_type": "bench-standin",
    "transcripts_dir": os.path.join(root, "transcripts"),
    "manifest_path": os.path.join(root, f"manifest-{tag}.jsonl"),
}
json.dump(payload, open(out, "w", encoding="utf-8"), indent=1)
print(f"{model}: {len(lanes)} lanes, {sum(count.values())} episodes ({', '.join(f'{e}:{n}' for e, n in sorted(count.items()))})")
