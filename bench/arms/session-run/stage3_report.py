"""Stage 3's results, from the runners' records and the sessions that answered them: a report in plain text and,
with --json, the numbers the plan page's charts and the written reports are drawn from.

    python stage3_report.py <bench/arms> <root> <transcripts folder> [--json out.json] [--plan args.json ...] [--before <time>]

Rows and their states are stage3_rows.py's. An episode's cost is what the API would bill for the token counts in
its session's transcript (analysis/session_tokens.py), in US dollars at list prices. The plan is the first start's
arguments (<root>/args-p1.json, from stage3_args.py): each lane's segments and the effort of each episode.

Per benchmark and model:
  episodes     planned, kept, waiting to be run again (thrown, lost), waiting for a grade and not yet run, by
               segment, client and effort
  clients      per effort level and over all runs, on kept runs: successes, cost per successful run (the client's
               cost over its runs divided by its successes), cost per run, tokens by kind, turns, the servers'
               calls, and the time measures that do not depend on the speed of the day (analysis/time_metrics.py)
  comparisons  flong-next against raw as PROTOCOL.md states it: the task is the unit, a task's runs are averaged
               first, the clients are a pair on the task, and intervals come from 10,000 bootstrap draws of whole
               tasks. A run counts where both clients have it kept, so a run in progress compares like with like.
               Each client's medium run against native tools is a reference, in no test. Every flong-next against
               raw contrast is given again with each episode's first run in place of its rerun (first_runs).
  by service, and per task

A ratio is the first client over the second: below 1, flong (or the client named first) is cheaper. "No meaningful
difference" is said only where the 90% interval of the cost per successful run lies inside 0.97 to 1.03.

--before <time> (as a record's "at", such as 2026-12-10T21:00:00Z) reports on the records written before that time
alone: a first pass without the passes after it.

It reads a run in progress: the records and the transcripts are read up to their last whole line, and the report
says it is partial and how many episodes it rests on.
"""
import collections, glob, json, os, random, re, statistics as st, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
SEED, DRAWS = 7, 10_000
LEVELS = ("low", "medium", "high")
LETTER = {"l": "low", "m": "medium", "h": "high"}
MODEL = {"haiku": "claude-haiku-5-5", "sonnet": "claude-sonnet-5-5", "opus": "claude-opus-5-5"}
NAME = {"raw": "code mode", "flong-next": "flong", "tools": "native tools"}
# Seconds a turn and output tokens a second through the API, fitted to pilot 11's records in
# analysis/time_metrics.py. Reference seconds are an episode's turns and output tokens at those speeds.
SPEED = {"claude-haiku-5-5": (1.88, 283), "claude-sonnet-5-5": (1.70, 214), "claude-opus-5-5": (2.39, 152)}
COLS = ("cost", "pass", "turns", "out", "ref", "failedTurns", "toolTurns")
MAIN = ("cost_per_success_ratio", "cost_per_run_ratio", "success_rate_diff")
TIME = ("turns_ratio", "output_tokens_ratio", "reference_seconds_ratio", "failed_turn_share_diff")
safe = lambda s: re.sub(r"[^\w.-]", "_", s)
service_of = lambda task: task.split("/")[0] if "/" in task else ""


def snapshot(root, transcripts, into):
    """The run as it stands, to read while it is written: each records file and each transcript still being written
    up to its last whole line, and links to everything else."""
    for runs in glob.glob(f"{root}/*/out-*/*/runs.jsonl"):
        to = os.path.join(into, "root", os.path.relpath(runs, root)); os.makedirs(os.path.dirname(to), exist_ok=True)
        data = open(runs, "rb").read()
        open(to, "wb").write(data[: data.rfind(b"\n") + 1])
    for relay in glob.glob(f"{root}/*/relay-*"):
        to = os.path.join(into, "root", os.path.relpath(relay, root)); os.makedirs(os.path.dirname(to), exist_ok=True)
        os.symlink(os.path.realpath(relay), to)
    os.makedirs(os.path.join(into, "root"), exist_ok=True); os.makedirs(os.path.join(into, "transcripts"))
    for path in glob.glob(f"{transcripts}/*.jsonl"):
        to = os.path.join(into, "transcripts", os.path.basename(path))
        data = open(path, "rb").read() if time.time() - os.path.getmtime(path) < 600 else None
        if data is None: os.symlink(os.path.realpath(path), to)
        else: open(to, "wb").write(data[: data.rfind(b"\n") + 1])
    return os.path.join(into, "root"), os.path.join(into, "transcripts")


def traced(path, turns):
    """From the runner's own transcript of an episode: the model's tool calls, and the tool turn of its first
    program that ran without an error. Nothing when the file is not this record's (its episode is being run again)."""
    try: ms = json.load(open(path))["messages"]
    except (OSError, ValueError, KeyError): return {}
    if sum(m["role"] == "assistant" for m in ms) != turns: return {}
    calls = tool_turns = 0; first = None; names = {}
    for i, m in enumerate(ms):
        if m["role"] != "assistant" or isinstance(m["content"], str): continue
        uses = [b for b in m["content"] if b.get("type") == "tool_use"]
        if not uses: continue
        tool_turns += 1; calls += len(uses); names.update({b["id"]: b["name"] for b in uses})
        after = ms[i + 1]["content"] if i + 1 < len(ms) and isinstance(ms[i + 1]["content"], list) else []
        if first is None and any(b.get("type") == "tool_result" and names.get(b["tool_use_id"]) == "execute" and not b.get("is_error") for b in after): first = tool_turns
    return {"modelCalls": calls, "firstOk": first}


def load(arms, root, transcripts):
    """stage3_rows.py's rows, each with its benchmark and, where it has a session, the session's tokens by kind and
    the record's time measures."""
    sys.path.insert(0, os.path.join(arms, "analysis"))
    import session_tokens, stage3_rows
    measure_all, done = session_tokens.measure_all, {}
    # stage3_rows.py measures every transcript and keeps the cost alone: its measurement is kept here for the tokens.
    session_tokens.measure_all = lambda paths: done[tuple(paths)] if tuple(paths) in done else done.setdefault(tuple(paths), measure_all(paths))
    with tempfile.TemporaryDirectory(prefix="stage3-report-") as tmp:
        still, sessions = snapshot(root, transcripts, tmp)
        rows = stage3_rows.episodes(arms, still, sessions)
        measured = [m for ms, _ in done.values() for m in ms]
        records = {}
        for runs in glob.glob(f"{still}/*/out-*/*/runs.jsonl"):
            out = os.path.dirname(os.path.dirname(runs))
            for line in open(runs):
                r = json.loads(line)
                records[os.path.basename(os.path.dirname(out)), os.path.basename(out)[4:], r["model"], r["task"], r["rep"], r["arm"], r["at"]] = (os.path.basename(os.path.dirname(runs)), r)
    session_tokens.measure_all = measure_all
    by = collections.defaultdict(list)
    for m in measured:
        if m["relay"] and m["turns"]: by[os.path.realpath(m["relay"]), m["episode"]].append(m)
    for row in rows:
        bench, r = records[row["lane"], row["segment"], row["model"], row["task"], row["rep"], row["arm"], row["at"]]
        row.update(bench=bench, service=service_of(row["task"]), toolTurns=r.get("toolTurns"), programs=r.get("programs"), programErrors=r.get("programErrors"), stop=r.get("stop"),
                   graded=not (isinstance(r.get("grade"), dict) and r["grade"].get("pending")))
        if row["state"] not in ("kept", "thrown"): continue
        per_turn = by[row["relay"], row["episode"]][0]["perTurn"]
        speed = SPEED.get(row["model"])
        row.update(read=sum(t[1] for t in per_turn), write=sum(t[2] for t in per_turn), promptTokens=sum(t[1] + t[2] for t in per_turn),
                   ref=speed[0] * row["turns"] + row["out"] / speed[1] if speed else None,
                   **traced(f"{root}/{row['lane']}/out-{row['segment']}/{bench}/transcripts/{safe(row['model'])}__{safe(row['task'])}__{row['rep']}__{row['arm']}.json", row["turns"]))
        if row["arm"] == "tools": row.pop("firstOk", None)
        # An answer the judge has not graded yet is no failure: its episode has no result until it is.
        if row["state"] == "kept" and not row["graded"]: row["state"] = "ungraded"
    return rows, len(measured)


def planned(root, files):
    """{(benchmark, model, segment, client, effort): episodes} from the arguments of the starts that planned them."""
    plan = collections.Counter()
    benches = {os.path.basename(os.path.dirname(p)) for p in glob.glob(f"{root}/*/out-*/*/runs.jsonl")}
    for f in files:
        args = json.load(open(f)); model = MODEL.get(args.get("model"), args.get("model"))
        for lane in args["lanes"]:
            for s in lane.get("segments") or [lane]:
                if not isinstance(s["episodes"], str): sys.exit(f"{f}: lane {lane['name']} gives a number of episodes, not each one's effort")
                segment = os.path.basename(s["dir"]).split("-", 2)[2]
                there = [os.path.basename(p) for p in glob.glob(f"{root}/{lane['name']}/out-{segment}/*") if os.path.isdir(p)]
                bench = there[0] if len(there) == 1 else next(iter(benches)) if len(benches) == 1 else "unknown"
                clients = ("tools",) if segment == "tools" else ("raw", "flong-next")
                for effort, n in collections.Counter(LETTER[c] for c in s["episodes"]).items():
                    if n % len(clients): sys.exit(f"{f}: {lane['name']} {segment} plans {n} episodes at {effort} effort for {len(clients)} clients")
                    for arm in clients: plan[bench, model, segment, arm, effort] += n // len(clients)
    return plan


def summary(v):
    """One client's kept runs at one level."""
    n = len(v)
    if not n: return {"runs": 0, "successes": 0, "success_rate": None, "cost_per_success": None, "cost_per_run": None, "tokens_per_run": None, "turns_per_run": None, "calls_per_run": None, "time": None, "session": None}
    mean = lambda k: sum(r[k] or 0 for r in v) / n
    some = lambda k: st.mean(x) if (x := [r[k] for r in v if r.get(k) is not None]) else None
    wins = sum(r["pass"] for r in v); cost = sum(r["cost"] for r in v); tool_turns = sum(r["toolTurns"] or 0 for r in v)
    return {"runs": n, "successes": wins, "success_rate": wins / n, "cost_per_success": cost / wins if wins else None, "cost_per_run": cost / n,
            "tokens_per_run": {"input": 0.0, "cache_read": mean("read"), "cache_write": mean("write"), "output": mean("out")},
            "turns_per_run": mean("turns"), "calls_per_run": mean("toolCalls"),
            "time": {"tool_turns": mean("toolTurns"), "failed_turns": mean("failedTurns"), "failed_turn_share": sum(r["failedTurns"] or 0 for r in v) / tool_turns if tool_turns else None,
                     "model_calls": some("modelCalls"), "server_calls": mean("toolCalls"), "programs": mean("programs"), "program_errors": mean("programErrors"),
                     "first_working_program_turn": some("firstOk"), "runs_with_no_working_program": sum(1 for r in v if "firstOk" in r and r["firstOk"] is None),
                     "output_tokens": mean("out"), "prompt_tokens": mean("promptTokens"), "reference_seconds": some("ref")},
            "session": {"tokens_per_run": mean("sessionTokens"), "thinking_tokens_per_run": mean("thinking"), "seconds_median": st.median(r["seconds"] for r in v)}}


def clients(results, plan_levels):
    out = {}
    for arm in ("raw", "flong-next", "tools"):
        v = [r for (_, _, _, a), r in results.items() if a == arm]
        levels = [l for l in LEVELS if l in plan_levels.get(arm, ()) or any(r["effort"] == l for r in v)]
        if levels: out[arm] = {**{l: summary([r for r in v if r["effort"] == l]) for l in levels}, "all": summary(v)}
    return out


def stats(a, b, n):
    return {"cost_per_success_ratio": (a[0] / a[1]) / (b[0] / b[1]) if a[1] and b[1] and b[0] else None,
            "cost_per_run_ratio": a[0] / b[0] if b[0] else None,
            "success_rate_diff": (a[1] - b[1]) / n,
            "turns_ratio": a[2] / b[2] if b[2] else None,
            "output_tokens_ratio": a[3] / b[3] if b[3] else None,
            "reference_seconds_ratio": a[4] / b[4] if a[4] and b[4] else None,
            "failed_turn_share_diff": a[5] / a[6] - b[5] / b[6] if a[6] and b[6] else None}


def contrast(sides):
    """{task: (the first client's runs, the second's)} -> every statistic's value and intervals. A task's runs are
    averaged, the tasks summed, and the bootstrap draws whole tasks."""
    tasks = sorted(sides); n = len(tasks)
    mean = lambda v, k: sum(r[k] or 0 for r in v) / len(v)
    a = [[mean(sides[t][0], k) for t in tasks] for k in COLS]; b = [[mean(sides[t][1], k) for t in tasks] for k in COLS]
    point = stats([sum(c) for c in a], [sum(c) for c in b], n) if n else {}
    draws = collections.defaultdict(list)
    if n >= 3:
        rng = random.Random(SEED); every = range(n)
        for _ in range(DRAWS):
            pick = rng.choices(every, k=n)
            for k, x in stats([sum(map(c.__getitem__, pick)) for c in a], [sum(map(c.__getitem__, pick)) for c in b], n).items():
                if x is not None: draws[k].append(x)
    out = {}
    for k in MAIN + TIME:
        xs = sorted(draws[k]); m = len(xs); null = 0.0 if k.endswith("diff") else 1.0
        ok = point.get(k) is not None and m >= DRAWS / 2
        out[k] = {"point": point.get(k), "lo95": xs[int(.025 * m)] if ok else None, "hi95": xs[int(.975 * m) - 1] if ok else None, "lo90": xs[int(.05 * m)] if ok else None, "hi90": xs[int(.95 * m) - 1] if ok else None,
                  "p": min(1.0, 2 * min(sum(x >= null for x in xs), sum(x <= null for x in xs)) / m) if ok else None, "draws_used": m}
    return out


def same_runs(results, a, b, level):
    """The runs both clients have, by task: a run of a task is one effort level for both."""
    sides = collections.defaultdict(lambda: ([], [])); alone = 0
    for (model, task, rep, arm), r in results.items():
        if arm not in (a, b) or level not in ("all", r["effort"]): continue
        other = results.get((model, task, rep, b if arm == a else a))
        if other is None: alone += 1
        elif arm == a: sides[task][0].append(r); sides[task][1].append(other)
    return dict(sides), alone


def same_tasks(results, a, b, level):
    """Each client's runs at one level, by task: native tools runs a task once, at medium."""
    sides = collections.defaultdict(lambda: ([], []))
    for (_, task, _, arm), r in results.items():
        if arm in (a, b) and r["effort"] == level: sides[task][arm == b].append(r)
    return {t: s for t, s in sides.items() if s[0] and s[1]}, sum(len(s[0]) + len(s[1]) for s in sides.values() if not (s[0] and s[1]))


def verdict(n, s, a, b, partial):
    if n < 3: text = "too few tasks to compare"
    elif s["point"] is None or s["lo95"] is None: text = "no estimate: a client has no successful run in the tasks compared, or in half the draws"
    elif s["lo90"] >= 0.97 and s["hi90"] <= 1.03: text = "no meaningful difference: the 90% interval lies inside 0.97 to 1.03"
    elif s["hi95"] < 1: text = f"{NAME[a]} costs less per successful run than {NAME[b]}: the 95% interval lies below 1"
    elif s["lo95"] > 1: text = f"{NAME[a]} costs more per successful run than {NAME[b]}: the 95% interval lies above 1"
    else: text = "not settled: the 95% interval holds 1, and the 90% interval reaches past 0.97 to 1.03"
    return ("partial: " if partial else "") + text


def compare(kept, first, a, b, levels, pair, partial):
    out = {}
    runs = lambda sides: {t: [[id(r) for r in side] for side in s] for t, s in sides.items()}
    for level in levels:
        sides, alone = pair(kept, a, b, level)
        s = contrast(sides)
        early, _ = pair(first, a, b, level)
        e = s if runs(early) == runs(sides) else contrast(early)
        out[level] = {"tasks": len(sides), "runs": sum(len(x[0]) for x in sides.values()), "runs_left_out": alone, **{k: s[k] for k in MAIN}, "time": {k: s[k] for k in TIME},
                      "verdict": verdict(len(sides), s["cost_per_success_ratio"], a, b, partial), "first_runs": {"tasks": len(early), **{k: e[k] for k in MAIN}}}
    return out


def comparisons(kept, first, partial):
    return {"flong-next_vs_raw": compare(kept, first, "flong-next", "raw", ("all",) + LEVELS, same_runs, partial),
            "flong-next_vs_tools": compare(kept, first, "flong-next", "tools", ("medium",), same_tasks, partial),
            "raw_vs_tools": compare(kept, first, "raw", "tools", ("medium",), same_tasks, partial)}


def cell(rows, plan, results):
    """One benchmark and model."""
    kept, first = results(rows), {k: r for k, r in results(rows, first=True).items() if r["graded"]}
    last = {}
    for r in rows: last[r["model"], r["task"], r["rep"], r["arm"]] = r
    state = {k: "kept" if k in kept else r["state"] for k, r in last.items()}
    where = collections.Counter((kept.get(k, r)["segment"], k[3], kept.get(k, r)["effort"], state[k]) for k, r in last.items())
    groups = sorted({k[:3] for k in where} | set(plan), key=lambda g: (g[0], g[1], LEVELS.index(g[2]) if g[2] in LEVELS else 9))
    by = []
    for segment, arm, effort in groups:
        n = {s: where[segment, arm, effort, s] for s in ("kept", "thrown", "lost", "ungraded")}
        want = plan.get((segment, arm, effort), sum(n.values()) + where[segment, arm, effort, "error"]) if plan else None
        by.append({"segment": segment, "arm": arm, "effort": effort, "planned": want, **n, "pending": max(0, want - sum(n.values())) if want is not None else None})
    total = lambda k: sum(g[k] for g in by)
    records = collections.Counter(r["state"] for r in rows)
    episodes = {"planned": total("planned") if plan else len(last), "kept": total("kept"), "thrown": total("thrown"), "lost": total("lost"), "pending": total("pending") if plan else 0,
                "ungraded": total("ungraded"), "by": by, "records": {s: records[s] for s in ("kept", "thrown", "lost", "error", "ungraded")},
                "records_thrown_by_client": dict(collections.Counter(r["arm"] for r in rows if r["state"] == "thrown"))}
    complete = bool(plan) and all(g["kept"] == g["planned"] for g in by)
    plan_levels = collections.defaultdict(set)
    for (_, arm, effort) in plan: plan_levels[arm].add(effort)
    services = sorted({r["service"] for r in rows} - {""})
    within = lambda res, s: {k: r for k, r in res.items() if r["service"] == s}
    tasks = sorted({k[1] for k in kept})
    per_task = [{"task": t, "service": service_of(t),
                 "arms": {arm: {"runs": len(v), "successes": sum(r["pass"] for r in v), "cost_per_run": sum(r["cost"] for r in v) / len(v)}
                          for arm in ("raw", "flong-next", "tools") if (v := [r for k, r in kept.items() if k[1] == t and k[3] == arm])}} for t in tasks]
    return {"tasks": len(tasks), "tasks_planned": sum(n for (_, arm, _), n in plan.items() if arm == "tools") or None, "complete": complete, "episodes": episodes,
            "arms": clients(kept, plan_levels), "comparisons": comparisons(kept, first, not complete),
            "by_service": {s: {"tasks": len({k[1] for k in within(kept, s)}), "arms": clients(within(kept, s), plan_levels), "comparisons": comparisons(within(kept, s), within(first, s), not complete)} for s in services},
            "per_task": per_task,
            "builds": {"harness": sorted({str(r["harness"]) for r in kept.values()}), "flong": sorted({r["flong"] for r in kept.values() if r["arm"] == "flong-next"}), "prompt": sorted({str(r["prompt"]) for r in kept.values()})}}


def holm(cells):
    """Across the models of one benchmark, on the primary comparison's p."""
    ps = sorted((c["comparisons"]["flong-next_vs_raw"]["all"]["cost_per_success_ratio"]["p"], m) for m, c in cells.items() if c["comparisons"]["flong-next_vs_raw"].get("all", {}).get("cost_per_success_ratio", {}).get("p") is not None)
    worst = 0.0
    for i, (p, m) in enumerate(ps):
        worst = max(worst, min(1.0, (len(ps) - i) * p))
        cells[m]["comparisons"]["flong-next_vs_raw"]["all"]["cost_per_success_ratio"]["holm_p"] = worst


def build(arms, root, transcripts, plans, before=None):
    from stage3_rows import results
    rows, sessions = load(arms, root, transcripts)
    if before: rows = [r for r in rows if r["at"] < before]
    plan = planned(root, plans)
    benches = {}
    for bench in sorted({r["bench"] for r in rows} | {k[0] for k in plan}):
        cells = {}
        for model in sorted({r["model"] for r in rows if r["bench"] == bench} | {k[1] for k in plan if k[0] == bench}):
            cells[model] = cell([r for r in rows if r["bench"] == bench and r["model"] == model], {k[2:]: n for k, n in plan.items() if k[:2] == (bench, model)}, results)
        holm(cells)
        benches[bench] = {"models": cells}
    every = [c for b in benches.values() for c in b["models"].values()]
    complete = bool(every) and all(c["complete"] for c in every)
    return {"stage": "3", "root": os.path.realpath(root), "complete": complete, "partial": not complete, "seed": SEED, "draws": DRAWS,
            "harness": sorted({h for c in every for h in c["builds"]["harness"]}), "plan": [os.path.realpath(p) for p in plans], "sessions": sessions,
            "episodes_kept": sum(c["episodes"]["kept"] for c in every), "episodes_planned": sum(c["episodes"]["planned"] for c in every), **({"before": before} if before else {}), "benches": benches}


def show(report):
    usd = lambda x: "      -" if x is None else f"{100 * x:7.3f}"
    num = lambda x, f="6.1f": format("-", ">" + f.split(".")[0]) if x is None else format(x, f)
    def interval(s, diff=False):
        if s["point"] is None: return f"{'no estimate':>30}"
        if diff: return f"{100 * s['point']:+6.1f} pt" + (f" [{100 * s['lo95']:+6.1f}, {100 * s['hi95']:+6.1f}]" if s["lo95"] is not None else " [ no interval  ]")
        return f"{s['point']:6.3f} ({100 * (s['point'] - 1):+5.1f}%)" + (f" [{s['lo95']:.3f}, {s['hi95']:.3f}]" if s["lo95"] is not None else " [no interval ]")
    def clients_table(arms_):
        print("     client       effort   runs  pass   rate  cents/success  cents/run   read    written  output  turns  calls  failed-turn share  ref. s  model calls")
        for arm, levels in arms_.items():
            for level, s in levels.items():
                if not s["runs"]: print(f"     {NAME[arm]:12} {level:7} {0:5}     -  (no kept run yet)"); continue
                t, k = s["time"], s["tokens_per_run"]
                print(f"     {NAME[arm]:12} {level:7} {s['runs']:5} {s['successes']:5} {s['success_rate']:6.1%}        {usd(s['cost_per_success'])}    {usd(s['cost_per_run'])} {k['cache_read']:8.0f} {k['cache_write']:8.0f} {k['output']:7.0f} "
                      f"{s['turns_per_run']:6.1f} {s['calls_per_run']:6.1f}             {num(None if t['failed_turn_share'] is None else 100 * t['failed_turn_share'], '5.1f')}%  {num(t['reference_seconds'])}       {num(t['model_calls'])}")
    def comparison_table(cs):
        for name, levels in cs.items():
            a, b = name.split("_vs_")
            print(f"     {NAME[a]} against {NAME[b]}" + ("" if b == "raw" else " (a reference, in no test)"))
            for level, c in levels.items():
                print(f"       {level:7} {c['tasks']:3} tasks {c['runs']:4} runs | per success {interval(c['cost_per_success_ratio'])} | per run {interval(c['cost_per_run_ratio'])} | success {interval(c['success_rate_diff'], True)}")
                print(f"               {c['verdict']}" + (f"; {c['runs_left_out']} runs without their pair left out" if c["runs_left_out"] else ""))
                f = c["first_runs"]
                if any(f[k] != c[k] for k in MAIN): print(f"               first runs in place of reruns, {f['tasks']} tasks: per success {interval(f['cost_per_success_ratio'])} | per run {interval(f['cost_per_run_ratio'])}")
            if b == "raw" and "all" in levels:
                t = levels["all"]["time"]; p = levels["all"]["cost_per_success_ratio"]
                print(f"       time, all runs: turns {interval(t['turns_ratio'])} | output tokens {interval(t['output_tokens_ratio'])} | reference seconds {interval(t['reference_seconds_ratio'])} | failed-turn share {interval(t['failed_turn_share_diff'], True)}")
                if p["p"] is not None: print(f"       cost per successful run: bootstrap p {p['p']:.4f}" + (f", Holm-corrected across this benchmark's models {p['holm_p']:.4f}" if "holm_p" in p else ""))
    print(f"stage 3, {report['root']}: " + ("COMPLETE" if report["complete"] else "PARTIAL") + f", {report['episodes_kept']} of {report['episodes_planned']} planned episodes kept; {report['sessions']} session transcripts read" + (f"; records before {report['before']} alone" if report.get("before") else "")
          + ("" if report["plan"] else "; NO PLAN FILE: planned counts are the episodes seen so far"))
    for bench, b in report["benches"].items():
        for model, c in b["models"].items():
            e = c["episodes"]
            print(f"\n== {bench}, {model}: {c['tasks']} tasks with a kept run" + (f" of {c['tasks_planned']}" if c["tasks_planned"] else "") + f"; harness {', '.join(c['builds']['harness'])}; flong {', '.join(c['builds']['flong'])}; prompt {', '.join(c['builds']['prompt'])}")
            print(f"   episodes: planned {e['planned']}, kept {e['kept']}, thrown and waiting {e['thrown']}, lost and waiting {e['lost']}, " + (f"waiting for a grade {e['ungraded']}, " if e["ungraded"] else "") + f"not yet run {e['pending']}"
                  f"   | records so far: kept {e['records']['kept']}, thrown {e['records']['thrown']} {e['records_thrown_by_client'] or ''}, lost {e['records']['lost']}, harness errors {e['records']['error']}")
            for g in e["by"]: print(f"     {g['segment']:8} {NAME.get(g['arm'], g['arm']):12} {str(g['effort']):7} planned {num(g['planned'], '4.0f')}  kept {g['kept']:4}  thrown {g['thrown']:3}  lost {g['lost']:3}  not yet run {num(g['pending'], '4.0f')}")
            print("   clients, kept runs (costs in cents at API list prices; tokens per run; ratios below 1: the first client is cheaper)")
            clients_table(c["arms"])
            print("   comparisons: the task is the unit, a task's runs averaged first, 95% intervals from 10,000 draws of whole tasks")
            comparison_table(c["comparisons"])
            for s, v in c["by_service"].items():
                print(f"   -- {s}: {v['tasks']} tasks")
                clients_table(v["arms"]); comparison_table(v["comparisons"])
            print("   per task: runs, successes and cents per run, by client")
            for t in c["per_task"]:
                print(f"     {t['task'][:58]:58} " + "  ".join(f"{NAME[arm]} {x['successes']}/{x['runs']} {100 * x['cost_per_run']:.3f}" for arm, x in t["arms"].items()))


if __name__ == "__main__":
    argv = sys.argv[1:]; opts = collections.defaultdict(list)
    while any(a.startswith("--") for a in argv):
        i = next(i for i, a in enumerate(argv) if a.startswith("--"))
        if argv[i] not in ("--json", "--plan", "--before") or i + 1 >= len(argv): sys.exit(__doc__)
        opts[argv[i]].append(argv[i + 1]); del argv[i:i + 2]
    if len(argv) != 3: sys.exit(__doc__)
    arms, root, transcripts = argv
    plans = opts["--plan"] or [p for p in [f"{root}/args-p1.json"] if os.path.exists(p)]
    report = build(arms, root, transcripts, plans, (opts["--before"] or [None])[-1])
    show(report)
    for out in opts["--json"]: json.dump(report, open(out, "w"), indent=1)
