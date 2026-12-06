"""Where the turns of code-mode episodes go, per arm (every model in the directory; split by model to compare models).

  doc        the turn reads an API description (workspace tool, or a program opening one)
  recover    the turn follows a failed call or program
  first-call turns until the first program that made a successful MCP call
  other      every other tool turn (looking at data, acting, checking)
Also: how programs consume results, and what the failures were.
"""
import glob, json, re, sys, collections, statistics as st

DESC = re.compile(r"servers/[^/\s'\"]+/(tools\.json|index\.d\.mts|client\.d\.mts)")
def failed(text, err):
    return err or bool(re.match(r"^(\w*Error|ToolError)", text.split("=> ")[-1].strip()))

def analyse(f):
    t = json.load(open(f)); uses = {}; out = collections.Counter(); prev_fail = False; first = None; turn = 0
    for m in t["messages"]:
        if m["role"] == "assistant":
            tools = [b for b in m["content"] if b["type"] == "tool_use"]
            if not tools: continue
            turn += 1
            for b in tools: uses[b["id"]] = b
            code = " ".join(b["input"].get("code", "") for b in tools if b["name"] == "execute")
            doc = any(b["name"] in ("read_file", "read_workspace_file", "list_files", "list_workspace") for b in tools) or bool(DESC.search(code))
            kind = "recover" if prev_fail else "doc" if doc else "other"
            out[kind] += 1
            if re.search(r"\.content\s*\[\s*0\s*\]\s*\.text|\.content\?\.\[0\]", code): out["prog_digs_content_text"] += 1
            if re.search(r"JSON\.parse", code): out["prog_json_parse"] += 1
            out["programs"] += sum(1 for b in tools if b["name"] == "execute")
            out["code_chars"] += len(code)
        elif isinstance(m["content"], list):
            prev_fail = False
            for b in m["content"]:
                if b.get("type") != "tool_result": continue
                u = uses.get(b["tool_use_id"]); text = b["content"] if isinstance(b["content"], str) else json.dumps(b["content"])
                if failed(text, b.get("is_error")):
                    prev_fail = True
                    out["fail:" + re.sub(r"[\d/'\"`].*", "", text.split("=> ")[-1].replace("Error: ", "", 1))[:40]] += 1
                elif u and u["name"] == "execute" and first is None:
                    first = turn
    out["first_ok_program_turn"] = first or 0
    out["turns"] = turn
    return out

for d in sys.argv[1:]:
    for arm in ("raw", "flong", "flong-next"):
        rs = [analyse(f) for f in glob.glob(f"{d}/transcripts/*__{arm}.json")]
        if not rs: continue
        keys = ["turns", "doc", "recover", "other", "first_ok_program_turn", "programs", "code_chars", "prog_digs_content_text", "prog_json_parse"]
        print(f"{d.split('results/')[-1]:18} {arm:5} n={len(rs):2} " + " ".join(f"{k}={st.mean(r[k] for r in rs):.1f}" for k in keys))
        fails = collections.Counter()
        for r in rs:
            for k, v in r.items():
                if k.startswith("fail:"): fails[k[5:]] += v
        print("    top failures:", "; ".join(f"{k.strip()} x{v}" for k, v in fails.most_common(6)))
