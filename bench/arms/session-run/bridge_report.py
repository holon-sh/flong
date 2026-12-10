"""The bridge: session-run episodes of pilot 11's MCPMark tasks set beside pilot 11's billed API episodes.

    python bridge_report.py <bench/arms> <root with lanes> <transcripts folder> [--json out.json]

A lane is <root>/<name>/{relay,out}. Each session's token counts come from its transcript
(analysis/session_tokens.py); a session is joined to the runner's record by time: the episode whose first request
was written after the record before it and before this record.
"""
import json, os, sys, glob, collections, statistics as st, random, datetime

arms, root, tdir = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3]
out_json = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
sys.path.insert(0, os.path.join(arms, "analysis"))
import session_tokens

CLIENTS = ("raw", "flong-next")
when = lambda s: datetime.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()

# pilot 11, Haiku, MCPMark: per (task, arm) the list of episodes
api = collections.defaultdict(list)
for l in open(f"{arms}/results/pilot-v11/mcpmark/runs.jsonl"):
    r = json.loads(l)
    if r.get("harnessError") or r["model"] != "claude-haiku-5-5" or r["arm"] not in CLIENTS: continue
    api[(r["task"], r["arm"])].append(r)

paths = sorted(glob.glob(f"{tdir}/*.jsonl"))
paths = [p for p in paths if not p.endswith("journal.jsonl")]
measured, med = session_tokens.measure_all(paths)
by = collections.defaultdict(list)
for m in measured:
    if m["relay"]: by[(m["relay"], m["episode"])].append(m)

rows, lost, flagged = [], [], collections.Counter()
for runs in sorted(glob.glob(f"{root}/*/out/mcpmark/runs.jsonl")):
    lane = os.path.dirname(os.path.dirname(os.path.dirname(runs))); relay = os.path.join(lane, "relay")
    first = {}  # episode -> time of its first request
    for f in sorted(glob.glob(f"{relay}/*.request.json")):
        q = json.load(open(f)); first.setdefault(q["episode"], os.path.getmtime(f))
    before = 0.0
    for l in open(runs):
        r = json.loads(l); at = when(r["at"])
        eps = [e for e, t in first.items() if before < t <= at]; before = at
        if r.get("harnessError"): lost.append((os.path.basename(lane), r["task"], r["arm"], str(r["harnessError"])[:90])); continue
        s = [m for e in eps for m in by.get((relay, e), []) if m["turns"]]  # a session that declined answered nothing
        if len(eps) != 1 or len(s) != 1: lost.append((os.path.basename(lane), r["task"], r["arm"], f"{len(eps)} episodes and {len(s)} sessions in its time")); continue
        s = s[0]
        if s["turns"] != r["turns"]: flagged["turns differ from the runner's record"] += 1
        for f in s["flags"]: flagged[f.split(":")[0] if f.startswith("request") else f] += 1
        rows.append({"lane": os.path.basename(lane), "task": r["task"], "arm": r["arm"], "pass": bool(r["pass"]), "turns": r["turns"], "sessionTurns": s["turns"], "outsideCalls": [str(x)[:80] for x in s["outside"]], "cost": s["costUsd"],
                     "first": sum(s["perTurn"][0][:3]) if s["perTurn"] else None, "out": sum(t[3] for t in s["perTurn"]), "thinking": s["thinking"], "calls": s["calls"],
                     "sessionTokens": s["sessionTokens"], "seconds": when(s["ended"]) - when(s["started"]), "outside": len(s["outside"]), "flags": s["flags"],
                     "failedTurns": r.get("failedTurns"), "toolTurns": r.get("toolTurns")})

# Thrown away: a session that used a tool of its own during the episode, or was shown only the start of a request.
thrown = [r for r in rows if r["outside"] or any("filed the rest" in f for f in r["flags"])]
clean = {}
for r in rows:
    if r not in thrown: clean[(r["task"], r["arm"])] = r  # lanes in order: an episode run again is in a later lane
print(f"episodes with a record and a session: {len(rows)}; thrown away: {len(thrown)}; run more than once and clean: {len(rows) - len(thrown) - len(clean)}")
all_rows = rows; rows = list(clean.values())
print(f"episodes with a record and a session: {len(rows)}; not usable: {len(lost)}")
for x in lost: print("   lost:", *x)
print("constants:", {k: (round(v, 1) if isinstance(v, float) else v) for k, v in med.items()})
print("flags:", dict(flagged)); print("sessions that called a tool outside their steps:", sum(1 for r in rows if r["outside"]))

# the first request against the bill
same = sum(1 for r in rows if (a := api.get((r["task"], r["arm"]))) and r["first"] == sum(a[0]["perTurn"][0][:3]))
print(f"first request = pilot 11's billed count: {same} of {len(rows)}")
off = collections.Counter(r["first"] - sum(api[(r["task"], r["arm"])][0]["perTurn"][0][:3]) for r in rows if api.get((r["task"], r["arm"])))
print("   session - bill:", sorted(off.items()))

# pass and fail
agree = collections.Counter()
for r in rows:
    a = api.get((r["task"], r["arm"]), [])
    if not a: continue
    p = sum(1 for x in a if x["pass"]); n = len(a)
    agree[("pass" if r["pass"] else "fail", "always" if p == n else "never" if p == 0 else "mixed")] += 1
print("pass (session) against the API's five runs:", {f"{k[0]} where the API {k[1]} passed": v for k, v in sorted(agree.items())})
for c in CLIENTS:
    mine = [r for r in rows if r["arm"] == c]
    theirs = [x["pass"] for r in mine for x in api.get((r["task"], c), [])]
    print(f"   {c:11} sessions pass {sum(r['pass'] for r in mine)}/{len(mine)} = {sum(r['pass'] for r in mine) / max(1, len(mine)):.0%}; pilot 11 on the same tasks {sum(theirs) / max(1, len(theirs)):.0%}")

# paired by task
tasks = sorted({r["task"] for r in rows})
pair = {}
for t in tasks:
    s = {r["arm"]: r for r in rows if r["task"] == t}
    if len(s) == 2 and all(api.get((t, c)) for c in CLIENTS): pair[t] = s
print(f"tasks with both clients: {len(pair)} of {len(tasks)}")

def ratio(costs):  # costs: {task: (raw, flong)} -> total flong / total raw - 1
    return sum(f for _, f in costs.values()) / sum(r for r, _ in costs.values()) - 1

def boot(costs, n=10000, seed=11):
    rng = random.Random(seed); keys = list(costs); xs = []
    for _ in range(n):
        pick = [costs[rng.choice(keys)] for _ in keys]
        xs.append(sum(f for _, f in pick) / sum(r for r, _ in pick) - 1)
    xs.sort(); return xs[int(0.025 * n)], xs[int(0.975 * n)]

groups = {"all": list(pair), "filesystem": [t for t in pair if t.startswith("filesystem/")], "postgres": [t for t in pair if t.startswith("postgres/")]}
summary = {}
print("\nflong against code mode, cost: sum over tasks of flong / sum of code mode - 1, with a 95% interval from resampling tasks")
for g, ts in groups.items():
    if len(ts) < 3: continue
    sess = {t: (pair[t]["raw"]["cost"], pair[t]["flong-next"]["cost"]) for t in ts}
    apim = {t: (st.mean(x["costUsd"] for x in api[(t, "raw")]), st.mean(x["costUsd"] for x in api[(t, "flong-next")])) for t in ts}
    # one API run per task and client, to see how far a single run strays: every rep that both clients have
    reps = sorted({x["rep"] for t in ts for x in api[(t, "raw")]})
    single = []
    for rep in reps:
        one = {}
        for t in ts:
            a = [x for x in api[(t, "raw")] if x["rep"] == rep]; b = [x for x in api[(t, "flong-next")] if x["rep"] == rep]
            if a and b: one[t] = (a[0]["costUsd"], b[0]["costUsd"])
        if len(one) == len(ts): single.append(ratio(one))
    s_lo, s_hi = boot(sess); a_lo, a_hi = boot(apim)
    summary[g] = {"tasks": len(ts), "sessions": ratio(sess), "sessionsCI": [s_lo, s_hi], "api": ratio(apim), "apiCI": [a_lo, a_hi], "apiSingleRuns": single}
    print(f"   {g:11} {len(ts):>2} tasks | sessions {ratio(sess):+.1%} [{s_lo:+.1%}, {s_hi:+.1%}] | pilot 11, mean of 5 runs {ratio(apim):+.1%} [{a_lo:+.1%}, {a_hi:+.1%}] | pilot 11, one run at a time: {', '.join(f'{x:+.1%}' for x in single)}")

# per task: the session's cost beside the API's range
inside = collections.Counter(); per_task = []
for t in pair:
    for c in CLIENTS:
        xs = sorted(x["costUsd"] for x in api[(t, c)]); v = pair[t][c]["cost"]
        inside["below" if v < xs[0] else "above" if v > xs[-1] else "inside"] += 1
    a_r, a_f = (st.mean(x["costUsd"] for x in api[(t, c)]) for c in CLIENTS)
    per_task.append({"task": t, "sessRaw": pair[t]["raw"]["cost"], "sessFlong": pair[t]["flong-next"]["cost"], "apiRaw": a_r, "apiFlong": a_f,
                     "apiRawRange": [min(x["costUsd"] for x in api[(t, "raw")]), max(x["costUsd"] for x in api[(t, "raw")])],
                     "apiFlongRange": [min(x["costUsd"] for x in api[(t, "flong-next")]), max(x["costUsd"] for x in api[(t, "flong-next")])],
                     "passRaw": pair[t]["raw"]["pass"], "passFlong": pair[t]["flong-next"]["pass"],
                     "apiPassRaw": sum(x["pass"] for x in api[(t, "raw")]), "apiPassFlong": sum(x["pass"] for x in api[(t, "flong-next")]), "apiRuns": len(api[(t, "raw")])})
print("\na session episode's cost against the API's five runs of the same task and client:", dict(inside))
used = [r for r in rows if r["task"] in pair]
tot = lambda k: sum(r[k] for r in used)
api_cost = sum(st.mean(x["costUsd"] for x in api[(t, c)]) for t in pair for c in CLIENTS)
api_out = sum(st.mean(x["outputTokens"] for x in api[(t, c)]) for t in pair for c in CLIENTS)
api_turns = sum(st.mean(x["turns"] for x in api[(t, c)]) for t in pair for c in CLIENTS)
print(f"totals over these episodes, sessions / pilot 11's mean: cost {tot('cost') / api_cost:.2f} | output tokens {tot('out') / api_out:.2f} | turns {tot('turns') / api_turns:.2f} | thinking share of session output {tot('thinking') / tot('out'):.2f}")
secs = sorted(r["seconds"] for r in rows); toks = sorted(r["sessionTokens"] for r in rows)
print(f"per episode: seconds median {st.median(secs):.0f}, tokens through the subscription median {st.median(toks):,.0f} mean {st.mean(toks):,.0f} total {sum(toks):,.0f}; calls per turn {sum(r['calls'] for r in rows) / sum(r['turns'] for r in rows):.2f}")
if out_json:
    json.dump({"rows": rows, "thrown": thrown, "lost": lost, "summary": summary, "perTask": per_task, "inside": dict(inside), "constants": med, "firstRequestSame": [same, len(rows)],
               "ratios": {"cost": tot("cost") / api_cost, "out": tot("out") / api_out, "turns": tot("turns") / api_turns, "thinking": tot("thinking") / tot("out")},
               "perEpisode": {"seconds": st.median(secs), "tokens": st.median(toks), "tokensTotal": sum(toks)}}, open(out_json, "w"), indent=1)
