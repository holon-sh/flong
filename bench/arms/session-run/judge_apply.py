"""A judging pass, after its relays and its sessions have ended: which grades count, and the write.

    python judge_apply.py <judge folder> <pass> <transcripts folder> <runs.jsonl>...

A grade counts when one session answered every claim of its answer, ran nothing but the relay's commands, was shown
every request whole, and ran on the judge's model at medium effort: read from the session's transcript
(analysis/session_tokens.py). Those grades are written to the records, with the empty answers
(src/judge-session.mts write). Every other answer stays pending, and the next pass judges it again:

    thrown      its session ran a command of its own, was shown only the head of a long request, ran on another
                model or at another effort, or its transcript does not show every claim answered
    lost        no session, or more than one, answered in its place
    unfinished  its session stopped before the last claim (the relay wrote no grade)

What the judging cost goes to <judge folder>/<pass>-sessions.jsonl, one line per session, kept apart from the
episodes' cost: the tokens the session used, and the tokens of the claims' requests and answers as the API would
count them, priced as the judge's own requests would be (each claim one request, nothing cached, no batch discount).
"""
import collections, datetime, glob, json, os, subprocess, sys

arms = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
sys.path.insert(0, os.path.join(arms, "analysis"))
import session_tokens

EFFORT = "medium"
folder, tag, transcripts, files = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4:]
when = lambda s: datetime.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()
load = lambda path: [json.loads(line) for line in open(path) if line.strip()]

relays = sorted(glob.glob(f"{folder}/relay-{tag}-*"))
if not relays: sys.exit(f"{folder} has no relay folder of pass {tag}")
if not all(os.path.exists(f"{r}/over") for r in relays): sys.exit(f"a relay of pass {tag} is still running: wait for judge_start.sh to end")
measured, _ = session_tokens.measure_all([p for p in sorted(glob.glob(f"{transcripts}/*.jsonl")) if not p.endswith("journal.jsonl")])
mine = [m for m in measured if m["relay"] in relays]
state_of = {}
rows, kept = [], []
for relay in relays:
    grades = {g["answer"]: g for g in load(f"{relay}/grades.jsonl")} if os.path.exists(f"{relay}/grades.jsonl") else {}
    for answer in sorted({json.load(open(f))["episode"] for f in glob.glob(f"{relay}/*.request.json")}):
        sessions = [m for m in mine if m["relay"] == relay and m["episode"] == answer and m["turns"]]
        grade, why = grades.get(answer), []
        if grade is None: state = "unfinished"
        elif len(sessions) != 1: state, why = "lost", [f"{len(sessions)} sessions answered in its place"]
        else:
            s = sessions[0]
            why = [str(x)[:100] for x in s["outside"][:2]] + [f for f in s["flags"] if "filed the rest" in f][:1]
            if s["effort"] != EFFORT: why.append(f"its session ran at {s['effort']} effort")
            if not str(s["model"]).startswith(grade["judge"]): why.append(f"its session ran on {s['model']}")
            if s["turns"] != len(grade["perClaim"]): why.append(f"its transcript shows {s['turns']} of {len(grade['perClaim'])} claims answered")
            state = "thrown" if why else "kept"
            if state == "kept": kept.append({"relay": relay, "answer": answer, "session": {"transcript": s["transcript"], "effort": s["effort"], "tokens": s["sessionTokens"]}})
        for s in sessions: state_of[s["transcript"]] = state
        rows.append({"relay": os.path.basename(relay), "answer": answer, "state": state, "why": "; ".join(why) or None})

kept_file = f"{folder}/{tag}-kept.jsonl"
open(kept_file, "w").write("".join(json.dumps(k) + "\n" for k in kept))
with open(f"{folder}/{tag}-sessions.jsonl", "w") as out:
    for s in mine:
        price = session_tokens.PRICES.get(s["model"])
        new = sum(s["results"]) - (session_tokens.PREAMBLE.get(s["model"], 0) if s["results"] else 0)  # a judge's request offers no tools
        written = sum(t[3] for t in s["perTurn"])
        s["judge"] = {"state": state_of.get(s["transcript"], "no claim answered"), "sessionTokens": s["sessionTokens"], "in": new, "out": written, "thinking": s["thinking"],
                      "apiUsd": price and round((new * price["in"] + written * price["out"]) / 1e6, 6), "seconds": when(s["ended"]) - when(s["started"]) if s["started"] else None}
        out.write(json.dumps({"relay": os.path.basename(s["relay"]), "answer": s["episode"], "transcript": s["transcript"], "model": s["model"], "effort": s["effort"], "claims": s["turns"],
                              **s["judge"], "flags": s["flags"], "outside": s["outside"]}) + "\n")

states = collections.Counter(r["state"] for r in rows)
print(f"pass {tag}: {len(rows)} answers given to sessions: " + ", ".join(f"{k} {states[k]}" for k in ("kept", "thrown", "lost", "unfinished")))
for r in rows:
    if r["state"] != "kept": print(f"   {r['state']:10} {r['relay']} answer {r['answer']}" + (f": {r['why']}" if r["why"] else ""))
total = lambda key, only=None: sum(s["judge"][key] or 0 for s in mine if only is None or s["judge"]["state"] == only)
print(f"judge sessions: {len(mine)}, using {total('sessionTokens'):,} session tokens ({total('sessionTokens', 'kept'):,} in the {states['kept']} kept); "
      f"the kept gradings as the API counts them: {total('in', 'kept'):,} tokens read, {total('out', 'kept'):,} written ({total('thinking', 'kept'):,} of them thinking), ${total('apiUsd', 'kept'):.2f} at the judge's price")
sys.stdout.flush()
done = subprocess.run(["node", "src/judge-session.mts", "write", "--kept", kept_file, *[os.path.realpath(f) for f in files]], cwd=arms)
if done.returncode: sys.exit(done.returncode)
if len(rows) > states["kept"]: print(f"{len(rows) - states['kept']} answers stay pending: judge them in another pass (judge_args.py and judge_start.sh with a new pass name)")
