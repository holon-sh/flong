"""Mechanism measures from transcripts, per benchmark and arm (descriptive only).

    python analysis/mechanism.py results/<run>/<bench> [more dirs]

  desc_chars     characters of API description the model read with the workspace tool
                 (servers/*/tools.json, index.d.mts or client.d.mts), plus programs that open those files
  desc_programs  programs whose code reads a description file
  after_error    model turns that follow a turn in which a tool call or program failed
  arg_errors     failed calls whose error text reads as a bad argument
"""
import glob, json, re, sys, collections, statistics

ARG = re.compile(r"invalid|validation|required|must be|expected|unknown (field|argument|key)|is not a function|not enabled", re.I)
READ_TOOLS = {"read_file", "read_workspace_file"}
DESC = re.compile(r"servers/[^/\s'\"]+/(tools\.json|index\.d\.mts|client\.d\.mts|__init__\.pyi?)")

def measures(t):
    uses, out = {}, collections.Counter()
    prev_failed = False
    for m in t["messages"]:
        if m["role"] == "assistant":
            if prev_failed:
                out["after_error"] += 1
            for b in m["content"]:
                if b["type"] != "tool_use":
                    continue
                uses[b["id"]] = b
                code = b["input"].get("code", "") if b["name"] == "execute" else ""
                if code and DESC.search(code):
                    out["desc_programs"] += 1
        elif isinstance(m["content"], list):
            prev_failed = False
            for b in m["content"]:
                if b.get("type") != "tool_result":
                    continue
                u = uses.get(b["tool_use_id"])
                text = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                if u and u["name"] in READ_TOOLS and DESC.search(str(u["input"].get("path", ""))) and not b.get("is_error"):
                    out["desc_chars"] += len(text)
                if u and u["name"] == "execute" and DESC.search(u["input"].get("code", "")) and not b.get("is_error"):
                    out["desc_chars"] += len(text)
                failed = b.get("is_error") or bool(re.search(r"^(\w*Error|ToolError)", text.split("=> ")[-1].strip()))
                if failed:
                    prev_failed = True
                    if ARG.search(text):
                        out["arg_errors"] += 1
    return out

rows = collections.defaultdict(list)
for d in sys.argv[1:]:
    for f in glob.glob(f"{d}/transcripts/*.json"):
        arm = f.rsplit("__", 1)[1][:-5]  # tools, raw, flong or flong-next
        rows[("/".join(d.rstrip("/").split("/")[-2:]), arm)].append(measures(json.load(open(f))))
keys = ["desc_chars", "desc_programs", "after_error", "arg_errors"]
print(f"{"run":20}{"arm":7}{"n":>4}" + "".join(f"{k:>15}" for k in keys))
for (bench, arm), ms in sorted(rows.items()):
    print(f"{bench:20}{arm:7}{len(ms):>4}" + "".join(f"{statistics.mean(m[k] for m in ms):>15.1f}" for k in keys))
