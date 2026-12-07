"""Every failed tool call in code-mode transcripts, with the error and the program that caused it, for a taxonomy
of why programs fail with each client.

    python analysis/why_fail.py out.jsonl results/pilot-v7 results/pilot-v7-opus results/pilot-v9 ...

Writes one line per failed call: run, set, model, arm, task, run number, tool, the error's last line, the full
error (cut at 1,500 characters) and the program (cut at 3,000). Only scored episodes (no harness error) count.
"""
import glob, json, os, re, sys

out, roots = sys.argv[1], sys.argv[2:]
CODE_ARMS = {"raw", "raw-compact", "raw-names", "flong-full", "flong", "flong-next", "flong-next-full", "flong-pr"}

def failed(text, err): return err or bool(re.match(r"^(\w*Error|ToolError)", text.split("=> ")[-1].strip()))

n = 0
with open(out, "w") as f:
    for root in roots:
        for bench in ("mcpmark", "atlas-all", "atlas"):
            runs = f"{root}/{bench}/runs.jsonl"
            if not os.path.exists(runs): continue
            ok = {}
            for r in map(json.loads, open(runs)):
                k = (r["model"], r["task"].replace("/", "_"), r["rep"], r["arm"])
                if r.get("harnessError"): ok.pop(k, None)
                else: ok[k] = r
            for (model, task, rep, arm), rec in ok.items():
                if arm not in CODE_ARMS: continue
                path = f"{root}/{bench}/transcripts/{model}__{task}__{rep}__{arm}.json"
                if not os.path.exists(path): continue
                uses = {}
                for m in json.load(open(path))["messages"]:
                    if not isinstance(m.get("content"), list): continue
                    for b in m["content"]:
                        if b.get("type") == "tool_use": uses[b["id"]] = b
                        elif b.get("type") == "tool_result":
                            text = b["content"] if isinstance(b["content"], str) else "\n".join(c.get("text", "") for c in b["content"] if isinstance(c, dict))
                            if not failed(text, b.get("is_error")): continue
                            u = uses.get(b["tool_use_id"], {})
                            lines = [x for x in text.strip().split("\n") if x.strip()]
                            f.write(json.dumps({"run": root.split("/")[-1], "bench": bench, "model": model.split("-")[1], "arm": arm, "task": task, "rep": rep,
                                                "pass": rec.get("pass"), "tool": u.get("name"), "last": (lines[-1] if lines else "")[:400],
                                                "error": text[:1500], "code": (u.get("input", {}).get("code") or json.dumps(u.get("input", {})))[:3000]}) + "\n")
                            n += 1
print(n, "failed calls")
