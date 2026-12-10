"""Stage 2, build and prompt: session-run episodes of MCPMark's 30 filesystem tasks in three cells.

    python stage2_report.py <bench/arms> <root with lanes> <transcripts folder> [more roots ...] [--json out.json] [--keep-thrown]

--keep-thrown is a sensitivity check: every episode's first run is kept, thrown away or not, and its rerun ignored.

A lane is <root>/<chain>-<cell>/{relay,out} (stage2_chain.sh):
    cell a   pilot 11's flong build, pilot 11's prompt      code mode and flong
    cell b   merged main's flong build, the study's prompt  code mode and flong
    cell c   merged main's flong build, pilot 11's prompt   flong only
    cell d   the fixed flong build, the study's prompt   code mode and flong   (cell b again: a whole result's
             content blocks are not enumerable, so a logged result holds its text once)
Roots are read in the order given: an episode run again in a later root replaces a thrown or lost one.
Each session's token counts come from its transcript (analysis/session_tokens.py); a session is joined to the
runner's record by time, as in bridge_report.py.
"""
import json, os, sys, glob, collections, statistics as st, random, datetime, re

args = [a for a in sys.argv[1:] if not a.startswith("--")]
out_json = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
if out_json: args.remove(out_json)
arms, roots, tdir = args[0], [os.path.realpath(r) for r in args[1:2] + args[3:]], args[2]
sys.path.insert(0, os.path.join(arms, "analysis"))
import session_tokens

when = lambda s: datetime.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()
FS_REFUSED = "Access to this API has been restricted"
CELLS = {"a": ("pilot build", "pilot prompt"), "b": ("merged main", "study prompt"), "c": ("merged main", "pilot prompt"), "d": ("fixed build", "study prompt")}
# a result that prints an MCP result's content blocks beside its structuredContent: the same text twice
DOUBLED = re.compile(r"content:\s*\[\s*\{\s*type:|\"content\":\s*\[\s*\{\s*\"type\"")

# pilot 11, Haiku, MCPMark: per (task, arm) the list of billed episodes
api = collections.defaultdict(list)
for l in open(f"{arms}/results/pilot-v11/mcpmark/runs.jsonl"):
    r = json.loads(l)
    if r.get("harnessError") or r["model"] != "claude-haiku-5-5" or r["arm"] not in ("raw", "flong-next"): continue
    api[(r["task"], r["arm"])].append(r)
# the bridge: the general-purpose stand-in on the same set-up as cell a
bridge = {}
bp = f"{arms}/session-run/bridge-2026-12-09/report.json"
if os.path.exists(bp):
    for r in json.load(open(bp))["rows"]: bridge[(r["task"], r["arm"])] = r

paths = [p for p in sorted(glob.glob(f"{tdir}/*.jsonl")) if not p.endswith("journal.jsonl")]
measured, med = session_tokens.measure_all(paths)
by = collections.defaultdict(list)
for m in measured:
    if m["relay"]: by[(m["relay"], m["episode"])].append(m)
first_prompt = {}  # transcript -> tokens of the session's prompt on its first call
for p in paths:
    for l in open(p):
        try: u = (json.loads(l).get("message") or {}).get("usage")
        except Exception: continue
        if u: first_prompt[os.path.basename(p)] = u.get("input_tokens", 0) + u.get("cache_read_input_tokens", 0) + u.get("cache_creation_input_tokens", 0); break


def trace(relay, episode):
    """What the runner sent back during one episode: tool results that were errors (first line), the fs refusals
    among them, and results that hold a whole MCP result (its text in content blocks and in structuredContent)."""
    errors, refused, whole, results, chars, whole_chars, doubled, doubled_chars = [], 0, 0, 0, 0, 0, 0, 0
    for f in sorted(glob.glob(f"{relay}/*.request.json")):
        q = json.load(open(f))
        if q["episode"] != episode: continue
        for m in q["messages"]:
            for b in (m["content"] if isinstance(m["content"], list) else []):
                if b.get("type") != "tool_result": continue
                c = b.get("content"); text = c if isinstance(c, str) else "\n".join(x.get("text", "") for x in c or [] if isinstance(x, dict))
                results += 1; chars += len(text)
                if FS_REFUSED in text: refused += 1
                if '"structuredContent"' in text or "structuredContent:" in text:
                    whole += 1; whole_chars += len(text)
                    if DOUBLED.search(text): doubled += 1; doubled_chars += len(text)
                if b.get("is_error"): errors.append(text.strip().split("\n")[0][:160])
    programs = []
    for f in sorted(glob.glob(f"{relay}/*.response.json")):
        n = int(os.path.basename(f)[:4]); rq = f"{relay}/{n:04d}.request.json"
        if not os.path.exists(rq) or json.load(open(rq))["episode"] != episode: continue
        a = json.load(open(f))
        if isinstance(a, list): programs += [b["input"].get("code", "") for b in a if b.get("type") == "tool_use" and b.get("name") == "execute"]
    return {"errors": errors, "fsRefused": refused, "whole": whole, "results": results, "chars": chars, "wholeChars": whole_chars, "doubled": doubled, "doubledChars": doubled_chars,
            "reads": {"content": sum(1 for p in programs if re.search(r"\.content\b", p)), "structured": sum(1 for p in programs if "structuredContent" in p), "text": sum(1 for p in programs if re.search(r"\btext\(", p)), "programs": len(programs)}}


rows, lost = [], []
for root in roots:
    for runs in sorted(glob.glob(f"{root}/*/out/mcpmark/runs.jsonl")):
        lane = os.path.dirname(os.path.dirname(os.path.dirname(runs))); relay = os.path.join(lane, "relay"); name = os.path.basename(lane)
        cell = name.rsplit("-", 1)[-1]
        first = {}
        for f in sorted(glob.glob(f"{relay}/*.request.json")):
            q = json.load(open(f)); first.setdefault(q["episode"], os.path.getmtime(f))
        before = 0.0
        for l in open(runs):
            r = json.loads(l); at = when(r["at"])
            eps = [e for e, t in first.items() if before < t <= at]; before = at
            key = (cell, r["task"], r["arm"])
            if r.get("harnessError"): lost.append((name, *key, str(r["harnessError"])[:90])); continue
            s = [m for e in eps for m in by.get((os.path.realpath(relay), e), []) if m["turns"]]
            if len(eps) != 1 or len(s) != 1: lost.append((name, *key, f"{len(eps)} episodes and {len(s)} sessions in its time")); continue
            s = s[0]; t = trace(relay, eps[0])
            rows.append({"lane": name, "cell": cell, "task": r["task"], "arm": r["arm"], "pass": bool(r["pass"]), "turns": r["turns"], "sessionTurns": s["turns"], "prompt": r.get("prompt"), "flong": str(r.get("flong"))[:8],
                         "cost": s["costUsd"], "first": sum(s["perTurn"][0][:3]) if s["perTurn"] else None, "out": sum(x[3] for x in s["perTurn"]), "thinking": s["thinking"], "calls": s["calls"],
                         "sessionTokens": s["sessionTokens"], "seconds": when(s["ended"]) - when(s["started"]), "outsideCalls": [str(x)[:100] for x in s["outside"]], "outside": len(s["outside"]), "flags": s["flags"],
                         "failedTurns": r.get("failedTurns"), "toolTurns": r.get("toolTurns"), "programs": r.get("programs"), "programErrors": r.get("programErrors"),
                         "episode": eps[0], "fsRefused": t["fsRefused"], "whole": t["whole"], "results": t["results"], "resultChars": t["chars"], "wholeChars": t["wholeChars"], "doubled": t["doubled"], "doubledChars": t["doubledChars"], "errors": t["errors"], "reads": t["reads"], "firstPrompt": first_prompt.get(s["transcript"])})

thrown = [r for r in rows if r["outside"] or any("filed the rest" in f for f in r["flags"])]
clean = {}
for r in rows:
    key = (r["cell"], r["task"], r["arm"])
    if "--keep-thrown" in sys.argv: clean.setdefault(key, r)  # sensitivity: the first run of every episode, thrown or not
    elif r not in thrown: clean[key] = r  # roots in order: a later run replaces an earlier one
print(f"episodes with a record and a session: {len(rows)}; thrown away: {len(thrown)}; kept: {len(clean)}; lost (harness error or no single session): {len(lost)}")
for x in thrown: print("   thrown:", x["lane"], x["task"], x["arm"], x["outsideCalls"][:2], [f for f in x["flags"] if "filed" in f][:1])
for x in lost: print("   lost:", *x)
rows = list(clean.values())
want = {(c, t, a) for c in {r["cell"] for r in rows} for t in {r["task"] for r in rows} for a in (("flong-next",) if c == "c" else ("raw", "flong-next"))}
missing = sorted(want - set(clean))
print(f"cells: " + ", ".join(f"{c} {sum(1 for r in rows if r['cell'] == c)}" for c in CELLS) + f"; missing {len(missing)}")
for m in missing: print("   missing:", *m)
print("constants:", {k: (round(v, 1) if isinstance(v, float) else v) for k, v in med.items()})
flagged = collections.Counter(re.sub(r"\d+", "N", f)[:70] for r in rows for f in r["flags"])
print("flags:", dict(flagged))

group = lambda cell, arm: {r["task"]: r for r in rows if r["cell"] == cell and r["arm"] == arm}
G = {(c, a): group(c, a) for c in CELLS for a in ("raw", "flong-next")}

def ratio(pairs):  # {task: (x, y)} -> sum y / sum x - 1
    return sum(y for _, y in pairs.values()) / sum(x for x, _ in pairs.values()) - 1

def boot(pairs, n=10000, seed=11):
    rng = random.Random(seed); keys = list(pairs); xs = []
    for _ in range(n):
        pick = [pairs[rng.choice(keys)] for _ in keys]
        xs.append(sum(y for _, y in pick) / sum(x for x, _ in pick) - 1)
    xs.sort(); return [xs[int(0.025 * n)], xs[int(0.975 * n)]]

def compare(name, x, y, key="cost"):
    ts = sorted(set(x) & set(y))
    if len(ts) < 3: print(f"   {name}: {len(ts)} tasks in both, too few"); return None
    pairs = {t: (x[t][key], y[t][key]) for t in ts}
    lo, hi = boot(pairs)
    print(f"   {name:58} {len(ts):>2} tasks  {ratio(pairs):+.1%} [{lo:+.1%}, {hi:+.1%}]")
    return {"tasks": len(ts), "change": ratio(pairs), "ci": [lo, hi]}

summary = {"cells": {}, "contrasts": {}, "standin": {}}
print("\nper cell and client: episodes, passes, cost per episode, turns, lost turns on fs, failed tool turns")
for (c, a), g in G.items():
    if not g: continue
    v = list(g.values()); n = len(v)
    tool = sum(r["toolTurns"] or 0 for r in v); failed = sum(r["failedTurns"] or 0 for r in v)
    summary["cells"][f"{c}/{a}"] = d = {"build": CELLS[c][0], "prompt": CELLS[c][1], "client": a, "episodes": n, "pass": sum(r["pass"] for r in v), "cost": sum(r["cost"] for r in v), "turns": sum(r["turns"] for r in v) / n,
        "out": sum(r["out"] for r in v) / n, "fsRefusedEpisodes": sum(1 for r in v if r["fsRefused"]), "fsRefusals": sum(r["fsRefused"] for r in v), "failedTurnShare": failed / max(1, tool),
        "wholeResults": sum(r["whole"] for r in v), "results": sum(r["results"] for r in v), "resultChars": sum(r["resultChars"] for r in v), "wholeChars": sum(r["wholeChars"] for r in v), "doubledResults": sum(r["doubled"] for r in v), "doubledChars": sum(r["doubledChars"] for r in v),
        "inputCost": sum(r["cost"] - r["out"] * session_tokens.PRICES["claude-haiku-5-5"]["out"] / 1e6 for r in v), "outputCost": sum(r["out"] * session_tokens.PRICES["claude-haiku-5-5"]["out"] / 1e6 for r in v), "thinking": sum(r["thinking"] for r in v), "sessionTokensMedian": st.median(r["sessionTokens"] for r in v), "secondsMedian": st.median(r["seconds"] for r in v),
        "costPerSuccess": sum(r["cost"] for r in v) / max(1, sum(r["pass"] for r in v))}
    print(f"   {c} {CELLS[c][0]:11} {CELLS[c][1]:12} {a:10} n={n:>2} pass {d['pass']:>2} ({d['pass'] / n:.0%})  ${d['cost'] / n:.5f}/episode  turns {d['turns']:.1f}  fs-refused in {d['fsRefusedEpisodes']:>2} episodes ({d['fsRefusals']} refusals)  failed tool turns {d['failedTurnShare']:.1%}  results holding structuredContent {d['wholeResults']}/{d['results']}  result characters {d['resultChars']:,} ({d['wholeChars'] / max(1, d['resultChars']):.0%} in whole results; text twice in {d['doubledResults']} results, {d['doubledChars']:,} characters)")

print("\ncontrasts: change in summed cost, second against first, with a 95% interval from resampling tasks")
C = summary["contrasts"]
C["a: flong vs code mode"] = compare("cell a (pilot build, pilot prompt): flong vs code mode", G[("a", "raw")], G[("a", "flong-next")])
C["b: flong vs code mode"] = compare("cell b (merged main, study prompt): flong vs code mode", G[("b", "raw")], G[("b", "flong-next")])
C["prompt on code mode"] = compare("the fs sentence on code mode: b against a", G[("a", "raw")], G[("b", "raw")])
C["prompt on flong (main)"] = compare("the fs sentence on flong, merged main: b against c", G[("c", "flong-next")], G[("b", "flong-next")])
C["build (pilot prompt)"] = compare("the build, pilot prompt: merged main (c) against pilot (a)", G[("a", "flong-next")], G[("c", "flong-next")])
for key, label in (("turns", "turns"), ("out", "output tokens")):
    C[f"prompt on code mode, {label}"] = compare(f"   {label}: the fs sentence on code mode", G[("a", "raw")], G[("b", "raw")], key)
    C[f"prompt on flong (main), {label}"] = compare(f"   {label}: the fs sentence on flong, merged main", G[("c", "flong-next")], G[("b", "flong-next")], key)
    C[f"build (pilot prompt), {label}"] = compare(f"   {label}: merged main against pilot build", G[("a", "flong-next")], G[("c", "flong-next")], key)

if G[("d", "flong-next")]:
    print("\nthe fixed build (cell d) against merged main (cell b), the study's prompt in both")
    C["d: flong vs code mode"] = compare("cell d (fixed build, study prompt): flong vs code mode", G[("d", "raw")], G[("d", "flong-next")])
    C["fix on flong"] = compare("the fix on flong: d against b", G[("b", "flong-next")], G[("d", "flong-next")])
    C["code mode again"] = compare("code mode run again, nothing changed: d against b", G[("b", "raw")], G[("d", "raw")])
    C["fixed build vs pilot build"] = compare("fixed build, study prompt (d) against pilot build, pilot prompt (a), flong", G[("a", "flong-next")], G[("d", "flong-next")])
    for key, label in (("turns", "turns"), ("out", "output tokens"), ("resultChars", "result characters")):
        C[f"d: flong vs code mode, {label}"] = compare(f"   {label}: cell d, flong vs code mode", G[("d", "raw")], G[("d", "flong-next")], key)
        C[f"fix on flong, {label}"] = compare(f"   {label}: the fix on flong", G[("b", "flong-next")], G[("d", "flong-next")], key)
        C[f"code mode again, {label}"] = compare(f"   {label}: code mode run again", G[("b", "raw")], G[("d", "raw")], key)
    # difference in differences: flong's change from b to d less code mode's, per task
    ts = sorted(set(G[("b", "raw")]) & set(G[("d", "raw")]) & set(G[("b", "flong-next")]) & set(G[("d", "flong-next")]))
    quad = {t: (G[("b", "raw")][t]["cost"], G[("b", "flong-next")][t]["cost"], G[("d", "raw")][t]["cost"], G[("d", "flong-next")][t]["cost"]) for t in ts}
    rel = lambda q: (sum(x[3] for x in q) / sum(x[2] for x in q)) / (sum(x[1] for x in q) / sum(x[0] for x in q)) - 1
    rng = random.Random(11); xs = sorted(rel([quad[rng.choice(ts)] for _ in ts]) for _ in range(10000))
    C["fix, relative to code mode"] = {"tasks": len(ts), "change": rel(list(quad.values())), "ci": [xs[250], xs[9750]]}
    print(f"   flong's cost relative to code mode's, d against b: {C['fix, relative to code mode']['change']:+.1%} [{xs[250]:+.1%}, {xs[9750]:+.1%}] on {len(ts)} tasks")

# cell a beside pilot 11 and beside the bridge: the shell-only stand-in's check
a_rows = [r for r in rows if r["cell"] == "a"]
S = summary["standin"]
if a_rows:
    ts = sorted(set(G[("a", "raw")]) & set(G[("a", "flong-next")]))
    apim = {t: (st.mean(x["costUsd"] for x in api[(t, "raw")]), st.mean(x["costUsd"] for x in api[(t, "flong-next")])) for t in ts if api.get((t, "raw")) and api.get((t, "flong-next"))}
    if len(apim) >= 3:
        S["pilot11"] = {"tasks": len(apim), "change": ratio(apim), "ci": boot(apim)}
        reps = sorted({x["rep"] for t in apim for x in api[(t, "raw")]}); single = []
        for rep in reps:
            one = {}
            for t in apim:
                x = [e for e in api[(t, "raw")] if e["rep"] == rep]; y = [e for e in api[(t, "flong-next")] if e["rep"] == rep]
                if x and y: one[t] = (x[0]["costUsd"], y[0]["costUsd"])
            if len(one) == len(apim): single.append(ratio(one))
        S["pilot11"]["singleRuns"] = single
        print(f"\npilot 11 on the same {len(apim)} tasks, mean of five billed runs: {ratio(apim):+.1%} [{S['pilot11']['ci'][0]:+.1%}, {S['pilot11']['ci'][1]:+.1%}]; one run at a time: {', '.join(f'{x:+.1%}' for x in single)}")
    br = {t: (bridge[(t, "raw")]["cost"], bridge[(t, "flong-next")]["cost"]) for t in ts if (t, "raw") in bridge and (t, "flong-next") in bridge}
    if len(br) >= 3:
        S["bridge"] = {"tasks": len(br), "change": ratio(br), "ci": boot(br)}
        print(f"the bridge's general-purpose stand-in on the same {len(br)} tasks: {ratio(br):+.1%} [{S['bridge']['ci'][0]:+.1%}, {S['bridge']['ci'][1]:+.1%}]")
    same = sum(1 for r in a_rows if (x := api.get((r["task"], r["arm"]))) and r["first"] == sum(x[0]["perTurn"][0][:3]))
    off = collections.Counter(r["first"] - sum(api[(r["task"], r["arm"])][0]["perTurn"][0][:3]) for r in a_rows if api.get((r["task"], r["arm"])))
    agree = collections.Counter(); inside = collections.Counter()
    for r in a_rows:
        x = api.get((r["task"], r["arm"]), [])
        if not x: continue
        p = sum(1 for e in x if e["pass"])
        agree[("pass" if r["pass"] else "fail", "always" if p == len(x) else "never" if p == 0 else "mixed")] += 1
        cs = sorted(e["costUsd"] for e in x); inside["below" if r["cost"] < cs[0] else "above" if r["cost"] > cs[-1] else "inside"] += 1
    settled = sum(v for k, v in agree.items() if k[1] != "mixed"); agreed = agree[("pass", "always")] + agree[("fail", "never")]
    api_cost = sum(st.mean(e["costUsd"] for e in api[(r["task"], r["arm"])]) for r in a_rows if api.get((r["task"], r["arm"])))
    api_out = sum(st.mean(e["outputTokens"] for e in api[(r["task"], r["arm"])]) for r in a_rows if api.get((r["task"], r["arm"])))
    api_turns = sum(st.mean(e["turns"] for e in api[(r["task"], r["arm"])]) for r in a_rows if api.get((r["task"], r["arm"])))
    used = [r for r in a_rows if api.get((r["task"], r["arm"]))]
    tot = lambda k, v=None: sum(r[k] for r in (v or used))
    S.update({"firstRequestSame": [same, len(a_rows)], "firstRequestOff": sorted(off.items()), "passAgree": [agreed, settled], "inside": dict(inside),
              "ratios": {"cost": tot("cost") / api_cost, "out": tot("out") / api_out, "turns": tot("turns") / api_turns, "thinking": tot("thinking") / max(1, tot("out"))}})
    print(f"cell a, first request = pilot 11's billed count: {same} of {len(a_rows)}; session - bill: {sorted(off.items())}")
    print(f"cell a, pass or fail as the API's five runs where they agreed: {agreed} of {settled}; cost against the API's five runs: {dict(inside)}")
    print(f"cell a, sessions / pilot 11's mean: cost {S['ratios']['cost']:.2f} | output {S['ratios']['out']:.2f} | turns {S['ratios']['turns']:.2f} | thinking share of output {S['ratios']['thinking']:.2f}")
    bb = [(r, bridge[(r["task"], r["arm"])]) for r in a_rows if (r["task"], r["arm"]) in bridge]
    if bb:
        S["againstBridge"] = {"episodes": len(bb), "cost": sum(r["cost"] for r, _ in bb) / sum(b["cost"] for _, b in bb), "out": sum(r["out"] for r, _ in bb) / sum(b["out"] for _, b in bb),
                              "turns": sum(r["turns"] for r, _ in bb) / sum(b["turns"] for _, b in bb), "samePass": sum(1 for r, b in bb if r["pass"] == b["pass"]),
                              "sessionTokens": [st.median(r["sessionTokens"] for r, _ in bb), st.median(b["sessionTokens"] for _, b in bb)], "seconds": [st.median(r["seconds"] for r, _ in bb), st.median(b["seconds"] for _, b in bb)],
                              "sessionTokensTotal": [sum(r["sessionTokens"] for r, _ in bb), sum(b["sessionTokens"] for _, b in bb)]}
        x = S["againstBridge"]
        print(f"cell a against the bridge's sessions on the same {len(bb)} episodes: cost {x['cost']:.2f} | output {x['out']:.2f} | turns {x['turns']:.2f} | same pass or fail in {x['samePass']}")
        print(f"   tokens through the subscription per episode, median: {x['sessionTokens'][0]:,.0f} against {x['sessionTokens'][1]:,.0f}; seconds {x['seconds'][0]:.0f} against {x['seconds'][1]:.0f}")

toks = sorted(r["sessionTokens"] for r in rows); secs = sorted(r["seconds"] for r in rows); fp = sorted(r["firstPrompt"] for r in rows if r["firstPrompt"])
summary["perEpisode"] = {"tokens": st.median(toks), "tokensMean": st.mean(toks), "tokensTotal": sum(toks), "seconds": st.median(secs), "firstPrompt": st.median(fp) if fp else None, "callsPerTurn": sum(r["calls"] for r in rows) / sum(r["turns"] for r in rows)}
print(f"\nper episode, all cells: tokens through the subscription median {st.median(toks):,.0f} mean {st.mean(toks):,.0f} total {sum(toks):,.0f}; seconds median {st.median(secs):.0f}; the stand-in's prompt on its first call, median {summary['perEpisode']['firstPrompt']}; calls per turn {summary['perEpisode']['callsPerTurn']:.2f}")

# what came back as an error, by cell and client: the first line of each error, numbers and paths taken out
print("\nerrors returned to the agent, by cell and client (first line, most frequent)")
kinds = {}
for (c, a), g in G.items():
    if not g: continue
    k = collections.Counter()
    for r in g.values():
        for e in r["errors"]: k[re.sub(r"/[\w./-]+", "<path>", re.sub(r"\d+", "N", e))[:110]] += 1
    kinds[f"{c}/{a}"] = k.most_common(12)
    print(f"   {c}/{a}: {sum(k.values())} errors")
    for e, n in k.most_common(6): print(f"      {n:>3}  {e}")
summary["errors"] = kinds
reads = {}
for (c, a), g in G.items():
    if not g or a != "flong-next": continue
    reads[c] = {k: sum(r["reads"][k] for r in g.values()) for k in ("programs", "content", "structured", "text")}
summary["flongReads"] = reads
print("\nflong programs that name .content, structuredContent, text(: ", reads)

if out_json:
    json.dump({"rows": rows, "thrown": thrown, "lost": lost, "missing": missing, "summary": summary, "constants": med}, open(out_json, "w"), indent=1)
