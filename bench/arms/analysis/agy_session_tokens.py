"""What an episode answered by an Antigravity subagent session cost, from the token counts in its transcript.jsonl.

Mirrors analysis/session_tokens.py for Antigravity subagent transcripts (PLANNER_RESPONSE / GENERIC rows), returning
the identical measurement dictionary schema so stage3_rows.py, stage4_thrown.py, judge_apply.py, and all study
aggregation scripts operate identically across Claude Code and Antigravity stand-in sessions.
"""
import json, os, re, statistics

HERE = os.path.dirname(os.path.abspath(__file__))
PRICES = {k: v["usd"] for k, v in json.load(open(os.path.join(HERE, "..", "models.json")))["models"].items()}
HEAD = re.compile(r"^node \S*session-relay\.mts (ready|turn|brief) (\S+)(?: (\d+))?(?: (\d+))?(?: (?:<<'?(\w+)'?|(\S+)))?$")
MORE = re.compile(r"^node \S*session-relay\.mts more (\S+) (\d+) (\d+) (\d+)$")
MODEL_EFFORT = re.compile(r"^(.+)-(low|medium|high|xhigh)$")

OVER_TOKENS = 8
DEFAULT_AROUND = 32
PREAMBLE = {
    "claude-haiku-5-5": 312,
    "claude-sonnet-5-5": 312,
    "claude-opus-5-5": 312,
    "gemini-4-hydrogen": 312,
    "gemini-4-neon": 312,
    "gemini-4-carbon": 312,
}
PRINTED = 7
MORE_LINE = 6
PART_LINES = 16
READY_JOINED = 22


def is_agy_transcript(path):
    try:
        with open(path, encoding="utf-8") as f:
            for line in f:
                if line.startswith("{"):
                    return "step_index" in json.loads(line)
    except Exception:
        return False
    return False


def unwrap_arg(v):
    if isinstance(v, str) and len(v) >= 2 and v[0] == '"' and v[-1] == '"':
        try:
            return json.loads(v)
        except Exception:
            return v
    return v


def relay_call(command):
    lines = command.strip().split("\n")
    more = MORE.match(command.strip())
    if more:
        return {
            "kind": "more",
            "dir": more.group(1),
            "episode": int(more.group(2)),
            "turn": int(more.group(3)),
            "part": int(more.group(4)),
            "inline": False,
            "file": None,
            "body": "",
            "wrap_chars": len(command.strip()),
        }
    m = HEAD.match(lines[0].strip())
    if not m:
        return None
    kind, folder, episode, turn, word, path = m.groups()
    if word:
        if len(lines) < 2 or lines[-1].strip() != word:
            return None
        body = "\n".join(lines[1:-1])
        wrap_chars = len(lines[0]) + 1 + len(lines[-1])
    elif len(lines) != 1:
        return None
    else:
        body = ""
        wrap_chars = len(lines[0])
    return {
        "kind": kind,
        "dir": folder,
        "episode": episode and int(episode),
        "turn": turn and int(turn),
        "inline": bool(word),
        "file": path,
        "body": body,
        "wrap_chars": wrap_chars,
    }


def parse_generic_output(raw):
    truncated = "The tool's output was truncated due to being too long." in (raw or "")
    marker = "\nCommand output:\n"
    if raw and marker in raw:
        text = raw.split(marker, 1)[1].replace("\r\n", "\n")
    else:
        text = ""
    return text, truncated


def parse_model_effort(raw_model):
    if not raw_model:
        return None, None
    m = MODEL_EFFORT.match(raw_model)
    if m:
        return m.group(1), m.group(2)
    return raw_model, None


def read(path):
    rows = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            if line.startswith("{"):
                rows.append(json.loads(line))
    calls, results, truncated_ids = [], {}, set()
    i = 0
    while i < len(rows):
        row = rows[i]
        if row.get("type") != "PLANNER_RESPONSE":
            i += 1
            continue
        model_name, effort = parse_model_effort(row.get("model"))
        prompt = (
            int(row.get("input_tokens") or 0)
            + int(row.get("cache_read_tokens") or 0)
            + int(row.get("cache_creation_tokens") or 0)
        )
        out = int(row.get("output_tokens") or 0)
        tcs = row.get("tool_calls") or []
        uses = []
        for idx, tc in enumerate(tcs):
            uid = f"s{row.get('step_index')}_{idx}"
            raw_args = tc.get("args") or {}
            args = {k: unwrap_arg(v) for k, v in raw_args.items()}
            uses.append({"id": uid, "name": tc.get("name", ""), "input": args})
        # Pair subsequent GENERIC rows (one per tool call, in order) up to the next PLANNER_RESPONSE.
        j = i + 1
        g_idx = 0
        while j < len(rows) and rows[j].get("type") != "PLANNER_RESPONSE":
            if rows[j].get("type") == "GENERIC" and g_idx < len(uses):
                uid = uses[g_idx]["id"]
                txt, trunc = parse_generic_output(rows[j].get("content") or "")
                results[uid] = txt
                if trunc:
                    truncated_ids.add(uid)
                g_idx += 1
            j += 1
        calls.append({
            "prompt": prompt,
            "out": out,
            "uses": uses,
            "model": model_name,
            "effort": effort,
            "extra": 0,
            "at": row.get("created_at"),
        })
        i = j
    return calls, results, truncated_ids


def wrapper_tokens(wrap_chars, summary_str):
    return round(wrap_chars / 3.8) + round(len(summary_str or "") / 4.2) + 12


def measure(path, around=None, around_two=None, command=None, inline=None, write=None, ready=None):
    calls, results, truncated_ids = read(path)
    outside, after, relay_dir, episode = [], [], None, None
    ended = max(
        (n for n, c in enumerate(calls) for u in c["uses"] if results.get(u["id"], "").startswith("OVER")),
        default=len(calls),
    )
    for n, c in enumerate(calls):
        c["relay"], c["wrote"], c["inline"], c["wrap_tok"], c["ans_chars"] = [], 0, 0, 0, 0
        for u in c["uses"]:
            arg = u.get("input") or {}
            name = u["name"]
            r = relay_call(str(arg.get("CommandLine", ""))) if name == "run_command" else None
            if r:
                relay_dir = relay_dir or os.path.realpath(r["dir"])
                if r["kind"] == "turn":
                    episode = episode or r["episode"]
                c["relay"].append((r, results.get(u["id"], ""), u["id"] in truncated_ids))
                if r["inline"]:
                    c["inline"] += 1
                    c["wrap_tok"] += wrapper_tokens(r["wrap_chars"], str(arg.get("toolSummary", "")))
                    c["ans_chars"] += len(r["body"])
                elif r["file"]:
                    c["wrap_tok"] += wrapper_tokens(r["wrap_chars"], str(arg.get("toolSummary", "")))
            elif (
                name in ("write_file", "edit_file")
                and relay_dir
                and re.fullmatch(r"e\d+-\d+\.txt", os.path.basename(str(arg.get("Path", ""))))
                and os.path.realpath(os.path.dirname(str(arg.get("Path", "")))) == relay_dir
            ):
                c["wrote"] += 1
                body = str(arg.get("Content", arg.get("Replacement", "")))
                c["ans_chars"] += len(body)
                c["wrap_tok"] += round(len(str(arg.get("Path", ""))) / 3.8) + 14
            elif name == "finish":
                pass
            else:
                (after if n > ended else outside).append(f"{name}: {json.dumps(arg)[:140]}")

    grow = [calls[n + 1]["prompt"] - c["prompt"] if n + 1 < len(calls) else None for n, c in enumerate(calls)]
    own = {"around": None, "around_two": None, "command": None, "inline": None, "ready": None}
    lone = [
        grow[n] - c["out"]
        for n, c in enumerate(calls)
        if grow[n] is not None and len(c["uses"]) == 1 and len(c["relay"]) == 1 and c["relay"][0][0]["kind"] == "ready"
    ]
    if lone:
        own["ready"] = lone[0]
    for n, c in enumerate(calls):
        if (
            grow[n] is not None
            and len(c["relay"]) == 1
            and c["relay"][0][1].startswith("OVER")
            and len(c["uses"]) == 1 + c["wrote"]
            and c["wrote"] <= 1
        ):
            own["around_two" if c["wrote"] else "around"] = grow[n] - c["out"] - OVER_TOKENS

    ready = own["ready"] if own["ready"] is not None else ready
    around = own["around"] if own["around"] is not None else (around if around is not None else DEFAULT_AROUND)
    around_two = own["around_two"] if own["around_two"] is not None else (around_two if around_two is not None else around)

    turns, flags, seen = [], [], set()
    current = None
    ready_at = next((n for n, c in enumerate(calls) if c["relay"] and c["relay"][0][0]["kind"] == "ready"), None)
    for n, c in enumerate(calls):
        if current is not None:
            has_answer_call = bool(c["wrote"] or c["inline"] or (c["relay"] and c["relay"][0][0]["file"]))
            if has_answer_call and current["writes"]:
                current["out"] = current["think"] = 0
            if has_answer_call:
                net_out = max(1, c["out"] - c["wrap_tok"])
                ans_est = max(1, round(c["ans_chars"] / 4.2)) if c["ans_chars"] else 1
                think_est = max(0, net_out - ans_est)
                current["think"] += think_est
                current["out"] += net_out - think_est
                current["writes"] += 1
            else:
                # Non-answer intermediate call (e.g. `more` reading part 2..m, or syntax retry without new inline)
                has_more = any(r["kind"] == "more" for r, _, _ in c["relay"])
                if not has_more:
                    # e.g. WAITING poll: do not bill relay polling to answer output
                    pass
        for r, text, trunc in c["relay"]:
            part = re.match(r"PART (\d+) of (\d+) of request (\d+)\n", text)
            if part and current is not None and current["request"] == int(part.group(3)) and int(part.group(1)) == current["parts"] + 1:
                if trunc:
                    current["cut"] = True
                if grow[n] is None or len(c["uses"]) != 1:
                    flags.append(f"request {part.group(3)}: part {part.group(1)} cannot be counted")
                    continue
                current["new"] += grow[n] - c["out"] - (around or 0) - PART_LINES
                current["parts"] += 1
                continue
            got = re.match(r"REQUEST (\d+)\n", text)
            if not got and not text.startswith("OVER"):
                continue
            if got and int(got.group(1)) in seen:
                continue
            if current is not None:
                current["out"] += current["think"]
                turns.append(current)
                current = None
            if got:
                req_num = int(got.group(1))
                seen.add(req_num)
                if grow[n] is None:
                    flags.append("the transcript ends before the answer to a request")
                    continue
                joined = 0
                if len(c["uses"]) == 2 and len(c["relay"]) == 2 and c["relay"][0][0]["kind"] == "ready" and ready is not None:
                    joined = ready + READY_JOINED
                    flags.append(f"request {req_num} came with the ready call: {int(ready)} tokens taken off")
                elif len(c["uses"]) != 1 + c["wrote"] or c["wrote"] > 1:
                    flags.append(f"request {req_num} came back with another call's result")
                k = around_two if c["wrote"] else around
                if k is None:
                    flags.append(f"request {req_num}: the constant around its result is unknown")
                more = re.search(r"\nMORE 2 of (\d+)\s*$", text[-40:])
                current = {
                    "request": req_num,
                    "new": max(1, grow[n] - c["out"] - (k or 0) - joined - (MORE_LINE if more else 0)),
                    "out": 0,
                    "think": 0,
                    "writes": 0,
                    "parts": 1,
                    "of": int(more.group(1)) if more else 1,
                    "cut": bool(trunc),
                }

    if current is not None:
        flags.append("the last request was never answered")
    if ready_at is None:
        flags.append("no ready call: the first request holds what the harness adds to a new session")
    for t in turns:
        if t["writes"] > 1:
            flags.append(f"request {t['request']} took {t['writes']} tries")
        if t["parts"] != t["of"]:
            flags.append(f"request {t['request']}: {t['parts']} of {t['of']} parts were counted")
        if t.get("cut"):
            flags.append(f"request {t['request']}: Antigravity showed 4 KB of it and filed the rest")

    model = calls[0]["model"] if calls else None
    effort = calls[0]["effort"] if calls else None
    for n, t in enumerate(turns):
        if n:
            t["new"] = max(1, t["new"] - PRINTED)
        elif model in PREAMBLE:
            t["new"] += PREAMBLE[model]
        else:
            flags.append(f"what the API adds to {model}'s first request is not measured yet")

    p = PRICES.get(model)
    cost = context = 0.0
    per_turn = []
    wrote = 0
    for t in turns:
        per_turn.append([0, int(context), int(t["new"] + wrote), int(t["out"])])
        if p:
            cost += (context * p["read"] + (t["new"] + wrote) * p["write"] + t["out"] * p["out"]) / 1e6
        context += t["new"] + wrote
        wrote = t["out"]

    return {
        "transcript": os.path.basename(path),
        "relay": relay_dir,
        "episode": episode,
        "model": model,
        "effort": effort,
        "calls": len(calls),
        "turns": len(turns),
        "perTurn": per_turn,
        "results": [int(t["new"]) for t in turns],
        "thinking": sum(t["think"] for t in turns),
        "constants": own,
        "costUsd": round(cost, 6),
        "sessionTokens": sum(c["prompt"] + c["out"] for c in calls),
        "started": calls[0]["at"] if calls else None,
        "ended": calls[-1]["at"] if calls else None,
        "flags": flags,
        "outside": outside,
        "afterTheEnd": after,
    }


def measure_all(paths):
    first = [measure(p) for p in paths]
    med = {
        k: (statistics.median(v) if (v := [r["constants"][k] for r in first if r["constants"][k] is not None]) else None)
        for k in ("around", "around_two", "command", "inline", "ready")
    }
    med["write"] = None
    return [measure(p, med["around"], med["around_two"], med["command"], med["inline"], med["write"], med["ready"]) for p in paths], med
