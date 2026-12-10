"""Three more checks of token counts taken from sessions, against pilot 11's bills.

1. Later requests. Where a session episode and a pilot 11 API episode of the same task and client got back exactly
   the same results in a turn (the same calls on the same files), the API's count of those results is known: how
   much its prompt grew, less what the model had written. Compare the session's count of the same text.
2. The first request by model: does pilot 11 bill the same tokens for it on Haiku, Sonnet and Opus?
3. What a session's Write adds to an answer's output count: the intercept of output on the characters written.

    python later_check.py <bench/arms> <dry3 folder> <transcripts folder>
"""
import json, os, sys, glob, collections, statistics as st

arms, root, tdir = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3]
sys.path.insert(0, os.path.join(arms, "analysis"))
import session_tokens

text = lambda c: c if isinstance(c, str) else "\n".join(b.get("text", "") if b.get("type") == "text" else json.dumps(b) for b in c or [])
results_of = lambda message: json.dumps([text(b.get("content")) for b in message["content"] if isinstance(b, dict) and b.get("type") == "tool_result"]) if isinstance(message["content"], list) else None

# pilot 11: for each (task, arm), the results that came back before each turn, and the API's count of them
api = collections.defaultdict(lambda: collections.defaultdict(list)); first = collections.defaultdict(dict)
d = f"{arms}/results/pilot-v11/mcpmark"
for l in open(f"{d}/runs.jsonl"):
    r = json.loads(l)
    if r.get("harnessError") or r["arm"] not in ("raw", "flong-next"): continue
    first[(r["task"], r["arm"])].setdefault(r["model"], set()).add(sum(r["perTurn"][0][:3]))
    if r["model"] != "claude-haiku-5-5": continue
    t = json.load(open(f"{d}/transcripts/{r['model']}__{r['task'].replace('/', '_')}__{r['rep']}__{r['arm']}.json"))
    users = [m for m in t["messages"][1:] if m["role"] == "user"]; pt = r["perTurn"]
    for k in range(1, min(len(pt), len(users) + 1)):
        api[(r["task"], r["arm"])][results_of(users[k - 1])].append(sum(pt[k][:3]) - sum(pt[k - 1][:3]) - pt[k - 1][3])

measured, _ = session_tokens.measure_all(sorted(glob.glob(f"{tdir}/*.jsonl")))
sessions = {(m["relay"], m["episode"]): m for m in measured if m["relay"]}
print("1. Later requests with the same results in a session episode and in pilot 11 (Haiku)")
print(f"{'task':24}{'client':11}{'turn':>5}{'chars':>8}{'API':>10}{'session':>9}{'diff':>6}")
diffs = []
for runs in sorted(glob.glob(f"{root}/*/out/mcpmark/runs.jsonl")):
    relay = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(runs))), "relay")
    requests = [json.load(open(f)) for f in sorted(glob.glob(f"{relay}/*.request.json"))]
    for n, l in enumerate(open(runs), 1):
        r = json.loads(l); s = sessions.get((relay, n))
        if not s or r.get("harnessError"): continue
        mine = [q for q in requests if q["episode"] == n]
        for i, q in enumerate(mine[1:], 1):
            if i >= len(s["perTurn"]): break
            key = results_of(q["messages"][0]) if len(q["messages"]) == 1 else None
            seen = api[(r["task"], r["arm"])].get(key)
            if not seen: continue
            ref = st.median(seen); got = s["results"][i]
            diffs.append(got - ref)
            print(f"{r['task'].split('/')[-1]:24}{r['arm']:11}{i + 1:>5}{len(key):>8}{ref:>10.0f}{got:>9}{got - ref:>+6.0f}   (API values: {sorted(set(seen))})")
if diffs: print(f"{len(diffs)} matched turns; session - API: {sorted(collections.Counter(diffs).items())}")

print("\n2. Pilot 11's billed first request, by model, for the same task and client")
same = collections.Counter()
for key, by in sorted(first.items()):
    vals = {m: sorted(v) for m, v in by.items()}
    if len(vals) == 3:
        h, s_, o = (vals[m][0] for m in ("claude-haiku-5-5", "claude-sonnet-5-5", "claude-opus-5-5"))
        same[(s_ - h, o - h)] += 1
print("   (Sonnet - Haiku, Opus - Haiku) over task and client pairs:", dict(same))

print("\n3. What Write adds to an answer's output count")
xs, ys = [], []
for f in sorted(glob.glob(f"{tdir}/*.jsonl")):
    calls, _ = session_tokens.read(f)
    for c in calls:
        if len(c["uses"]) == 1 and c["uses"][0]["name"] == "Write":
            xs.append(len(c["uses"][0]["input"].get("content", ""))); ys.append(c["out"] - c["think"])
n = len(xs); mx, my = st.mean(xs), st.mean(ys)
slope = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sum((x - mx) ** 2 for x in xs)
print(f"   {n} answers written alone in a call: output = {my - slope * mx:.0f} + characters / {1 / slope:.2f}; path length {len(os.path.join(root, 'x/relay/e1-1.txt'))} characters")
