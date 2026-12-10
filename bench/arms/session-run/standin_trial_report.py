"""A trial of the shell-only stand-in run as headless sessions (headless_lane.sh): what each first session did.

    python standin_trial_report.py <bench/arms> <trial root> [--json out.json]

For each episode: the runner's record, and from the first session's transcript its prompt on its first call, the
first request's tokens against pilot 11's bill, any call to a tool that is not the shell, and how the session ended.
"""
import collections, glob, json, os, statistics as st, sys

arms, root = sys.argv[1], os.path.realpath(sys.argv[2])
out_json = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
sys.path.insert(0, os.path.join(arms, "analysis"))
import session_tokens

api = collections.defaultdict(list)
for l in open(f"{arms}/results/pilot-v11/mcpmark/runs.jsonl"):
    r = json.loads(l)
    if r.get("harnessError") or r["model"] != "claude-haiku-5-5": continue
    api[(r["task"], r["arm"])].append(r)


def transcript(session):
    hits = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{session}.jsonl")) + glob.glob(f"{root}/transcripts/*{session}*.jsonl")
    return hits[0] if hits else None


rows = []
for lane in sorted(d for d in glob.glob(f"{root}/*") if os.path.isdir(f"{d}/relay")):
    name = os.path.basename(lane)
    recs = [json.loads(l) for l in open(f"{lane}/out/mcpmark/runs.jsonl")] if os.path.exists(f"{lane}/out/mcpmark/runs.jsonl") else []
    for ep, rec in enumerate(recs, 1):
        ids = sorted(glob.glob(f"{lane}/e{ep}.*.id"))
        if not ids: continue
        path = transcript(open(ids[0]).read().strip())
        if not path: continue
        m = session_tokens.measure(path, around=33, inline=175)
        calls, results = session_tokens.read(path)
        stray = [u["name"] for c in calls for u in c["uses"] if u["name"] != "Bash"]
        other = [o for o in m["outside"] if o.startswith("Bash")]
        try: res = json.load(open(ids[0][:-3] + ".json"))
        except Exception: res = {}
        first = sum(m["perTurn"][0][:3]) if m["perTurn"] else None
        bill = sum(api[(rec["task"], rec["arm"])][0]["perTurn"][0][:3]) if api.get((rec["task"], rec["arm"])) else None
        parts = any("PART 2 of" in t or "\nMORE 2 of" in t for t in results.values())
        rows.append({"lane": name, "episode": ep, "task": rec["task"], "arm": rec["arm"], "sessions": len(ids), "recordTurns": rec.get("turns"), "pass": bool(rec.get("pass")),
                     "harnessError": bool(rec.get("harnessError")), "firstPrompt": calls[0]["prompt"] if calls else None, "calls": len(calls), "turns": m["turns"],
                     "first": first, "bill": bill, "parts": parts, "stray": stray, "otherCommands": other, "denied": len(res.get("permission_denials") or []),
                     "reply": str(res.get("result"))[:60].replace("\n", " "), "sessionTokens": m["sessionTokens"], "ready": m["constants"]["ready"], "inlineCommand": m["constants"]["inline"],
                     "around": m["constants"]["around"], "effort": m["effort"], "model": m["model"]})

for r in rows:
    d = None if r["first"] is None or r["bill"] is None else r["first"] - r["bill"]
    print(f"{r['lane']} e{r['episode']} {r['task'][-34:]:34} {r['arm']:10} sessions {r['sessions']} turns {r['turns']:2} first {str(r['first']):>6} bill {str(r['bill']):>6} {'same' if d == 0 else d}{' (parts)' if r['parts'] else ''}"
          f" | prompt {r['firstPrompt']} | stray {r['stray'] or '-'} | denied {r['denied']} | {'finished' if not r['harnessError'] else 'stopped'}{', pass' if r['pass'] else ''} | {r['reply'][:28]}")
n = len(rows)
measured = [r for r in rows if r["first"] is not None and r["bill"] is not None]
summary = {"episodes": n, "firstPromptMedian": st.median(r["firstPrompt"] for r in rows) if rows else None,
           "firstSame": sum(1 for r in measured if r["first"] == r["bill"]), "firstMeasured": len(measured), "firstOff": sorted(r["first"] - r["bill"] for r in measured if r["first"] != r["bill"]),
           "firstOffAllInParts": all(r["parts"] for r in measured if r["first"] != r["bill"]),
           "stray": sum(1 for r in rows if r["stray"]), "strayNames": sorted(x for r in rows for x in r["stray"]), "otherCommands": sum(1 for r in rows if r["otherCommands"]),
           "denied": sum(1 for r in rows if r["denied"]), "finished": sum(1 for r in rows if not r["harnessError"]), "passed": sum(1 for r in rows if r["pass"]),
           "ready": sorted(set(r["ready"] for r in rows if r["ready"] is not None)), "around": sorted(set(r["around"] for r in rows if r["around"] is not None))}
print(json.dumps(summary))
if out_json: json.dump({"rows": rows, "summary": summary}, open(out_json, "w"), indent=1)
