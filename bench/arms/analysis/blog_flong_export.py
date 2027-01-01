"""Compute study.json, charts.json, and behavior.json metrics for Gemini 4 models (Hydrogen, Neon, Carbon)
and render the updated blog-flong-data.ts file appending Hydrogen, Neon, and Carbon to Haiku, Sonnet, and Opus.

Follows the exact protocol and formulas of the study:
- Paired runs per (task, rep) where both raw and flong-next are kept and graded.
- Equal weighting of low, medium, and high reasoning effort within each task.
- 10,000 task-level bootstrap draws with random.Random(7).
- Holm step-down p-value correction across the three models per benchmark.
"""
import collections, glob, json, math, os, random, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ARMS_DIR = os.path.dirname(HERE)
sys.path[:0] = [HERE, os.path.join(ARMS_DIR, "session-run")]
import session_tokens
from stage4_thrown import rows_of
from stage3_rows import results as kept_results

SEED = 7
DRAWS = 10_000
LEVELS = ("low", "medium", "high")
PRICES = session_tokens.PRICES

DESC_RE = re.compile(r"servers/([A-Za-z0-9_$]+)/(?:tools\.json|index\.d\.mts|client\.d\.mts|__init__\.pyi?)")
CALL_RE = re.compile(r"servers\.([A-Za-z0-9_$]+)\.(?:callTool\(\s*['\"]([\w-]+)['\"]|([A-Za-z_$][\w$]*)\s*(?:\?\.)?\()")
SAFE_RE = re.compile(r"[^\w.-]")


def safe_name(s):
    return SAFE_RE.sub("_", s)


def holm(ps):
    fixed, top = [0.0] * len(ps), 0.0
    for rank, i in enumerate(sorted(range(len(ps)), key=lambda idx: ps[idx])):
        top = max(top, min(1.0, (len(ps) - rank) * ps[i]))
        fixed[i] = top
    return fixed


def parse_behavior_transcript(path, expected_turns):
    """Extract first-read mode (joint vs alone), first server-call turn, and description chars read."""
    try:
        ms = json.load(open(path, encoding="utf-8"))["messages"]
    except Exception:
        return None
    asst_turns = sum(1 for m in ms if m.get("role") == "assistant")
    if expected_turns is not None and asst_turns != expected_turns:
        return None

    uses = {}
    turn_idx = 0
    first_read_mode = None  # "joint" or "alone"
    first_call_turn = None
    turn_meta = {}  # tool_use_id -> (kind, has_desc, has_call)
    docs_chars = 0
    docsmost_chars = 0

    for m in ms:
        if m.get("role") == "assistant":
            turn_idx += 1
            content = m.get("content")
            if not isinstance(content, list):
                continue
            turn_has_desc = False
            turn_has_call = False
            for b in content:
                if not isinstance(b, dict) or b.get("type") != "tool_use":
                    continue
                uid = b["id"]
                name = b.get("name", "")
                inp = b.get("input") or {}
                uses[uid] = b
                has_desc = False
                has_call = False
                if name in ("read_workspace_file", "read_file"):
                    has_desc = bool(DESC_RE.search(str(inp.get("path", ""))))
                elif name == "execute":
                    code = str(inp.get("code", ""))
                    has_desc = bool(DESC_RE.search(code))
                    has_call = bool(CALL_RE.search(code))
                turn_meta[uid] = (name, has_desc, has_call)
                turn_has_desc = turn_has_desc or has_desc
                turn_has_call = turn_has_call or has_call
            if turn_has_call and first_call_turn is None:
                first_call_turn = turn_idx
            if turn_has_desc and first_read_mode is None:
                first_read_mode = "joint" if turn_has_call else "alone"
        elif isinstance(m.get("content"), list):
            for b in m["content"]:
                if not isinstance(b, dict) or b.get("type") != "tool_result":
                    continue
                uid = b.get("tool_use_id")
                if uid not in turn_meta:
                    continue
                name, has_desc, has_call = turn_meta[uid]
                if not has_desc:
                    continue
                txt = b.get("content")
                if not isinstance(txt, str):
                    txt = json.dumps(txt or "")
                is_err = bool(b.get("is_error")) or bool(re.match(r"^(\w*Error|ToolError)", txt.split("=> ")[-1].strip()))
                if is_err:
                    continue
                docsmost_chars += len(txt)
                if not has_call:
                    docs_chars += len(txt)

    return {
        "joint": 1.0 if first_read_mode == "joint" else 0.0,
        "alone": 1.0 if first_read_mode == "alone" else 0.0,
        "read": 1.0 if first_read_mode is not None else 0.0,
        "first": first_call_turn,
        "docs": docs_chars,
        "docsmost": docsmost_chars,
    }


def load_gemini_root(root):
    """Load all kept & graded rows from a Gemini root with per-turn token breakdowns and behavior metrics."""
    transcripts_dir = os.path.join(root, "transcripts")
    t_paths = [p for p in sorted(glob.glob(f"{transcripts_dir}/*.jsonl")) if not p.endswith("journal.jsonl")]
    measured, _ = session_tokens.measure_all(t_paths)
    by_session = {}
    for m in measured:
        if m["relay"] and m["turns"]:
            by_session[os.path.realpath(m["relay"]), m["episode"]] = m

    # Cache measure_all during rows_of so transcripts are only parsed once.
    orig_measure_all = session_tokens.measure_all
    session_tokens.measure_all = lambda paths: (measured, {})
    try:
        rows = rows_of(root, transcripts_dir)
    finally:
        session_tokens.measure_all = orig_measure_all

    # Attach bench, perTurn, token cost kinds, cumulative turn costs (1..20), and behavior transcript stats.
    records = {}
    for runs_file in glob.glob(f"{root}/*/out-*/*/runs.jsonl"):
        out_dir = os.path.dirname(os.path.dirname(runs_file))
        bench = os.path.basename(os.path.dirname(runs_file))
        lane_name = os.path.basename(os.path.dirname(out_dir))
        seg_name = os.path.basename(out_dir)[4:]
        for line in open(runs_file, encoding="utf-8"):
            if not line.strip():
                continue
            try:
                r = json.loads(line)
            except json.JSONDecodeError:
                continue
            records[lane_name, seg_name, r["model"], r["task"], r["rep"], r["arm"], r["at"]] = (bench, r)

    for row in rows:
        rec = records.get((row["lane"], row["segment"], row["model"], row["task"], row["rep"], row["arm"], row["at"]))
        if rec is None:
            row["state"] = "ungraded"
            continue
        bench, r = rec
        graded = not (isinstance(r.get("grade"), dict) and r["grade"].get("pending"))
        row["bench"] = bench
        row["graded"] = graded
        if row["state"] == "kept" and not graded:
            row["state"] = "ungraded"
        if row["state"] != "kept":
            continue
        s = by_session[row["relay"], row["episode"]]
        pt = s["perTurn"]
        p = PRICES[row["model"]]
        row["perTurn"] = pt
        row["rereadUsd"] = sum(t[1] * p["read"] for t in pt) / 1e6
        row["sentUsd"] = sum(t[2] * p["write"] for t in pt) / 1e6
        row["wroteUsd"] = sum(t[3] * p["out"] for t in pt) / 1e6
        # Cumulative cost through turn k (1..20, where k=20 includes all turns >= 20)
        turn_costs = [0.0] * 20
        for idx, t in enumerate(pt):
            c_t = (t[1] * p["read"] + t[2] * p["write"] + t[3] * p["out"]) / 1e6
            bucket = min(idx, 19)
            turn_costs[bucket] += c_t
        cum = []
        running = 0.0
        for c_t in turn_costs:
            running += c_t
            cum.append(running)
        row["cumTurnUsd"] = cum
        ep_transcript = os.path.join(
            root,
            row["lane"],
            f"out-{row['segment']}",
            bench,
            "transcripts",
            f"{safe_name(row['model'])}__{safe_name(row['task'])}__{row['rep']}__{row['arm']}.json",
        )
        row["behavior"] = parse_behavior_transcript(ep_transcript, row["turns"])

    kept = kept_results(rows)
    return rows, kept


def paired_by_task(kept, bench, task_filter=None):
    """Return {task: {level: [(flong_row, raw_row), ...]}} for paired kept runs."""
    by_task = collections.defaultdict(lambda: collections.defaultdict(list))
    for (model, task, rep, arm), r in kept.items():
        if r["bench"] != bench or arm != "flong-next":
            continue
        if task_filter is not None and task not in task_filter:
            continue
        other = kept.get((model, task, rep, "raw"))
        if other is None or other["bench"] != bench:
            continue
        by_task[task][r["effort"]].append((r, other))
    return dict(by_task)


def task_equal_level_mean(level_pairs, fn):
    """Average fn(row) within each effort level first, then average equally across effort levels."""
    lvl_vals_f, lvl_vals_r = [], []
    for lv in LEVELS:
        ps = level_pairs.get(lv)
        if not ps:
            continue
        lvl_vals_f.append(sum(fn(f) for f, _ in ps) / len(ps))
        lvl_vals_r.append(sum(fn(r) for _, r in ps) / len(ps))
    return sum(lvl_vals_f) / len(lvl_vals_f), sum(lvl_vals_r) / len(lvl_vals_r)


def compute_cell(kept, bench, task_filter=None):
    by_task = paired_by_task(kept, bench, task_filter)
    tasks = sorted(by_task)
    n = len(tasks)
    if n == 0:
        return None

    # Per-level client figures (over paired runs)
    level_rows = {a: {lv: [] for lv in LEVELS} for a in ("raw", "flong-next")}
    for t in tasks:
        for lv in LEVELS:
            for f, r in by_task[t].get(lv, []):
                level_rows["flong-next"][lv].append(f)
                level_rows["raw"][lv].append(r)

    client_stats = {}
    for arm in ("raw", "flong-next"):
        per_lv = {}
        present = []
        for lv in LEVELS:
            rs = level_rows[arm][lv]
            if not rs:
                continue
            present.append(lv)
            per_lv[lv] = {
                "runs": len(rs),
                "pass": sum(x["pass"] for x in rs) / len(rs),
                "cost": sum(x["cost"] for x in rs) / len(rs),
                "turns": sum((x["turns"] or 0) for x in rs) / len(rs),
                "failed": sum((x["failedTurns"] or 0) for x in rs) / len(rs),
                "output": sum((x["out"] or 0) for x in rs) / len(rs),
                "rereadUsd": sum(x["rereadUsd"] for x in rs) / len(rs),
                "sentUsd": sum(x["sentUsd"] for x in rs) / len(rs),
                "wroteUsd": sum(x["wroteUsd"] for x in rs) / len(rs),
            }
        m_lv = len(present)
        avg = lambda k: sum(per_lv[lv][k] for lv in present) / m_lv
        pass_all = avg("pass")
        cost_all = avg("cost")
        client_stats[arm] = {
            **per_lv,
            "all": {
                "runs": sum(per_lv[lv]["runs"] for lv in present),
                "pass": pass_all,
                "cost": cost_all,
                "costPerSuccess": cost_all / pass_all if pass_all else None,
                "turns": avg("turns"),
                "failed": avg("failed"),
                "output": avg("output"),
                "rereadUsd": avg("rereadUsd"),
                "sentUsd": avg("sentUsd"),
                "wroteUsd": avg("wroteUsd"),
            },
        }

    # Task-level equal-effort vectors for bootstrap (seed=7, 10,000 draws)
    cols = {
        "cost": lambda x: x["cost"],
        "pass": lambda x: 1.0 if x["pass"] else 0.0,
        "turns": lambda x: float(x["turns"] or 0),
        "out": lambda x: float(x["out"] or 0),
        "failed": lambda x: float(x["failedTurns"] or 0),
        "reread": lambda x: x["rereadUsd"],
        "sent": lambda x: x["sentUsd"],
        "wrote": lambda x: x["wroteUsd"],
    }
    tf = {k: [] for k in cols}
    tr = {k: [] for k in cols}
    tf_cum = [[] for _ in range(20)]
    tr_cum = [[] for _ in range(20)]
    for t in tasks:
        lp = by_task[t]
        for k, fn in cols.items():
            vf, vr = task_equal_level_mean(lp, fn)
            tf[k].append(vf)
            tr[k].append(vr)
        for turn_i in range(20):
            vf, vr = task_equal_level_mean(lp, lambda x, ti=turn_i: x["cumTurnUsd"][ti])
            tf_cum[turn_i].append(vf)
            tr_cum[turn_i].append(vr)

    def eval_pick(pick):
        cf = sum(tf["cost"][i] for i in pick)
        cr = sum(tr["cost"][i] for i in pick)
        pf = sum(tf["pass"][i] for i in pick)
        pr = sum(tr["pass"][i] for i in pick)
        tur_f = sum(tf["turns"][i] for i in pick)
        tur_r = sum(tr["turns"][i] for i in pick)
        fail_f = sum(tf["failed"][i] for i in pick)
        fail_r = sum(tr["failed"][i] for i in pick)
        return {
            "run_ratio": cf / cr if cr else None,
            "pass_ratio": (cf / pf) / (cr / pr) if (pf and pr and cr) else None,
            "pass_diff": (pf - pr) / n,
            "turns_ratio": tur_f / tur_r if tur_r else None,
            "failed_diff": (fail_f - fail_r) / n,
            "by_turn": [((sum(tf_cum[ti][i] for i in pick) - sum(tr_cum[ti][i] for i in pick)) / cr * 100.0) if cr else 0.0 for ti in range(20)],
        }

    point = eval_pick(range(n))
    draws = collections.defaultdict(list)
    turn_draws = [[] for _ in range(20)]
    rng = random.Random(SEED)
    every = range(n)
    for _ in range(DRAWS):
        pick = rng.choices(every, k=n)
        d = eval_pick(pick)
        for k in ("run_ratio", "pass_ratio", "pass_diff", "turns_ratio", "failed_diff"):
            if d[k] is not None:
                draws[k].append(d[k])
        for ti in range(20):
            turn_draws[ti].append(d["by_turn"][ti])

    def summarize(k, null_val):
        xs = sorted(draws[k])
        m = len(xs)
        p = min(1.0, 2 * min(sum(x >= null_val for x in xs), sum(x <= null_val for x in xs)) / m)
        return {"point": point[k], "lo95": xs[int(0.025 * m)], "hi95": xs[int(0.975 * m) - 1], "p": p}

    by_turn = []
    for ti in range(20):
        xs = sorted(turn_draws[ti])
        m = len(xs)
        by_turn.append([
            round(point["by_turn"][ti], 2),
            round(xs[int(0.025 * m)], 2),
            round(xs[int(0.975 * m) - 1], 2),
        ])

    raw_cost_sum = sum(tr["cost"])
    by_kind = {
        "reread": round((sum(tf["reread"]) - sum(tr["reread"])) / raw_cost_sum * 100.0, 2) if raw_cost_sum else 0.0,
        "sent": round((sum(tf["sent"]) - sum(tr["sent"])) / raw_cost_sum * 100.0, 2) if raw_cost_sum else 0.0,
        "wrote": round((sum(tf["wrote"]) - sum(tr["wrote"])) / raw_cost_sum * 100.0, 2) if raw_cost_sum else 0.0,
        "total": round((point["run_ratio"] - 1.0) * 100.0, 1),
    }

    task_ratios = sorted(round(tf["cost"][i] / tr["cost"][i], 3) for i in range(n) if tr["cost"][i] > 0)

    # Per-level behavior (firstRead & descriptionReading)
    behavior_levels = {}
    for lv in LEVELS:
        b_arm = {}
        for arm in ("raw", "flong-next"):
            bs = [x["behavior"] for x in level_rows[arm][lv] if x.get("behavior") is not None]
            if not bs:
                continue
            firsts = [b["first"] for b in bs if b["first"] is not None]
            b_arm[arm] = {
                "joint": sum(b["joint"] for b in bs) / len(bs),
                "alone": sum(b["alone"] for b in bs) / len(bs),
                "first": sum(firsts) / len(firsts) if firsts else 0.0,
                "docs": sum(b["docs"] for b in bs) / len(bs),
            }
        if "raw" in b_arm and "flong-next" in b_arm:
            behavior_levels[lv] = b_arm

    return {
        "tasks": n,
        "clients": client_stats,
        "run_ratio": summarize("run_ratio", 1.0),
        "pass_ratio": summarize("pass_ratio", 1.0),
        "pass_diff": summarize("pass_diff", 0.0),
        "turns_ratio": summarize("turns_ratio", 1.0),
        "failed_diff": summarize("failed_diff", 0.0),
        "by_kind": by_kind,
        "by_turn": by_turn,
        "task_ratios": task_ratios,
        "behavior_levels": behavior_levels,
    }


def entries_from_claude_study(study_path, charts_path, behavior_path):
    """Extract the 6 Claude cells from study.json, charts.json, behavior.json to verify 100% schema fidelity."""
    S = json.load(open(study_path, encoding="utf-8"))
    C = json.load(open(charts_path, encoding="utf-8"))["cells"]
    B = json.load(open(behavior_path, encoding="utf-8"))
    models = [("claude-haiku-5-5", "Haiku"), ("claude-sonnet-5-5", "Sonnet"), ("claude-opus-5-5", "Opus")]
    benches = [("atlas", "MCP-Atlas"), ("mcpmark", "MCPMark")]
    return format_family(S, C, B, models, benches)


def clean_zero(v):
    return 0.0 if v == 0 else v


def pct1(ratio_val):
    return clean_zero(round((ratio_val - 1.0) * 100.0, 1))


def format_family(S, C, B, models, benches):
    out = {
        "flongCost": [],
        "clientFigures": [],
        "firstRead": [],
        "failedTurns": [],
        "costKinds": [],
        "costByTurn": {},
        "flongTaskRatios": {},
        "descriptionReading": [],
    }
    for b_key, b_name in benches:
        vs = [S["benches"][b_key]["models"][m_key]["comparisons"]["flong-next_vs_raw"]["all"] for m_key, _ in models]
        run_holm = holm([v["cost_per_run_ratio"]["p"] for v in vs])
        pass_holm = holm([v["cost_per_success_ratio"]["p"] for v in vs])
        for idx, (m_key, m_name) in enumerate(models):
            cell_s = S["benches"][b_key]["models"][m_key]
            comp = vs[idx]
            cell_c = C[f"{b_key}|{m_key}"]
            raw_a = cell_s["arms"]["raw"]["all"]
            flong_a = cell_s["arms"]["flong-next"]["all"]
            raw_c = cell_c["clients"]["raw"]["all"]
            flong_c = cell_c["clients"]["flong-next"]["all"]

            pass_rate = [round(raw_a["success_rate"] * 100, 1), round(flong_a["success_rate"] * 100, 1)]
            cost_per_run = [round(raw_a["cost_per_run"] * 100, 2), round(flong_a["cost_per_run"] * 100, 2)]
            cost_per_pass = [round(raw_a["cost_per_success"] * 100, 2), round(flong_a["cost_per_success"] * 100, 2)]

            out["flongCost"].append({
                "benchmark": b_name,
                "model": m_name,
                "passDiff": clean_zero(round(comp["success_rate_diff"]["point"] * 100, 1)),
                "passDiffInterval": [clean_zero(round(comp["success_rate_diff"]["lo95"] * 100, 1)), clean_zero(round(comp["success_rate_diff"]["hi95"] * 100, 1))],
                "turns": pct1(comp["time"]["turns_ratio"]["point"]),
                "turnsInterval": [pct1(comp["time"]["turns_ratio"]["lo95"]), pct1(comp["time"]["turns_ratio"]["hi95"])],
                "run": pct1(comp["cost_per_run_ratio"]["point"]),
                "runInterval": [pct1(comp["cost_per_run_ratio"]["lo95"]), pct1(comp["cost_per_run_ratio"]["hi95"])],
                "runP": clean_zero(round(run_holm[idx], 4)),
                "pass": pct1(comp["cost_per_success_ratio"]["point"]),
                "passInterval": [pct1(comp["cost_per_success_ratio"]["lo95"]), pct1(comp["cost_per_success_ratio"]["hi95"])],
                "passP": clean_zero(round(pass_holm[idx], 4)),
                "passRate": pass_rate,
                "costPerRun": cost_per_run,
            })

            out["clientFigures"].append({
                "benchmark": b_name,
                "model": m_name,
                "runs": raw_a["runs"],
                "passRate": pass_rate,
                "costPerPass": cost_per_pass,
                "costPerRun": cost_per_run,
                "turns": [round(raw_a["turns_per_run"], 1), round(flong_a["turns_per_run"], 1)],
                "outputTokens": [round(raw_a["time"]["output_tokens"]), round(flong_a["time"]["output_tokens"])],
            })

            for lv in LEVELS:
                b_lv = B[f"{b_key}|{m_key}|all|{lv}"]
                out["firstRead"].append({
                    "benchmark": b_name,
                    "model": m_name,
                    "level": lv,
                    "sameTurn": [clean_zero(round(b_lv["joint"]["raw"] * 100, 1)), clean_zero(round(b_lv["joint"]["flong"] * 100, 1))],
                    "ownTurn": [clean_zero(round(b_lv["alone"]["raw"] * 100, 1)), clean_zero(round(b_lv["alone"]["flong"] * 100, 1))],
                    "firstCall": [clean_zero(round(b_lv["first"]["raw"], 2)), clean_zero(round(b_lv["first"]["flong"], 2))],
                })
                out["descriptionReading"].append({
                    "benchmark": b_name,
                    "model": m_name,
                    "level": lv,
                    "codeMode": round(b_lv["docs"]["raw"]),
                    "flong": round(b_lv["docs"]["flong"]),
                })

            fd = cell_c["all"]["failed"]
            out["failedTurns"].append({
                "benchmark": b_name,
                "model": m_name,
                "codeMode": clean_zero(round(raw_c["failed"], 2)),
                "flong": clean_zero(round(flong_c["failed"], 2)),
                "change": clean_zero(round(fd[0], 2)),
                "interval": [clean_zero(round(fd[1], 2)), clean_zero(round(fd[2], 2))],
            })

            bk = cell_c["by_kind"]
            out["costKinds"].append({
                "benchmark": b_name,
                "model": m_name,
                "sent": clean_zero(round(bk[1], 2)),
                "wrote": clean_zero(round(bk[2], 2)),
                "reread": clean_zero(round(bk[0], 2)),
                "total": pct1(cell_c["all"]["run"][0]),
            })

            panel_key = f"{b_name} {m_name}"
            out["costByTurn"][panel_key] = cell_c["by_turn"]
            out["flongTaskRatios"][panel_key] = sorted(round(t[7] / t[6], 3) for t in cell_c["per_task"] if t[6] > 0)
    return out


def entries_from_gemini_roots(roots_by_name):
    """Compute the 6 Gemini cells from {"Hydrogen": path, "Neon": path, "Carbon": path}."""
    models = ["Hydrogen", "Neon", "Carbon"]
    benches = [("atlas", "MCP-Atlas"), ("mcpmark", "MCPMark")]
    loaded = {m: load_gemini_root(roots_by_name[m])[1] for m in models}
    held_out = {
        r["task"]
        for r in json.load(open(os.path.join(ARMS_DIR, "session-run", "study-atlas-tasks.json"), encoding="utf-8"))
        if r.get("set") == "new"
    }

    out = {
        "flongCost": [],
        "clientFigures": [],
        "firstRead": [],
        "failedTurns": [],
        "costKinds": [],
        "costByTurn": {},
        "flongTaskRatios": {},
        "descriptionReading": [],
        "heldOutSummary": {},
    }

    for b_key, b_name in benches:
        cells = [compute_cell(loaded[m], b_key) for m in models]
        run_holm = holm([c["run_ratio"]["p"] for c in cells])
        pass_holm = holm([c["pass_ratio"]["p"] for c in cells])
        if b_key == "atlas":
            ho_cells = [compute_cell(loaded[m], "atlas", held_out) for m in models]
            ho_run_holm = holm([c["run_ratio"]["p"] for c in ho_cells])
            ho_pass_holm = holm([c["pass_ratio"]["p"] for c in ho_cells])
            for idx, m_name in enumerate(models):
                hc = ho_cells[idx]
                out["heldOutSummary"][m_name] = {
                    "tasks": hc["tasks"],
                    "run": pct1(hc["run_ratio"]["point"]),
                    "runInterval": [pct1(hc["run_ratio"]["lo95"]), pct1(hc["run_ratio"]["hi95"])],
                    "runP": clean_zero(round(ho_run_holm[idx], 4)),
                    "pass": pct1(hc["pass_ratio"]["point"]),
                    "passInterval": [pct1(hc["pass_ratio"]["lo95"]), pct1(hc["pass_ratio"]["hi95"])],
                    "passP": clean_zero(round(ho_pass_holm[idx], 4)),
                    "passDiff": clean_zero(round(hc["pass_diff"]["point"] * 100, 1)),
                }

        for idx, m_name in enumerate(models):
            c = cells[idx]
            raw_a = c["clients"]["raw"]["all"]
            flong_a = c["clients"]["flong-next"]["all"]
            pass_rate = [round(raw_a["pass"] * 100, 1), round(flong_a["pass"] * 100, 1)]
            cost_per_run = [round(raw_a["cost"] * 100, 2), round(flong_a["cost"] * 100, 2)]
            cost_per_pass = [round(raw_a["costPerSuccess"] * 100, 2), round(flong_a["costPerSuccess"] * 100, 2)]

            out["flongCost"].append({
                "benchmark": b_name,
                "model": m_name,
                "passDiff": clean_zero(round(c["pass_diff"]["point"] * 100, 1)),
                "passDiffInterval": [clean_zero(round(c["pass_diff"]["lo95"] * 100, 1)), clean_zero(round(c["pass_diff"]["hi95"] * 100, 1))],
                "turns": pct1(c["turns_ratio"]["point"]),
                "turnsInterval": [pct1(c["turns_ratio"]["lo95"]), pct1(c["turns_ratio"]["hi95"])],
                "run": pct1(c["run_ratio"]["point"]),
                "runInterval": [pct1(c["run_ratio"]["lo95"]), pct1(c["run_ratio"]["hi95"])],
                "runP": clean_zero(round(run_holm[idx], 4)),
                "pass": pct1(c["pass_ratio"]["point"]),
                "passInterval": [pct1(c["pass_ratio"]["lo95"]), pct1(c["pass_ratio"]["hi95"])],
                "passP": clean_zero(round(pass_holm[idx], 4)),
                "passRate": pass_rate,
                "costPerRun": cost_per_run,
            })

            out["clientFigures"].append({
                "benchmark": b_name,
                "model": m_name,
                "runs": raw_a["runs"],
                "passRate": pass_rate,
                "costPerPass": cost_per_pass,
                "costPerRun": cost_per_run,
                "turns": [round(raw_a["turns"], 1), round(flong_a["turns"], 1)],
                "outputTokens": [round(raw_a["output"]), round(flong_a["output"])],
            })

            for lv in LEVELS:
                b_lv = c["behavior_levels"][lv]
                out["firstRead"].append({
                    "benchmark": b_name,
                    "model": m_name,
                    "level": lv,
                    "sameTurn": [clean_zero(round(b_lv["raw"]["joint"] * 100, 1)), clean_zero(round(b_lv["flong-next"]["joint"] * 100, 1))],
                    "ownTurn": [clean_zero(round(b_lv["raw"]["alone"] * 100, 1)), clean_zero(round(b_lv["flong-next"]["alone"] * 100, 1))],
                    "firstCall": [clean_zero(round(b_lv["raw"]["first"], 2)), clean_zero(round(b_lv["flong-next"]["first"], 2))],
                })
                out["descriptionReading"].append({
                    "benchmark": b_name,
                    "model": m_name,
                    "level": lv,
                    "codeMode": round(b_lv["raw"]["docs"]),
                    "flong": round(b_lv["flong-next"]["docs"]),
                })

            fd = c["failed_diff"]
            out["failedTurns"].append({
                "benchmark": b_name,
                "model": m_name,
                "codeMode": clean_zero(round(raw_a["failed"], 2)),
                "flong": clean_zero(round(flong_a["failed"], 2)),
                "change": clean_zero(round(fd["point"], 2)),
                "interval": [clean_zero(round(fd["lo95"], 2)), clean_zero(round(fd["hi95"], 2))],
            })

            bk = c["by_kind"]
            out["costKinds"].append({
                "benchmark": b_name,
                "model": m_name,
                "sent": clean_zero(bk["sent"]),
                "wrote": clean_zero(bk["wrote"]),
                "reread": clean_zero(bk["reread"]),
                "total": clean_zero(bk["total"]),
            })

            panel_key = f"{b_name} {m_name}"
            out["costByTurn"][panel_key] = c["by_turn"]
            out["flongTaskRatios"][panel_key] = c["task_ratios"]

    return out


def merge_families(claude_data, gemini_data):
    """Merge Claude and Gemini entries, grouped by benchmark (MCP-Atlas first, then MCPMark)."""
    merged = {}
    for key in ("flongCost", "clientFigures", "firstRead", "failedTurns", "costKinds", "descriptionReading"):
        rows = []
        for b_name in ("MCP-Atlas", "MCPMark"):
            rows.extend([r for r in claude_data[key] if r["benchmark"] == b_name])
            rows.extend([r for r in gemini_data[key] if r["benchmark"] == b_name])
        merged[key] = rows
    for key in ("costByTurn", "flongTaskRatios"):
        d = {}
        for b_name in ("MCP-Atlas", "MCPMark"):
            for m_name in ("Haiku", "Sonnet", "Opus"):
                k = f"{b_name} {m_name}"
                if k in claude_data[key]:
                    d[k] = claude_data[key][k]
            for m_name in ("Hydrogen", "Neon", "Carbon"):
                k = f"{b_name} {m_name}"
                if k in gemini_data[key]:
                    d[k] = gemini_data[key][k]
        merged[key] = d
    return merged


def render_blog_flong_data_ts(data):
    """Render blog-flong-data.ts source matching website/src/blog-flong-data.ts schema and comments."""
    j = lambda obj: json.dumps(obj, indent=2)
    return f"""// Data for the charts in "What a typed client changes for code-mode agents",
// from the study's results: every model at low, medium and high reasoning
// effort, the three levels counted equally. Changes are flong against code
// mode with 95% bootstrap intervals over tasks; p is Holm-corrected over the
// three models. Generated from the study's results; do not edit by hand.

import type {{ Interval }} from "./blog-charts.ts";

export const flongCost = {j(data["flongCost"])} as const satisfies readonly {{
  benchmark: string;
  model: string;
  run: number;
  runInterval: Interval;
  runP: number;
  pass: number;
  passInterval: Interval;
  passP: number;
  // Code mode, then flong.
  passRate: readonly [number, number];
  costPerRun: readonly [number, number];
  // Points, flong minus code mode.
  passDiff: number;
  passDiffInterval: Interval;
  turns: number;
  turnsInterval: Interval;
}}[];

// Each client's own figures, code mode then flong. Costs are in US cents.
export const clientFigures = {j(data["clientFigures"])} as const;

// How a run first read the tool description, in percent of runs: in a turn
// that also called a server, or in a turn of its own; the rest never read it.
// firstCall is the turn of the first program that calls a server.
export const firstRead = {j(data["firstRead"])} as const;

// Failed turns per run, and flong's change with its 95% interval.
export const failedTurns = {j(data["failedTurns"])} as const satisfies readonly {{
  benchmark: string;
  model: string;
  codeMode: number;
  flong: number;
  change: number;
  interval: Interval;
}}[];

// flong's change in cost per run, in percent of code mode's cost, split by
// kind of token: text newly sent in, text the model wrote, earlier text
// re-read from the cache. The three add up to total.
export const costKinds = {j(data["costKinds"])} as const;

// What flong has cost so far against code mode at turns 1 to 20, in percent of
// code mode's cost for a whole run, with a 95% interval. The last point holds
// every later turn.
export const costByTurn: Record<
  string,
  readonly (readonly [number, number, number])[]
> = {j(data["costByTurn"])};

// Each task's cost per run with flong as a multiple of code mode's.
export const flongTaskRatios: Record<string, readonly number[]> = {j(data["flongTaskRatios"])};

// Characters of tool description read per run, at each level of effort.
export const descriptionReading = {j(data["descriptionReading"])} as const satisfies readonly {{
  benchmark: string;
  model: string;
  level: string;
  codeMode: number;
  flong: number;
}}[];
"""


if __name__ == "__main__":
    if sys.argv[1] == "--verify-claude":
        study_dir = sys.argv[2]
        got = entries_from_claude_study(
            f"{study_dir}/study.json",
            f"{study_dir}/charts.json",
            f"{study_dir}/behavior.json",
        )
        if len(sys.argv) > 3:
            open(sys.argv[3], "w", encoding="utf-8").write(render_blog_flong_data_ts(got))
        print(json.dumps({k: len(v) for k, v in got.items()}))
        for row in got["flongCost"]:
            print(row["benchmark"], row["model"], "run=", row["run"], row["runInterval"], "p=", row["runP"], "| pass=", row["pass"], row["passInterval"], "p=", row["passP"], "| passRate=", row["passRate"])
    elif sys.argv[1] == "--export-merged":
        # --export-merged <claude_study_dir> <hydrogen_root> <neon_root> <carbon_root> <out_ts_path> [<out_summary_json>]
        study_dir, h_root, n_root, c_root, out_ts = sys.argv[2:7]
        out_json = sys.argv[7] if len(sys.argv) > 7 else None
        claude_data = entries_from_claude_study(
            f"{study_dir}/study.json",
            f"{study_dir}/charts.json",
            f"{study_dir}/behavior.json",
        )
        gemini_data = entries_from_gemini_roots({
            "Hydrogen": h_root,
            "Neon": n_root,
            "Carbon": c_root,
        })
        merged = merge_families(claude_data, gemini_data)
        os.makedirs(os.path.dirname(os.path.abspath(out_ts)), exist_ok=True)
        open(out_ts, "w", encoding="utf-8").write(render_blog_flong_data_ts(merged))
        if out_json:
            os.makedirs(os.path.dirname(os.path.abspath(out_json)), exist_ok=True)
            json.dump(gemini_data, open(out_json, "w", encoding="utf-8"), indent=2)
        for row in gemini_data["flongCost"]:
            print(row["benchmark"], row["model"], "run=", row["run"], row["runInterval"], "p=", row["runP"], "| pass=", row["pass"], row["passInterval"], "p=", row["passP"], "| passRate=", row["passRate"])
    elif sys.argv[1] == "--preview-root":
        root = sys.argv[2]
        bench = sys.argv[3]
        _, kept = load_gemini_root(root)
        c = compute_cell(kept, bench)
        print(json.dumps({
            "tasks": c["tasks"],
            "runs_paired": c["clients"]["raw"]["all"]["runs"],
            "passRate": [round(c["clients"]["raw"]["all"]["pass"]*100, 1), round(c["clients"]["flong-next"]["all"]["pass"]*100, 1)],
            "costPerRun_cents": [round(c["clients"]["raw"]["all"]["cost"]*100, 2), round(c["clients"]["flong-next"]["all"]["cost"]*100, 2)],
            "costPerPass_cents": [round(c["clients"]["raw"]["all"]["costPerSuccess"]*100, 2), round(c["clients"]["flong-next"]["all"]["costPerSuccess"]*100, 2)],
            "run_pct": pct1(c["run_ratio"]["point"]),
            "run_ci": [pct1(c["run_ratio"]["lo95"]), pct1(c["run_ratio"]["hi95"])],
            "run_p": round(c["run_ratio"]["p"], 4),
            "pass_pct": pct1(c["pass_ratio"]["point"]),
            "pass_ci": [pct1(c["pass_ratio"]["lo95"]), pct1(c["pass_ratio"]["hi95"])],
            "pass_p": round(c["pass_ratio"]["p"], 4),
            "by_kind": c["by_kind"],
        }, indent=2))
