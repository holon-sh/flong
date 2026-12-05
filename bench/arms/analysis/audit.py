"""Prints each transcript's tool calls and results, flagging harness error signatures.

    python analysis/audit.py results/<run>/<bench> [name filter] [full]
"""
import json, glob, sys, re
d = sys.argv[1]
flags = re.compile(r"ERR_ACCESS_DENIED|TimeoutError|output truncated|is not a function|Cannot find|ReferenceError|SyntaxError|ToolError|process exited|outside the workspace|unknown tool|no server named|structured content", re.I)
for f in sorted(glob.glob(f"{d}/transcripts/*.json")):
    t = json.load(open(f)); name = f.split("/")[-1]
    if len(sys.argv) > 2 and sys.argv[2] not in name: continue
    print("==", name)
    for m in t["messages"]:
        if m["role"] == "assistant":
            for b in m["content"]:
                if b["type"] == "tool_use":
                    inp = b["input"]; s = inp.get("code") or inp.get("path") or json.dumps(inp)
                    print("  >", b["name"], (s if len(sys.argv) > 3 else s[:160]).replace("\n", "⏎"))
                elif b["type"] == "text" and b["text"].strip(): print("  T", b["text"][:200].replace("\n", " "))
        elif isinstance(m["content"], list):
            for b in m["content"]:
                if b.get("type") == "tool_result":
                    c = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                    tag = "  ! " if b.get("is_error") else "  < "
                    hits = set(x.group(0) for x in flags.finditer(c))
                    print(tag + f"[{len(c)} chars] " + (("FLAGS " + ",".join(hits) + " ") if hits else "") + c[:160].replace("\n", "⏎"))
