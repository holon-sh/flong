"""Mechanism measures per cell (benchmark x model) and code-mode arm, from the transcripts.

    python analysis/failures.py results/<run> bridge.json out.json   (bridge.json from analysis/bridge.py)

  desc_chars      description characters read per episode (workspace tool, or a program opening a description file)
  read_eps        share of episodes that read a description at all
  desc_share      share of cost spent reading descriptions (from p7bridge.json, analysis/ceiling.py's pricing)
  name_errors     results reporting a tool name the server lacks, per episode
  failed          failed tool calls of any kind (programs and workspace reads), per episode
  failed_programs failed programs (execute calls) alone, per episode
  recover         model turns that follow a failure, per episode
  first_ok        turn of the first program that ran without failing
  load_code       programs that tried to read a workspace file from code (require/Deno/Bun/fs), per episode
  undefined_prop  programs failing on "Cannot read properties of undefined", per episode
  misread         programs failing on a result read as the wrong shape (TypeScript or Python), per episode
"""
import json, os, glob, re, sys, collections, statistics as st

root, bridge, out = sys.argv[1].rstrip("/"), json.load(open(sys.argv[2])), sys.argv[3]
DESC = re.compile(r"servers/[^/\s'\"]+/(tools\.json|index\.d\.mts|client\.d\.mts|__init__\.pyi?)")
NAME = re.compile(r"Unknown tool|is not enabled for this task|no such tool; the tools are|servers\.\w+\.\w+ is not a function|Tool .* not found")
# A result read as the wrong shape: TypeScript's missing property, or its Python counterparts.
MISREAD = re.compile(r"^(TypeError: Cannot read properties of undefined|AttributeError(?!.*no such tool)|KeyError|IndexError|TypeError: .*(subscriptable|not iterable|NoneType))")
LOAD = re.compile(r"^(ReferenceError: (require|Deno|Bun|read_tools|read|readFile|fs) is not defined|Error: Access to this API has been restricted)")

def failed(text, err): return err or bool(re.match(r"^(\w*Error|ToolError)", text.split("=> ")[-1].strip()))

def episode(f):
    t = json.load(open(f)); uses = {}; c = collections.Counter(); prev_fail = False; turn = 0; first = None
    for m in t["messages"]:
        if m["role"] == "assistant":
            tools = [b for b in m["content"] if b["type"] == "tool_use"]
            if not tools: continue
            turn += 1; c["recover"] += prev_fail
            for b in tools:
                uses[b["id"]] = b
                if DESC.search(str(b["input"].get("path", "")) + b["input"].get("code", "")): c["read"] = 1
        elif isinstance(m["content"], list):
            prev_fail = False
            for b in m["content"]:
                if b.get("type") != "tool_result": continue
                u = uses.get(b["tool_use_id"]); text = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                if u and not b.get("is_error") and DESC.search(str(u["input"].get("path", "")) + u["input"].get("code", "")): c["desc_chars"] += len(text)
                if failed(text, b.get("is_error")):
                    prev_fail = True; c["failed"] += 1; c["failed_programs"] += bool(u and u["name"] == "execute"); last = text.split("=> ")[-1].strip()
                    c["name_errors"] += bool(NAME.search(text)); c["load_code"] += bool(LOAD.match(last))
                    c["undefined_prop"] += last.startswith("TypeError: Cannot read properties of undefined")
                    c["misread"] += bool(MISREAD.match(last))
                elif u and u["name"] == "execute" and first is None: first = turn
    c["first_ok"] = first or turn
    return c

res = {}
for bench in ("mcpmark", "atlas-all", "atlas"):
    if not os.path.exists(f"{root}/{bench}/runs.jsonl"): continue
    ok = {(r["model"], r["task"].replace("/", "_"), r["rep"], r["arm"]) for r in map(json.loads, open(f"{root}/{bench}/runs.jsonl")) if not r.get("harnessError")}
    for model in sorted({k[0] for k in ok}):
        key = f"{bench}|{model}"; res[key] = {}
        for arm in bridge[key]:
            eps = []
            for f in glob.glob(f"{root}/{bench}/transcripts/{model}__*__{arm}.json"):
                _, task, rep, _ = f.rsplit("/", 1)[1][:-5].split("__")
                if (model, task, int(rep), arm) in ok: eps.append(episode(f))
            b = bridge[key][arm]
            res[key][arm] = s = {k: st.mean(e[k] for e in eps) for k in ("desc_chars", "name_errors", "failed", "failed_programs", "recover", "first_ok", "load_code", "undefined_prop", "misread")}
            s["read_eps"] = st.mean(e["read"] for e in eps); s["n"] = len(eps); s["desc_share"] = b["desc"] / b["cost"]
            print(f"{key:28} {arm:5} n={len(eps):3} " + " ".join(f"{k}={v:.3f}" if isinstance(v, float) else f"{k}={v}" for k, v in s.items()))
json.dump(res, open(out, "w"), indent=1)
