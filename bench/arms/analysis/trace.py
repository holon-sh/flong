"""Prints an episode as thinking summary, visible text and tool calls with result sizes.

    python analysis/trace.py <transcript.json> [max chars per item]
"""
import json, sys
t = json.load(open(sys.argv[1])); w = int(sys.argv[2]) if len(sys.argv) > 2 else 300
for m in t["messages"]:
    if m["role"] == "assistant":
        for b in m["content"]:
            if b["type"] == "thinking" and b.get("thinking", "").strip(): print("  THINK", b["thinking"][:w].replace("\n", " "))
            elif b["type"] == "text" and b["text"].strip(): print("  SAY  ", b["text"][:w].replace("\n", " "))
            elif b["type"] == "tool_use":
                i = b["input"]; s = i.get("code") or i.get("path") or json.dumps(i)
                print("  CALL ", b["name"], str(s)[:w].replace("\n", "⏎"))
    elif isinstance(m["content"], list):
        for b in m["content"]:
            if b.get("type") == "tool_result":
                c = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                print("  RES  ", ("ERR " if b.get("is_error") else "") + f"[{len(c)}]", c[:120].replace("\n", "⏎"))
