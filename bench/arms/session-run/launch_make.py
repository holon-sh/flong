"""Write a small workflow script that hands an arguments file, unchanged, to the study's episodes workflow.

    python make_launch.py <args.json> <out.js> <name> [<episodes_workflow.js>]

The arguments (the frozen brief among them) are copied by this script, not retyped, so the brief cannot change on
the way to a session.
"""
import hashlib, json, sys

args_path, out, name = sys.argv[1:4]
child = sys.argv[4] if len(sys.argv) > 4 else "/Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms/session-run/episodes_workflow.js"
args = json.load(open(args_path))
episodes = sum(len(s["episodes"]) for l in args["lanes"] for s in l.get("segments", [l]))
js = (
    f"export const meta = {{ name: {json.dumps(name)}, description: {json.dumps(f'{episodes} benchmark episodes answered lane by lane by stand-in sessions')} }}\n"
    f"const ARGS = {json.dumps(args)}\n"
    f"return await workflow({{ scriptPath: {json.dumps(child)} }}, ARGS)\n"
)
open(out, "w").write(js)
print(f"{out}: {episodes} episodes in {len(args['lanes'])} lanes, model {args.get('model')}, effort {args.get('effort')}, agent type {args.get('agentType')}, brief sha256 {hashlib.sha256(args['brief'].encode()).hexdigest()[:16]}")
