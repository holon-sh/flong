"""What an episode answered by a Claude Code session cost, from the token counts the API gave that session.

A session answers through `src/session-relay.mts turn`: for each request of the benchmark it runs one command that
holds its answer (or names a file it wrote the answer to) and prints the next request. Its transcript (the JSON-lines file Claude Code keeps for a
subagent) records, for each call the session made, the tokens the API counted: the prompt it was sent, and its
output with the thinking in it. From those:

  new    the tokens of a request's new content: how much the session's prompt grew when the request was printed
         to it, less what the session itself wrote in that call and less the constant Claude Code puts around a
         result. For an episode's first request, plus what the API adds to a prompt that has tools (PREAMBLE);
         for a later one, less the few tokens of the lines the relay prints around the results (PRINTED).
  out    the tokens of the answer: the output of the calls that wrote it, thinking included, less the tokens of
         the relay command and of the Write call's own wrapping

and the episode is priced as the benchmark's agent would be billed for the same content, one request a turn: every
earlier token read from the cache, the new ones written to it, the output at the output price (models.json).

The constants are measured, not assumed: around a result, from the call that got OVER, whose text is known; of the
relay command, from the calls that held nothing else; of a Write, from the intercept of output on the characters
written over a batch. A session that has no such call takes the batch's median. PREAMBLE and PRINTED come from
pilot 11's bills for the same text: an episode's first request (the same 312 tokens in 12 episodes of 12, and
pilot 11 bills that request alike on Haiku, Sonnet and Opus), and later turns that got the same results back
(4 to 7 tokens over the bill in 10 turns of 10).

It also checks the session did nothing else: any tool call but the relay's commands and its own answer files is
listed, and an episode with one is not usable.

    python analysis/session_tokens.py <subagent transcript.jsonl> [more] [--json out.jsonl]
"""
import json, os, re, statistics, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PRICES = {k: v["usd"] for k, v in json.load(open(os.path.join(HERE, "..", "models.json")))["models"].items()}
HEAD = re.compile(r"^node \S*session-relay\.mts (ready|turn|brief) (\S+)(?: (\d+))?(?: (\d+))?(?: (?:<<'?(\w+)'?|(\S+)))?$")
OVER_TOKENS = 8  # "OVER: episode N has ended"
# Tokens the API adds to a prompt that offers tools, which a session reading the same text does not get.
PREAMBLE = {"claude-haiku-5-5": 312, "claude-sonnet-5-5": 312, "claude-opus-5-5": 312, "gemini-4-hydrogen": 312, "gemini-4-neon": 312, "gemini-4-carbon": 312}
PRINTED = 7  # "REQUEST n" and "[result of call 1]", less what the API itself puts around a result
# A request printed in parts: the lines the relay adds, estimated from their length (a part is thousands of tokens).
MORE_LINE = 6  # "MORE 2 of 3" under part 1
PART_LINES = 16  # "PART 2 of 3 of request 9" above a later part and "MORE 3 of 3" or "END of request 9" under it
READY_JOINED = 22  # what two results in one message take beyond two alone: 12 bridge episodes, all 22 over the bill
MORE = re.compile(r"^node \S*session-relay\.mts more (\S+) (\d+) (\d+) (\d+)$")
HERE_DOC = 8  # the tokens a command with an answer has beyond one without: the request's number and the two ANSWER lines


def relay_call(command):
    """The relay command a Bash call ran, if it ran that and nothing else: its kind, folder, episode, the request it
    answered, and whether the answer came with it (a here-document) or in a file."""
    lines = command.strip().split("\n")
    more = MORE.match(command.strip())
    if more: return {"kind": "more", "dir": more.group(1), "episode": int(more.group(2)), "turn": int(more.group(3)), "part": int(more.group(4)), "inline": False, "file": None}
    m = HEAD.match(lines[0].strip())
    if not m: return None
    kind, folder, episode, turn, word, path = m.groups()
    if word:
        if len(lines) < 2 or lines[-1].strip() != word: return None
    elif len(lines) != 1: return None
    return {"kind": kind, "dir": folder, "episode": episode and int(episode), "turn": turn and int(turn), "inline": bool(word), "file": path}


def text_of(content):
    return content if isinstance(content, str) else "\n".join(b.get("text", "") if isinstance(b, dict) else str(b) for b in content or [])


def read(path):
    """The session's calls in order, each with what it ran and what came back."""
    calls, by_id, results = [], {}, {}
    for line in open(path):
        if not line.startswith("{"): continue
        row = json.loads(line)
        kind = row.get("type")
        if kind == "assistant":
            m = row["message"]; u = m["usage"]
            c = by_id.get(m["id"])
            if c is None:
                c = by_id[m["id"]] = {"prompt": u["input_tokens"] + u.get("cache_read_input_tokens", 0) + u.get("cache_creation_input_tokens", 0), "out": 0, "think": 0,
                                      "uses": [], "model": m.get("model"), "effort": row.get("effort"), "extra": 0, "at": row.get("timestamp")}
                calls.append(c)
            c["out"] = max(c["out"], u["output_tokens"]); c["think"] = max(c["think"], (u.get("output_tokens_details") or {}).get("thinking_tokens", 0))
            for b in m["content"]:
                if b["type"] == "tool_use": c["uses"].append(b)
        elif kind == "user" and isinstance(row["message"]["content"], list):
            for b in row["message"]["content"]:
                if b.get("type") == "tool_result": results[b["tool_use_id"]] = text_of(b.get("content"))
        elif kind == "attachment" and calls:
            a = row.get("attachment") or {}
            # What Claude Code adds to the conversation after a call, beyond the reminder it adds after every one.
            if a.get("type") not in ("total_tokens_reminder", "prompt_snapshot"): calls[-1]["extra"] += len(json.dumps(a))
    return calls, results


def measure(path, around=None, around_two=None, command=None, inline=None, write=None, ready=None):
    """around: the constant around a relay result alone in its call; around_two: when the answer file was written
    in the same call; command: the output tokens of a relay command that names an answer file; inline: of one that
    holds the answer, without the answer; write: of a Write's wrapping. Each defaults to what this session shows."""
    import agy_session_tokens
    if agy_session_tokens.is_agy_transcript(path):
        return agy_session_tokens.measure(path, around, around_two, command, inline, write, ready)
    calls, results = read(path)
    outside, after, relay_dir, episode = [], [], None, None
    # A call after the relay said OVER cannot have touched the episode: it is listed apart.
    ended = max((n for n, c in enumerate(calls) for u in c["uses"] if results.get(u["id"], "").startswith("OVER")), default=len(calls))
    for n, c in enumerate(calls):
        c["relay"], c["wrote"], c["inline"] = [], 0, 0
        for u in c["uses"]:
            arg = u.get("input") or {}
            r = relay_call(arg.get("command", "")) if u["name"] == "Bash" else None
            if r:
                relay_dir = relay_dir or os.path.realpath(r["dir"])
                if r["kind"] == "turn": episode = episode or r["episode"]
                c["relay"].append((r, results.get(u["id"], ""))); c["inline"] += r["inline"]
            elif u["name"] in ("Write", "Edit") and relay_dir and re.fullmatch(r"e\d+-\d+\.txt", os.path.basename(arg.get("file_path", ""))) and os.path.realpath(os.path.dirname(arg["file_path"])) == relay_dir: c["wrote"] += 1
            elif u["name"] in ("SubagentHandback", "StructuredOutput"): pass
            else: (after if n > ended else outside).append(f"{u['name']}: {json.dumps(arg)[:140]}")
    grow = [calls[n + 1]["prompt"] - c["prompt"] if n + 1 < len(calls) else None for n, c in enumerate(calls)]
    own = {"around": None, "around_two": None, "command": None, "inline": None, "ready": None}
    # What a new session's first call takes besides its own result: Claude Code adds it once. A session that sent
    # ready and its first turn in one message has it in its first request, and it is taken off there.
    lone = [grow[n] - c["out"] for n, c in enumerate(calls) if grow[n] is not None and len(c["uses"]) == 1 and len(c["relay"]) == 1 and c["relay"][0][0]["kind"] == "ready"]
    if lone: own["ready"] = lone[0]
    for n, c in enumerate(calls):
        if grow[n] is not None and len(c["relay"]) == 1 and c["relay"][0][1].startswith("OVER") and len(c["uses"]) == 1 + c["wrote"] and c["wrote"] <= 1:
            own["around_two" if c["wrote"] else "around"] = grow[n] - c["out"] - OVER_TOKENS
    ready = own["ready"] if own["ready"] is not None else ready
    alone = [c["out"] - c["think"] for c in calls if len(c["uses"]) == 1 and c["relay"] and c["relay"][0][0]["file"]]
    if alone: own["command"] = statistics.median(alone)
    bare = [c["out"] - c["think"] for c in calls if len(c["uses"]) == 1 and c["relay"] and c["relay"][0][0]["kind"] == "turn" and c["relay"][0][0]["turn"] is None]
    if bare: own["inline"] = statistics.median(bare) + HERE_DOC
    around = own["around"] if own["around"] is not None else around
    around_two = own["around_two"] if own["around_two"] is not None else around_two
    command = own["command"] if own["command"] is not None else command
    inline = own["inline"] if own["inline"] is not None else inline
    turns, flags, seen = [], [], set()
    current = None  # the request being answered
    ready_at = next((n for n, c in enumerate(calls) if c["relay"] and c["relay"][0][0]["kind"] == "ready"), None)
    for n, c in enumerate(calls):
        if current is not None:
            # An answer the relay turned back (a mistake in its form) and the session sent again: the answer is
            # the last one sent, with the thinking from there on. The API's agent has no such second try.
            if (c["wrote"] or c["inline"]) and current["writes"]: current["out"] = current["think"] = 0
            current["think"] += c["think"]
            if c["wrote"] or c["inline"]:
                wrap = (inline if c["inline"] else command if c["relay"] else 0)
                if wrap is None: flags.append("the relay command's tokens are unknown: they are in the answer's count"); wrap = 0
                current["out"] += c["out"] - c["think"] - wrap - (write or 0) * c["wrote"]; current["writes"] += 1
        for r, text in c["relay"]:
            part = re.match(r"PART (\d+) of (\d+) of request (\d+)\n", text)
            if part and current is not None and current["request"] == int(part.group(3)) and int(part.group(1)) == current["parts"] + 1:
                if grow[n] is None or len(c["uses"]) != 1: flags.append(f"request {part.group(3)}: part {part.group(1)} cannot be counted"); continue
                current["new"] += grow[n] - c["out"] - (around or 0) - PART_LINES; current["parts"] += 1
                continue
            got = re.match(r"REQUEST (\d+)\n", text)
            # Over 30,000 characters Claude Code files a command's output and shows the session its first 2 KB.
            filed = None if got else re.match(r"<persisted-output>.*?\nREQUEST (\d+)\n", text, re.S)
            got = got or filed
            if not got and not text.startswith("OVER"): continue  # WAITING, or a mistake in the answer
            if got and int(got.group(1)) in seen: continue  # the same request printed again
            if current is not None: current["out"] += current["think"]; turns.append(current); current = None
            if got:
                seen.add(int(got.group(1)))
                if grow[n] is None: flags.append("the transcript ends before the answer to a request"); continue
                joined = 0
                if len(c["uses"]) == 2 and len(c["relay"]) == 2 and c["relay"][0][0]["kind"] == "ready" and ready is not None:
                    joined = ready + READY_JOINED; flags.append(f"request {got.group(1)} came with the ready call: {int(ready)} tokens taken off")
                elif len(c["uses"]) != 1 + c["wrote"] or c["wrote"] > 1: flags.append(f"request {got.group(1)} came back with another call's result")
                if c["extra"] and (ready_at is None or n > ready_at): flags.append(f"request {got.group(1)}: Claude Code added {c['extra']} characters of its own")
                k = around_two if c["wrote"] else around
                if k is None: flags.append(f"request {got.group(1)}: the constant around its result is unknown")
                more = re.search(r"\nMORE 2 of (\d+)\s*$", text[-40:])
                current = {"request": int(got.group(1)), "new": grow[n] - c["out"] - (k or 0) - joined - (MORE_LINE if more else 0), "out": 0, "think": 0, "writes": 0,
                           "parts": 1, "of": int(more.group(1)) if more else 1, "cut": bool(filed)}
    if current is not None: flags.append("the last request was never answered")
    if ready_at is None: flags.append("no ready call: the first request holds what Claude Code adds to a new session")
    for t in turns:
        if t["writes"] > 1: flags.append(f"request {t['request']} took {t['writes']} tries")
        if t["parts"] != t["of"]: flags.append(f"request {t['request']}: {t['parts']} of {t['of']} parts were counted")
        if t.get("cut"): flags.append(f"request {t['request']}: Claude Code showed the session 2 KB of it and filed the rest")
    model = calls[0]["model"] if calls else None
    for n, t in enumerate(turns):
        if n: t["new"] -= PRINTED
        elif model in PREAMBLE: t["new"] += PREAMBLE[model]
        else: flags.append(f"what the API adds to {model}'s first request is not measured yet")
    p = PRICES.get(model)
    # As the API bills an agent that caches its prompt each turn (pilot 11's bills, turn after turn): what the model
    # wrote in the turn before is new text of this request, written to the cache with the results, and is read
    # from the cache only from the request after.
    cost = context = 0.0; per_turn = []; wrote = 0
    for t in turns:
        per_turn.append([0, int(context), int(t["new"] + wrote), int(t["out"])])
        if p: cost += (context * p["read"] + (t["new"] + wrote) * p["write"] + t["out"] * p["out"]) / 1e6
        context += t["new"] + wrote; wrote = t["out"]
    return {"transcript": os.path.basename(path), "relay": relay_dir, "episode": episode, "model": model, "effort": calls[0]["effort"] if calls else None,
            "calls": len(calls), "turns": len(turns), "perTurn": per_turn, "results": [int(t["new"]) for t in turns], "thinking": sum(t["think"] for t in turns), "constants": own, "costUsd": round(cost, 6),
            "sessionTokens": sum(c["prompt"] + c["out"] for c in calls), "started": calls[0]["at"] if calls else None, "ended": calls[-1]["at"] if calls else None,
            "flags": flags, "outside": outside, "afterTheEnd": after}


def write_wrapping(paths):
    """What a Write adds to the output count of the answer it holds: the intercept of output on characters written."""
    xs, ys = [], []
    for p in paths:
        for c in read(p)[0]:
            if len(c["uses"]) == 1 and c["uses"][0]["name"] == "Write": xs.append(len(c["uses"][0]["input"].get("content", ""))); ys.append(c["out"] - c["think"])
    if len(xs) < 10: return None
    mx, my = statistics.mean(xs), statistics.mean(ys)
    return my - mx * sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sum((x - mx) ** 2 for x in xs)


def measure_all(paths):
    """Twice: once for each session's own constants, then with the batch's medians where a session has none."""
    import agy_session_tokens
    agy_idx = [i for i, p in enumerate(paths) if agy_session_tokens.is_agy_transcript(p)]
    if len(agy_idx) == len(paths) and paths:
        return agy_session_tokens.measure_all(paths)
    if agy_idx:
        agy_set = set(agy_idx)
        cc_paths = [p for i, p in enumerate(paths) if i not in agy_set]
        agy_paths = [paths[i] for i in agy_idx]
        cc_res, med = measure_all(cc_paths) if cc_paths else ([], {})
        agy_res, agy_med = agy_session_tokens.measure_all(agy_paths)
        out, ci, ai = [], 0, 0
        for i in range(len(paths)):
            if i in agy_set: out.append(agy_res[ai]); ai += 1
            else: out.append(cc_res[ci]); ci += 1
        return out, (med or agy_med)
    first = [measure(p) for p in paths]
    med = {k: (statistics.median(v) if (v := [r["constants"][k] for r in first if r["constants"][k] is not None]) else None) for k in ("around", "around_two", "command", "inline", "ready")}
    med["write"] = write_wrapping(paths)
    return [measure(p, med["around"], med["around_two"], med["command"], med["inline"], med["write"], med["ready"]) for p in paths], med


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    out = None
    if "--json" in sys.argv:
        target = sys.argv[sys.argv.index("--json") + 1]; args.remove(target); out = open(target, "w")
    measured, med = measure_all(args)
    print(f"constants (tokens): around a result {med['around']}, with the answer file written in the same call {med['around_two']}, a relay command {med['command']}, one holding its answer {med['inline']}, a Write's wrapping {med['write'] and round(med['write'])}")
    for r in measured:
        new, outp = sum(t[2] for t in r["perTurn"]), sum(t[3] for t in r["perTurn"])
        print(f"{r['transcript'][:22]:24}{str(r['model'])[7:]:11}{str(r['effort']):7} episode {r['episode']}  turns {r['turns']:3}  read as new {new:7}  written {outp:6} (thinking {r['thinking']:5})  "
              f"${r['costUsd']:.4f}  {'OUTSIDE ' + str(len(r['outside'])) if r['outside'] else 'inside its steps'}")
        for f in r["flags"] + r["outside"]: print("      ", f)
        if out: out.write(json.dumps(r) + "\n")
    sys.exit(1 if any(r["outside"] for r in measured) else 0)
