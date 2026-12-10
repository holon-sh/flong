"""The check of the session judge against pilot 11's, after the sessions have graded its answers.

    python judge_check_report.py <pilot 11's atlas-all/runs.jsonl> <out folder of judge_check_sample.py> [--json report.json]

Sample: for the answers a session has graded, how often it and pilot 11's judge (the same model through the API)
give a claim the same outcome of the three, and an answer the same pass or fail (a mean of 0.75 over its claims),
with every disagreement listed. Beside it, on the same answers, how often pilot 11's second judge (MCP-Atlas's own
model, <pilot 11>/judge-mcpatlas.jsonl) agreed with the first: two judges through the API on the same text.
Controls: whether each came out as it should.

It sets no pass mark: that is fixed in the protocol before any study answer is judged.
"""
import collections, json, os, sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
runs, out = args[0], args[1]
load = lambda path: [json.loads(line) for line in open(path) if line.strip()]
key = lambda r: f"{r['model']}|{r['task']}|{r['rep']}|{r['arm']}"
SCORE = {"fulfilled": 1, "partially_fulfilled": 0.5, "not_fulfilled": 0}
SHORT = {"fulfilled": "full", "partially_fulfilled": "part", "not_fulfilled": "none"}


def kappa(pairs):
    """Cohen's kappa of two raters over (a, b) pairs; None when chance agreement is complete."""
    n = len(pairs)
    if not n: return None
    observed = sum(a == b for a, b in pairs) / n
    left, right = collections.Counter(a for a, _ in pairs), collections.Counter(b for _, b in pairs)
    chance = sum(left[c] * right[c] for c in left) / n ** 2
    return None if chance == 1 else (observed - chance) / (1 - chance)


def agreement(pairs):
    same = sum(a == b for a, b in pairs); k = kappa(pairs)
    return f"{same} of {len(pairs)} ({100 * same / len(pairs):.1f}%), kappa {'none' if k is None else format(k, '.2f')}" if pairs else "none graded"


first = {key(r): r for r in load(runs)}
second = {key(r): r for r in load(os.path.join(os.path.dirname(os.path.dirname(runs)), "judge-mcpatlas.jsonl"))} if os.path.exists(os.path.join(os.path.dirname(os.path.dirname(runs)), "judge-mcpatlas.jsonl")) else {}
sample = load(f"{out}/sample/atlas-all/runs.jsonl")
graded = [r for r in sample if r["grade"].get("session")]
print(f"sample: {len(graded)} of {len(sample)} answers graded by a session" + (f"; {len(sample) - len(graded)} still pending" if len(graded) < len(sample) else ""))
report = {"sample": {"answers": len(sample), "graded": len(graded)}, "controls": {}}
if graded:
    claims, answers, api_claims, api_answers, rows = [], [], [], [], []
    for r in graded:
        p = first[key(r)]
        mine, theirs = r["grade"]["perClaim"], p["grade"]["perClaim"]
        if [c["claim"] for c in mine] != [c["claim"] for c in theirs]: sys.exit(f"{key(r)}: the session and pilot 11's judge were given different claims")
        claims += [(a["outcome"], b["outcome"]) for a, b in zip(theirs, mine)]
        answers.append((p["pass"], r["pass"]))
        g = second.get(key(r))
        if g and len(g["perClaim"]) == len(theirs):
            api_claims += [(a["outcome"], b["outcome"]) for a, b in zip(theirs, g["perClaim"])]; api_answers.append((p["pass"], g["secondPass"]))
        rows.append({"key": key(r), "arm": r["arm"], "model": r["model"], "task": r["task"], "pilotScore": p["score"], "sessionScore": r["score"], "pilotPass": p["pass"], "sessionPass": r["pass"],
                     "secondPass": g and g["secondPass"], "claims": [{"claim": a["claim"], "pilot": a["outcome"], "session": b["outcome"], "pilotReason": a["reason"], "sessionReason": b["reason"]} for a, b in zip(theirs, mine)]})
    table = collections.Counter(claims)
    print(f"\nclaims, the same outcome of three: {agreement(claims)}")
    print("   pilot 11's judge down, the session across:  " + "  ".join(f"{SHORT[c]:>5}" for c in SCORE))
    for a in SCORE: print(f"   {SHORT[a]:>43}  " + "  ".join(f"{table[a, b]:5}" for b in SCORE))
    print(f"   mean claim score: pilot 11's judge {sum(SCORE[a] for a, _ in claims) / len(claims):.3f}, the session {sum(SCORE[b] for _, b in claims) / len(claims):.3f}")
    print(f"\nanswers, the same pass or fail: {agreement(answers)}")
    cells = collections.Counter(answers)
    print(f"   both pass {cells[True, True]}, both fail {cells[False, False]}, only pilot 11's judge passes {cells[True, False]}, only the session passes {cells[False, True]}")
    gap = [abs(x["pilotScore"] - x["sessionScore"]) for x in rows]
    print(f"   an answer's two scores differ by {sum(gap) / len(gap):.3f} on average, by 0.25 or more in {sum(g >= 0.25 for g in gap)}")
    for arm in sorted({x["arm"] for x in rows}):
        of = [x for x in rows if x["arm"] == arm]
        print(f"   {arm}: {sum(x['pilotPass'] for x in of)} of {len(of)} pass by pilot 11's judge, {sum(x['sessionPass'] for x in of)} by the session")
    if api_answers:
        print(f"\nfor scale, the same answers by pilot 11's two judges through the API (Claude Sonnet and Gemini 3.1 Pro), {len(api_answers)} answers:")
        print(f"   claims, the same outcome of three: {agreement(api_claims)}")
        print(f"   answers, the same pass or fail: {agreement(api_answers)}")
    apart = [x for x in rows if x["pilotPass"] != x["sessionPass"]]
    print(f"\nanswers the two judges split on: {len(apart)}")
    for x in apart: print(f"   {x['key']}: pilot 11's judge {x['pilotScore']} ({'pass' if x['pilotPass'] else 'fail'}), the session {x['sessionScore']} ({'pass' if x['sessionPass'] else 'fail'})")
    differ = [(x, c) for x in rows for c in x["claims"] if c["pilot"] != c["session"]]
    print(f"claims the two judges split on: {len(differ)}")
    for x, c in differ:
        print(f"   {x['key']}: pilot {SHORT[c['pilot']]}, session {SHORT[c['session']]}: {c['claim'][:110]}")
        print(f"        pilot:   {c['pilotReason'][:200]}")
        print(f"        session: {c['sessionReason'][:200]}")
    report["sample"].update(rows=rows, claimTable={f"{a}|{b}": n for (a, b), n in table.items()}, claimKappa=kappa(claims), answerKappa=kappa(answers),
                            claimsSame=sum(a == b for a, b in claims), claims=len(claims), answersSame=sum(a == b for a, b in answers),
                            api={"answers": len(api_answers), "answersSame": sum(a == b for a, b in api_answers), "claims": len(api_claims), "claimsSame": sum(a == b for a, b in api_claims)})

controls = load(f"{out}/controls/atlas-all/runs.jsonl")
done = [r for r in controls if r["grade"].get("session")]
print(f"\ncontrols: {len(done)} of {len(controls)} graded by a session")
for kind, should in (("claims", True), ("other", False), ("altered", False)):
    of = [r for r in done if r["arm"] == kind]
    right = [r for r in of if r["pass"] == should]
    print(f"   {kind:8} should {'pass' if should else 'fail'}: {len(right)} of {len(of)} do")
    for r in of:
        if r["pass"] != should: print(f"        {r['task']}: score {r['score']} ({', '.join(SHORT[c['outcome']] for c in r['grade']['perClaim'])})")
    report["controls"][kind] = {"graded": len(of), "asExpected": len(right), "scores": [r["score"] for r in of]}
if "--json" in sys.argv: json.dump(report, open(sys.argv[sys.argv.index("--json") + 1], "w"), indent=1)
