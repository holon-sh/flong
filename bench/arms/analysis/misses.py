"""Calls to tool names the server does not have, read from the programs' code, so that misses the
client hid (flong before PR #44: `?.()` on a missing method returns undefined) count as well.

    python analysis/misses.py results/<run>/atlas results/<run>/atlas-all

  miss_calls     calls in programs to a name the server does not have (or that the task does not enable)
  miss_episodes  episodes with at least one such call
  silent         programs with a missed `?.()` call whose result shows no error naming the tool
  undefined_err  results reading "Cannot read properties of undefined" (a hidden miss surfacing later)
  repeat         programs that call a missed name again after it already failed in the episode
  miss_cost      share of cost in the turns after a program with a miss, priced as analysis/ceiling.py
                 prices failed-guess turns (here found from the code, so hidden misses are priced too)
"""
import glob, json, os, re, sys, collections

CALL = re.compile(r"servers\.([A-Za-z0-9_$]+)\.(?:callTool\(\s*\{?\s*(?:name:\s*)?['\"]([\w-]+)['\"]|([A-Za-z_$][\w$]*)\s*(\?\.)?\()")
WRITE, READ, OUT = 0.125e-6, 0.01e-6, 0.5e-6  # Haiku 5.5 prices, as in analysis/ceiling.py
NAMED = re.compile(r"no such tool|is not enabled for this task|Unknown tool|is not a function")

def catalog(root):
    """Every tool of the 19 servers, keyed by the code-mode server name, from a raw atlas-all workspace."""
    tools = {}
    for f in glob.glob(f"{root}/atlas-all/workspaces/slot*/servers/*/tools.json"):
        server = f.split("/")[-2]
        tools[server] = {t["name"] for t in json.load(open(f))}
    return tools

def run(d, tools, tasks):
    condition = d.rstrip("/").split("/")[-1]
    out = collections.defaultdict(collections.Counter)
    recs = {(r["task"].replace("/", "_"), r["rep"], r["arm"]): r for r in map(json.loads, open(f"{d}/runs.jsonl"))}
    for f in sorted(glob.glob(f"{d}/transcripts/*.json")):
        arm = f.rsplit("__", 1)[1][:-5]
        if arm == "tools": continue
        _, task, rep, _ = os.path.basename(f)[:-5].split("__")
        rec = recs[(task, int(rep), arm)]
        allowed = tools
        if condition == "atlas":  # each task's enabled tools only
            allowed = {s: {n for n in names if f"{ORIGINAL[s]}_{n}" in tasks[task]} for s, names in tools.items()}
        t = json.load(open(f)); uses = {}; missed = set(); c = out[arm]; c["episodes"] += 1; any_miss = False
        K = sum(m["role"] == "assistant" for m in t["messages"]); k = 0; ctx = 0.0
        c["cost"] += rec["costUsd"]
        for m in t["messages"]:
            if m["role"] == "assistant":
                k += 1
                for b in m["content"]:
                    if b["type"] == "tool_use": uses[b["id"]] = b
            elif isinstance(m["content"], list):
                for b in m["content"]:
                    if b.get("type") != "tool_result": continue
                    text = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                    tok = len(text) / 3.5; ctx += tok
                    if "Cannot read properties of undefined" in text: c["undefined_err"] += 1
                    code = uses.get(b["tool_use_id"], {}).get("input", {}).get("code", "")
                    if not code: continue
                    calls = [(s, a or n, bool(q)) for s, a, n, q in CALL.findall(code) if s in allowed and (a or n) not in ("then", "catch") and not (arm == "raw" and n == "callTool")]
                    bad = [(s, n, q) for s, n, q in calls if n not in allowed[s]]
                    if not bad: continue
                    any_miss = True
                    c["miss_calls"] += len(bad)
                    c["miss_usd"] += tok * (WRITE + (K - k) * READ) + rec["outputTokens"] / max(1, K) * OUT + ctx * READ
                    if any((s, n) in missed for s, n, _ in bad): c["repeat"] += 1
                    if any(q for *_, q in bad) and not NAMED.search(text): c["silent"] += 1
                    missed |= {(s, n) for s, n, _ in bad}
        c["miss_episodes"] += any_miss
    return out

ORIGINAL = {re.sub(r"[^A-Za-z0-9_$]", "_", n): n for n in json.load(open(".work/atlas/mcp_server_config.json"))["mcpServers"]}
root = os.path.dirname(sys.argv[1].rstrip("/"))
tools = catalog(root)
tasks = {t["id"]: set(t["enabled"]) for t in json.load(open(".work/atlas/tasks.json"))}
keys = ["miss_calls", "miss_episodes", "silent", "undefined_err", "repeat"]
for d in sys.argv[1:]:
    for arm, c in sorted(run(d, tools, tasks).items()):
        print(f"{d.split('results/')[-1]:20} {arm:10} n={c['episodes']:3} " + " ".join(f"{k}={c[k]}" for k in keys)
              + f" miss_cost={c['miss_usd'] / c['cost']:.1%}")
