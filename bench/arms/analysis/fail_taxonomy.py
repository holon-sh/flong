"""Why programs fail, per arm: every failed call from analysis/why_fail.py sorted into one category by its error,
per scored episode, plus how quickly an episode recovers from a wrong tool name.

    python analysis/fail_taxonomy.py fails.jsonl runs_root [runs_root ...] [--json out.json]

Categories, in the order they are tested:
  wrong tool name     the name is not a tool of the server (or not enabled for the task)
  bad arguments       the server rejected the arguments (schema validation)
  misread result      the program read a result as the wrong shape (missing property, not a function, bad JSON)
  runtime guess       the program reached for a runtime the sandbox lacks (Bun, Deno, require, the harness's own tools)
  outside workspace   the program read a file outside the workspace (the sandbox refuses it); pilots 7 and 9 counted
                      these two together as "sandbox"
  wrong path          a path outside the server's allowed directories, a missing workspace file, a missing parent
  syntax              the program did not parse
  tool failed         the tool itself failed (HTTP error, timeout, a broken server in this network)
  other
"""
import collections, json, os, re, sys

fails_file, roots = sys.argv[1], [a for a in sys.argv[2:] if not a.startswith("--") and not a.endswith(".json")]
CATS = [
    ("wrong tool name", re.compile(r"Unknown tool|no such tool|is not enabled for this task|servers\.[\w$]+\.[\w$]+ is not a function|Tool .* not found")),
    ("bad arguments", re.compile(r"-32602|[Ii]nvalid arguments|[Vv]alidation|invalid_type|[Rr]equired (property|parameter|argument)|must have required|Expected .* received|is required")),
    ("misread result", re.compile(r"Cannot read properties of (undefined|null)|is not a function|is not iterable|Unexpected token|is not valid JSON|JSON\.parse|Cannot convert undefined")),
    # Pilot 10, amendment 2: two kinds that pilots 7 and 9 counted together as "sandbox".
    ("runtime guess", re.compile(r"(Bun|Deno|require|read_workspace_file|list_workspace|readFile|fs|read_tools|read) is not defined|Cannot find (module|package)")),
    ("outside workspace", re.compile(r"Access to this API has been restricted")),
    ("wrong path", re.compile(r"path outside allowed directories|no such file or directory|Parent directory does not exist|ENOENT|not a directory|does not exist")),
    ("syntax", re.compile(r"SyntaxError")),
    ("tool failed", re.compile(r"Error executing tool|HTTP error|timed out|[Tt]imeout|MCP error|ECONNRESET|fetch failed|The assistant can tell the user|robots|status code|rate limit|429|503|500")),
]
def category(r):
    text = r["last"] + "\n" + r["error"][-600:]
    for name, rx in CATS:
        if rx.search(text): return name
    return "other"

rows = [json.loads(l) for l in open(fails_file)]
group = lambda run: "pilot 7" if run.startswith("pilot-v7") else "main run"
# Scored code-mode episodes per (group, set, model, arm), to turn counts into rates.
eps = collections.Counter()
for root in roots:
    for bench in ("mcpmark", "atlas-all", "atlas"):
        p = f"{root}/{bench}/runs.jsonl"
        if not os.path.exists(p): continue
        ok = {}
        for r in map(json.loads, open(p)):
            k = (r["model"], r["task"], r["rep"], r["arm"])
            if r.get("harnessError"): ok.pop(k, None)
            else: ok[k] = r
        for (m, _, _, a) in ok:
            if a in ("raw", "raw-compact", "raw-names", "flong-full", "flong", "flong-next"): eps[(group(root.split("/")[-1]), bench, m.split("-")[1], a)] += 1

counts = collections.Counter(); names = collections.defaultdict(collections.Counter)
for r in rows:
    k = (group(r["run"]), r["bench"], r["model"], r["arm"])
    counts[k + (category(r),)] += 1
    if category(r) == "wrong tool name": names[k][(r["task"], r["rep"])] += 1

order = ["wrong tool name", "bad arguments", "misread result", "runtime guess", "outside workspace", "wrong path", "syntax", "tool failed", "other"]
out = {}
for k in sorted(eps):
    n = eps[k]
    rate = {c: counts[k + (c,)] / n for c in order}
    eps_with = len(names[k]); repeats = sum(v - 1 for v in names[k].values())
    out["|".join(k)] = {"episodes": n, "per_episode": rate, "name_error_episodes": eps_with, "repeat_name_errors_per_affected_episode": repeats / eps_with if eps_with else 0}
    print(f"{' | '.join(k):42s} n={n:4d}  " + "  ".join(f"{c} {rate[c]:.2f}" for c in order)
          + f"  | name-error episodes {eps_with}, repeats/affected {out['|'.join(k)]['repeat_name_errors_per_affected_episode']:.2f}")
if "--json" in sys.argv: json.dump(out, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)
