"""Stage 3's episodes, each runner's record joined to the session that answered it.

A lane is <root>/<lane>/ (stage3_lane.sh, stage3_atlas_lane.sh): per segment (clients, tools) one records file,
out-<segment>/<benchmark>/runs.jsonl, and one relay folder per start, relay-<pass>-<segment>. A record is joined to its episode by time (the
episode whose first request falls between the record before it and itself) and the episode to its session by the
relay folder and episode number in the session's own commands (analysis/session_tokens.py).

    episodes(arms, root, transcripts) -> rows, one per record, in the order recorded

A row's "state" is
    kept     the record has one session, and the session kept to the relay's commands
    thrown   its session ran a command of its own, was shown only the head of a long output, or ran at another
             reasoning effort than the record's
    lost     a good record with no single session to measure it by
    error    a harness error (the runner runs these again by itself)
Thrown and lost episodes are run again (stage3_thrown.py). An episode's result is its last kept row; its first row
with a session is what the sensitivity analysis keeps in place of that.
"""
import datetime, glob, json, os, sys

when = lambda s: datetime.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def episodes(arms, root, transcripts):
    sys.path.insert(0, os.path.join(arms, "analysis"))
    import session_tokens
    paths = [p for p in sorted(glob.glob(f"{transcripts}/*.jsonl")) if not p.endswith("journal.jsonl")]
    measured, _ = session_tokens.measure_all(paths)
    by = {}
    for m in measured:
        if m["relay"]: by.setdefault((os.path.realpath(m["relay"]), m["episode"]), []).append(m)
    rows = []
    for runs in sorted(glob.glob(f"{root}/*/out-*/*/runs.jsonl")):
        out = os.path.dirname(os.path.dirname(runs)); lane = os.path.dirname(out); segment = os.path.basename(out)[4:]
        first = {}  # (relay folder, episode) -> when its first request was written
        for relay in sorted(glob.glob(f"{lane}/relay-*-{segment}")):
            for f in sorted(glob.glob(f"{relay}/*.request.json")):
                first.setdefault((os.path.realpath(relay), json.load(open(f))["episode"]), os.path.getmtime(f))
        before = 0.0
        for line in open(runs):
            r = json.loads(line); at = when(r["at"])
            eps = [e for e, t in first.items() if before < t <= at]; before = at
            sessions = [m for e in eps for m in by.get(e, []) if m["turns"]]
            row = {"lane": os.path.basename(lane), "segment": segment, "model": r["model"], "task": r["task"], "rep": r["rep"], "arm": r["arm"], "at": r["at"],
                   "effort": r.get("effort"), "pass": bool(r.get("pass")), "graded": not (r.get("grade") or {}).get("pending"), "turns": r.get("turns"), "toolCalls": r.get("toolCalls"), "failedTurns": r.get("failedTurns"),
                   "flong": str(r.get("flong"))[:7], "prompt": r.get("prompt"), "harness": r.get("harness")}
            if r.get("harnessError"): row.update(state="error", why=str(r["harnessError"])[:120])
            elif len(eps) != 1 or len(sessions) != 1: row.update(state="lost", why=f"{len(eps)} episodes and {len(sessions)} sessions in its time")
            else:
                s = sessions[0]; filed = [f for f in s["flags"] if "filed the rest" in f]
                level = [] if s["effort"] == r.get("effort") else [f"its session ran at {s['effort']} effort"]
                row.update(state="thrown" if s["outside"] or filed or level else "kept", why=("; ".join([str(x)[:100] for x in s["outside"][:2]] + filed[:1] + level) or None),
                           relay=eps[0][0], episode=eps[0][1], cost=s["costUsd"], out=sum(x[3] for x in s["perTurn"]), thinking=s["thinking"], sessionTurns=s["turns"],
                           sessionTokens=s["sessionTokens"], seconds=when(s["ended"]) - when(s["started"]), flags=s["flags"])
            rows.append(row)
    return rows


def results(rows, first=False):
    """{(model, task, rep, arm): row}: each episode's last kept row, or with first its first row that has a session."""
    kept = {}
    for r in rows:
        key = (r["model"], r["task"], r["rep"], r["arm"])
        if first:
            if r["state"] in ("kept", "thrown"): kept.setdefault(key, r)
        elif r["state"] == "kept": kept[key] = r
    return kept
