"""Stage 2: plan the reruns of episodes that were thrown away, lost or never recorded.

    python stage2_rerun_plan.py <report.json> <chains file> <rerun root> <plan file out>

Reads the kept episodes from the report (stage2_report.py --json) and the tasks from the chains file, and writes one
line per runner to start:   <group> <lane> <clients> <task>,<task>,...
A group is the task's original chain, so no task is ever in two groups; a group's runners follow each other
(stage2_rerun.sh), so no two runners hold the same task's work folder. A lane's name ends in its cell, as the report
expects. Prints the workflow's lanes for these runners as JSON.
"""
import json, sys, collections

report, chains, root, out = sys.argv[1:5]
kept = {(r["cell"], r["task"], r["arm"]) for r in json.load(open(report))["rows"]}
lines, lanes = [], []
for l in open(chains):
    if not l.strip(): continue
    chain, order, tasks = l.split(); tasks = tasks.split(",")
    segments = []; k = 0
    for cell in order:
        clients = ("flong-next",) if cell == "c" else ("raw", "flong-next")
        by_need = collections.defaultdict(list)  # the clients a task still needs in this cell -> tasks
        for t in tasks:
            need = tuple(a for a in clients if (cell, t, a) not in kept)
            if need: by_need[need].append(t)
        for need, ts in sorted(by_need.items()):
            k += 1; lane = f"{chain}r{k}-{cell}"
            lines.append(f"{chain} {lane} {','.join(need)} {','.join(ts)}")
            segments.append({"dir": f"{root}/{lane}/relay", "episodes": len(need) * len(ts)})
    if segments: lanes.append({"name": chain, "segments": segments})
open(out, "w").write("\n".join(lines) + ("\n" if lines else ""))
print(f"{sum(s['episodes'] for l in lanes for s in l['segments'])} episodes to run again in {len(lines)} runners, {len(lanes)} groups", file=sys.stderr)
print(json.dumps(lanes))
