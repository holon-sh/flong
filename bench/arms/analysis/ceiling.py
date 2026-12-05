"""The most a better client description could save in code mode: the share of an episode's cost
spent on (1) reading API descriptions, (2) the turns after a call to a tool name that does not
exist, and (3) the MCP wrapper around text results ({content: [{type: 'text', text}]}).

Each tool result is priced as it is billed: written to the cache once, then read again on every
later turn; a lost turn is priced at the episode's mean output per turn plus its context re-read.
Tokens are characters / 3.5. Haiku 5.5 prices.

    python analysis/ceiling.py results/<run>/<bench> [more]
"""
import glob, json, re, sys, statistics as st

WRITE, READ, OUT = 0.125e-6, 0.01e-6, 0.5e-6
DESC = re.compile(r"servers/[^/\s'\"]+/(?:tools\.json|index\.d\.mts|client\.d\.mts)")
GUESS = re.compile(r"Unknown tool|is not enabled for this task|no such tool; the tools are|servers\.\w+\.\w+ is not a function|Tool .* not found")
WRAP = re.compile(r"content: \[\s*\{\s*type: 'text',\s*text: ")

def episode(path, rec):
    t = json.load(open(path)); uses = {}; turns = [m for m in t["messages"] if m["role"] == "assistant"]; K = len(turns)
    k = 0; desc = guess = wrap = 0.0; ctx = 0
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
                price = tok * (WRITE + (K - k) * READ)
                u = uses.get(b["tool_use_id"], {}); src = str(u.get("input", {}).get("path", "")) + u.get("input", {}).get("code", "")
                if DESC.search(src) and not b.get("is_error"): desc += price
                if GUESS.search(text):  # the turn spent recovering: its output and its re-read of the context
                    guess += price + rec["outputTokens"] / max(1, K) * OUT + ctx * READ
                wrap += len(WRAP.findall(text)) * (40 / 3.5) * (WRITE + (K - k) * READ)
    return rec["costUsd"], desc, guess, wrap

for d in sys.argv[1:]:
    recs = {}
    for l in open(f"{d}/runs.jsonl"):
        r = json.loads(l)
        if not r.get("harnessError"): recs[(r["model"], r["task"].replace("/", "_"), r["rep"], r["arm"])] = r
    for arm in ("raw", "flong", "flong-next"):
        rows = []
        for f in glob.glob(f"{d}/transcripts/claude-haiku-5-5__*__{arm}.json"):
            _, task, rep, _ = f.rsplit("/", 1)[1][:-5].split("__")
            r = recs.get(("claude-haiku-5-5", task, int(rep), arm))
            if r: rows.append(episode(f, r))
        if not rows: continue
        cost = sum(r[0] for r in rows)
        print(f"{d.split('results/')[-1]:20} {arm:5} n={len(rows):2}  share of cost: descriptions {sum(r[1] for r in rows)/cost:5.1%}  failed-guess turns {sum(r[2] for r in rows)/cost:5.1%}  text wrappers {sum(r[3] for r in rows)/cost:4.1%}")
