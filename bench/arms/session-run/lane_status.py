"""Where a session-run batch stands: per lane, the requests answered, the episodes recorded, and what the sessions
of a workflow have returned so far.

    lane_status.py <root> [<workflow transcript dir>]
"""
import collections, glob, json, os, re, sys

root = sys.argv[1]
total = collections.Counter()
for lane in sorted(d for d in os.listdir(root) if os.path.isdir(os.path.join(root, d)) and d != "transcripts"):
    relay = os.path.join(root, lane, "relay")
    asked = len(glob.glob(relay + "/*.request.json"))
    answered = 0; abandoned = 0
    for f in glob.glob(relay + "/*.response.json"):
        try: a = json.load(open(f))
        except Exception: continue
        if isinstance(a, list): answered += 1
        else: abandoned += 1
    recs = []
    for f in glob.glob(os.path.join(root, lane, "out", "*", "runs.jsonl")):
        recs += [json.loads(l) for l in open(f) if l.strip()]
    ok = [r for r in recs if not r.get("harnessError")]
    err = [r for r in recs if r.get("harnessError")]
    total.update(asked=asked, answered=answered, abandoned=abandoned, finished=len(ok), errors=len(err), passed=sum(1 for r in ok if r.get("pass")))
    print(f"{lane}: requests {asked}, answered {answered}, given up {abandoned} | episodes finished {len(ok)}, harness errors {len(err)}"
          + ("".join(" | " + str(r.get("task", "")).split("/")[-1] + "/" + str(r.get("arm")) + ": " + str(r.get("harnessError"))[:90] for r in err[:2])))
print("total:", dict(total))

if len(sys.argv) > 2:
    wf = sys.argv[2]
    done = 0; other = []
    j = os.path.join(wf, "journal.jsonl")
    if os.path.exists(j):
        for l in open(j):
            try: r = json.loads(l)
            except Exception: continue
            v = r.get("result", r.get("value", r.get("output")))
            if not isinstance(v, str): continue
            if re.match(r"\s*done\b", v, re.I): done += 1
            else: other.append(v.strip().replace("\n", " ")[:170])
    print(f"sessions started: {len(glob.glob(wf + '/agent-*.jsonl'))} | returned done: {done} | returned something else: {len(other)}")
    for o in other[:6]: print("   ", o)
