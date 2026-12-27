"""The workflow's arguments for one judging pass (episodes_workflow.js): per lane, its relay folder and how many
answers its sessions judge, one session an answer, as src/judge-session.mts plans them.

    python judge_args.py <judge folder> <pass> <lanes> <out.json> <runs.jsonl>...

Run it before judge_start.sh with the same folder, pass, lanes and files: both take the plan from the same records.
The sessions are the stand-in type at medium effort, on the model the records name as their judge.
"""
import collections, json, os, subprocess, sys

folder, tag, lanes, out = os.path.realpath(sys.argv[1]), sys.argv[2], int(sys.argv[3]), sys.argv[4]
files = [os.path.realpath(f) for f in sys.argv[5:]]
arms = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
judge = os.environ.get("ATLAS_JUDGE", "claude-sonnet-5-5")
alias = {
    "claude-haiku-5-5": "haiku",
    "claude-sonnet-5-5": "sonnet",
    "claude-opus-5-5": "opus",
    "gemini-4-hydrogen": "Gemini Hydrogen",
    "gemini-4-neon": "Gemini Neon",
    "gemini-4-carbon": "Gemini Carbon",
}
if judge not in alias: sys.exit(f"{judge} is not a model a session can stand in for")
r = subprocess.run(["node", "src/judge-session.mts", "plan", "--lanes", str(lanes), *files], capture_output=True, text=True, cwd=arms)
if r.returncode: sys.exit(r.stderr.strip()[-600:])
plan = [json.loads(line)["plan"] for line in r.stdout.splitlines() if line.startswith('{"plan"')]
answers = collections.Counter(p["lane"] for p in plan)
relay = lambda i: f"{folder}/relay-{tag}-{i}"
for i in answers:
    if os.path.exists(relay(i)): sys.exit(f"{relay(i)} exists: pass {tag} has been started; give another pass")
brief = subprocess.run(["node", "src/session-relay.mts", "judge-brief", "/LANEDIR", "77777"], capture_output=True, text=True, check=True, cwd=arms).stdout
json.dump({
    "brief": brief,
    "lanes": [{"name": f"judge{i}", "dir": relay(i), "episodes": n} for i, n in sorted(answers.items())],
    "model": alias[judge],
    "effort": "medium",
    "agent_type": "bench-standin",
    "transcripts_dir": f"{folder}/transcripts-{tag}",
    "manifest_path": f"{folder}/manifest-{tag}.jsonl",
}, open(out, "w"), indent=1)
print(f"{len(answers)} lanes, {len(plan)} answers and as many sessions, {sum(p['claims'] for p in plan)} claims; judge {judge} at medium effort")
