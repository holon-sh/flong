"""How code-mode agents find their way to the right tool, per arm.

    python analysis/discovery.py results/<run>/<bench> [more]

  guess_fail     calls to a tool name the server does not have (raw: "Unknown tool" / "not enabled";
                 flong: "servers.x.y is not a function", or "?.()" on a missing method)
  reads_before   description files read before the first call to that server (proactive)
  reads_after    description files read after a failed guess on that server (reactive)
  no_read        servers called without their description ever being read
"""
import glob, json, re, sys, collections, statistics as st

DESC = re.compile(r"servers/([A-Za-z0-9_$]+)/(?:tools\.json|index\.d\.mts|client\.d\.mts|__init__\.pyi?)")
CALL = re.compile(r"servers\.([A-Za-z0-9_$]+)\.(?:callTool\(\s*['\"]([\w-]+)['\"]|([A-Za-z_$][\w$]*)\s*(?:\?\.)?\()")
GUESS = re.compile(r"Unknown tool|is not enabled for this task|no such tool; the tools are|servers\.(\w+)\.(\w+) is not a function|Tool .* not found")

def episode(path):
    t = json.load(open(path)); uses = {}; out = collections.Counter()
    read, called, failed_on = set(), set(), set()
    read_ok, pending = set(), {}  # reads counted only when they succeed (the *_ok measures)
    for m in t["messages"]:
        if m["role"] == "assistant":
            for b in m["content"]:
                if b["type"] != "tool_use": continue
                uses[b["id"]] = b
                src = str(b["input"].get("path", "")) + " " + b["input"].get("code", "")
                for s in DESC.findall(src):
                    if s in read: continue
                    out["reads_after" if s in failed_on else "reads_before" if s not in called else "reads_late"] += 1
                    read.add(s)
                for s in DESC.findall(src):
                    pending.setdefault(b["id"], []).append((s, "reads_after" if s in failed_on else "reads_before" if s not in called else "reads_late"))
                for s, *_ in CALL.findall(b["input"].get("code", "")):
                    if s not in read: out["calls_unread"] += 0
                    called.add(s)
        elif isinstance(m["content"], list):
            for b in m["content"]:
                if b.get("type") != "tool_result": continue
                text = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                if not (b.get("is_error") or re.match(r"^(\w*Error|ToolError)", text.split("=> ")[-1].strip())):
                    for s, kind in pending.pop(b["tool_use_id"], []):
                        if s not in read_ok: out[kind + "_ok"] += 1; read_ok.add(s)
                g = GUESS.search(text)
                if g:
                    out["guess_fail"] += 1
                    code = uses.get(b["tool_use_id"], {}).get("input", {}).get("code", "")
                    for s, *_ in CALL.findall(code): failed_on.add(s)
    out["no_read"] = len(called - read)
    out["servers_called"] = len(called)
    return out

keys = ["guess_fail", "reads_before", "reads_before_ok", "reads_after", "reads_late", "no_read", "servers_called"]
for d in sys.argv[1:]:
    for arm in ("raw", "raw-compact", "flong-full", "flong", "flong-next", "raw-py", "flong-py", "flong-next-py"):
        es = [episode(f) for f in glob.glob(f"{d}/transcripts/*__{arm}.json")]
        if not es: continue
        print(f"{d.split('results/')[-1]:20} {arm:5} n={len(es):2} " + " ".join(f"{k}={st.mean(e[k] for e in es):.2f}" for k in keys)
              + f"  episodes with a failed guess: {sum(1 for e in es if e['guess_fail'])}")
