"""Draws the report's figures from the raw results, in light and dark versions.

    python src/figures.py        # needs matplotlib and numpy

Writes report/figures/<name>.svg and <name>-dark.svg. Intervals are 95%
bootstraps that resample whole tasks, because episodes of one task are not
independent.
"""

import json
import random
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "report" / "figures"
OUT.mkdir(parents=True, exist_ok=True)

SETUPS = ["A", "B", "C", "D", "E", "F", "H", "I", "PB", "PC", "PH", "PI"]
LABEL = {
    "A": "A  tool calls", "B": "B  TS, JSON Schema", "C": "C  TS, flong before", "D": "D  C + tsc",
    "E": "E  D + JSON Schema", "F": "F  D, no escapes", "H": "H  TS, flong documented", "I": "I  H + tsc, no escapes",
    "PB": "PB  Py, JSON Schema", "PC": "PC  Py, flong before", "PH": "PH  Py, flong documented", "PI": "PI  PH + mypy --strict",
}
SUITES = [("standard", "Conventional API"), ("hard", "Unfamiliar API")]

THEMES = {
    "light": {"surface": "#ffffff", "text": "#191919", "muted": "#666666", "grid": "#e6e6e6",
              "series": ["#257de0", "#f47230", "#00b894"],
              "outcomes": ["#008a17", "#257de0", "#f2a600", "#6a4ce2", "#ec4647"], "ramp": ["#ffffff", "#257de0"]},
    "dark": {"surface": "#191919", "text": "#efefef", "muted": "#9c9c9c", "grid": "#333333",
             "series": ["#338ced", "#e76624", "#00a888"],
             "outcomes": ["#0aac23", "#338ced", "#d28e05", "#9887ef", "#eb6263"], "ramp": ["#191919", "#338ced"]},
}


def load(file):
    return [json.loads(line) for line in (ROOT / "results" / file).read_text().splitlines() if line.strip()]


RUNS = {"standard": load("runs.jsonl"), "hard": load("runs-hard.jsonl")}
SUMMARY = json.loads((ROOT / "results" / "summary.json").read_text())


def invalid(r):
    return r["invalidArgs"] + r["unknownTool"] + r.get("clientRefusals", 0)


def clustered_mean(rows, value, draws=2000, seed=7):
    """Mean of value over rows, with a 95% interval from resampling tasks."""
    tasks = {}
    for r in rows:
        tasks.setdefault(r["task"], []).append(value(r))
    groups = list(tasks.values())
    total = sum(sum(g) for g in groups) / sum(len(g) for g in groups)
    rng, boots = random.Random(seed), []
    for _ in range(draws):
        sample = [groups[rng.randrange(len(groups))] for _ in groups]
        boots.append(sum(sum(g) for g in sample) / sum(len(g) for g in sample))
    boots.sort()
    return total, boots[int(0.025 * draws)], boots[int(0.975 * draws) - 1]


def style(ax, theme):
    t = THEMES[theme]
    ax.set_facecolor(t["surface"])
    for side in ("top", "right", "left"):
        ax.spines[side].set_visible(False)
    ax.spines["bottom"].set_color(t["grid"])
    ax.tick_params(colors=t["muted"], labelsize=9, length=0)
    ax.xaxis.grid(True, color=t["grid"], linewidth=1)
    ax.set_axisbelow(True)


def figure(width, height, theme, cols=1):
    fig, axes = plt.subplots(1, cols, figsize=(width, height), squeeze=False)
    fig.patch.set_facecolor(THEMES[theme]["surface"])
    plt.rcParams.update({"font.family": "DejaVu Sans", "svg.fonttype": "none"})
    return fig, axes[0]


def save(fig, name, theme):
    fig.savefig(OUT / (f"{name}.svg" if theme == "light" else f"{name}-dark.svg"), facecolor=fig.get_facecolor(), bbox_inches="tight")
    plt.close(fig)


def legend(fig, theme, handles, labels, y=1.0):
    t = THEMES[theme]
    leg = fig.legend(handles, labels, loc="upper left", bbox_to_anchor=(0.0, y), ncol=len(labels), frameon=False, fontsize=9, handlelength=1.2)
    for text in leg.get_texts():
        text.set_color(t["text"])


def invalid_calls(theme):
    """Figure 1: invalid calls per episode, per setup and API."""
    t = THEMES[theme]
    fig, (ax,) = figure(7.2, 5.2, theme)
    style(ax, theme)
    rows = list(reversed(SETUPS))
    for j, (suite, _) in enumerate(SUITES):
        for i, s in enumerate(rows):
            m, lo, hi = clustered_mean([r for r in RUNS[suite] if r["setup"] == s], invalid)
            y = i + (0.18 if j == 0 else -0.18)
            ax.barh(y, m, height=0.32, color=t["series"][j], zorder=2)
            ax.plot([lo, hi], [y, y], color=t["text"], linewidth=1, zorder=3)
            if m > 0:
                ax.text(max(hi, m) + 0.012, y, f"{m:.2f}", va="center", fontsize=8, color=t["muted"])
    ax.set_yticks(range(len(rows)), [LABEL[s] for s in rows], color=t["text"], fontsize=9)
    ax.set_xlim(0, 0.9)
    ax.set_xlabel("Invalid calls per episode (95% interval, tasks resampled)", color=t["muted"], fontsize=9)
    handles = [plt.Rectangle((0, 0), 1, 1, color=c) for c in t["series"][:2]]
    legend(fig, theme, handles, [name for _, name in SUITES], y=1.03)
    save(fig, "fig1-invalid-calls", theme)


def cost_vs_invalid(theme):
    """Figure 2: cost per episode against invalid calls per episode."""
    t = THEMES[theme]
    fig, axes = figure(9.0, 3.9, theme, cols=2)
    kinds = {"A": 2, "PB": 1, "PC": 1, "PH": 1, "PI": 1}
    for ax, (suite, name) in zip(axes, SUITES):
        style(ax, theme)
        ax.yaxis.grid(True, color=t["grid"], linewidth=1)
        points = []
        for s in SETUPS:
            xs = [r for r in RUNS[suite] if r["setup"] == s]
            points.append((s, sum(r["costUsd"] for r in xs) / len(xs) * 1000, sum(invalid(r) for r in xs) / len(xs)))
        # Points bunched near zero get their labels stacked above them, joined by a leader line.
        low = sorted((p for p in points if p[2] < 0.1), key=lambda p: p[1])
        high = sorted((p for p in points if p[2] >= 0.1), key=lambda p: p[1])
        lift = {**{p[0]: 0.08 + 0.045 * i for i, p in enumerate(low)}, **{p[0]: 0.04 + 0.035 * i for i, p in enumerate(high)}}
        for s, cost, bad in points:
            color = t["series"][kinds.get(s, 0)]
            ax.scatter([cost], [bad], s=46, color=color, edgecolors=t["surface"], linewidths=2, zorder=3)
            if s in lift:
                ax.annotate(s, (cost, bad), xytext=(cost, bad + lift[s]), textcoords="data", fontsize=8, color=t["text"], ha="center",
                            arrowprops={"arrowstyle": "-", "color": t["muted"], "linewidth": 0.6})
            else:
                ax.annotate(s, (cost, bad), xytext=(6, 4), textcoords="offset points", fontsize=8, color=t["text"])
        ax.set_title(name, color=t["text"], fontsize=10, loc="left")
        ax.set_xlabel("Cost per episode (thousandths of a dollar)", color=t["muted"], fontsize=9)
        ax.set_xlim(0, 25)
        ax.set_ylim(-0.05, 0.75)
    axes[0].set_ylabel("Invalid calls per episode", color=t["muted"], fontsize=9)
    handles = [plt.Line2D([], [], marker="o", linestyle="", markersize=7, color=c) for c in t["series"]]
    legend(fig, theme, handles, ["TypeScript code mode", "Python code mode", "Tool calls"], y=1.08)
    fig.tight_layout()
    save(fig, "fig2-cost-vs-invalid", theme)


def per_task(theme):
    """Figure 3: where invalid calls happen, per task."""
    t = THEMES[theme]
    shown = ["B", "C", "D", "H", "PB", "PC", "PH"]
    tasks = [x["task"] for x in SUMMARY["runs"]["standard"]["invalidByTask"]]
    fig, axes = figure(9.4, 6.2, theme, cols=2)
    from matplotlib.colors import LinearSegmentedColormap
    cmap = LinearSegmentedColormap.from_list("ramp", t["ramp"])
    for ax, (suite, name) in zip(axes, SUITES):
        by = {x["task"]: x for x in SUMMARY["runs"][suite]["invalidByTask"]}
        grid = [[by[task].get(s, 0) for s in shown] for task in tasks]
        ax.imshow(grid, cmap=cmap, vmin=0, vmax=1.2, aspect="auto")
        for i, row in enumerate(grid):
            for j, v in enumerate(row):
                if v > 0:
                    ax.text(j, i, f"{v:.1f}", ha="center", va="center", fontsize=7, color=t["surface"] if v > 0.6 else t["text"])
        ax.set_xticks(range(len(shown)), shown, color=t["text"], fontsize=9)
        ax.set_yticks(range(len(tasks)), tasks if ax is axes[0] else [], color=t["text"], fontsize=8)
        ax.tick_params(length=0)
        for side in ax.spines.values():
            side.set_visible(False)
        ax.set_title(name, color=t["text"], fontsize=10, loc="left")
    fig.text(0.0, -0.01, "Cells: invalid calls per episode (9 episodes each). Blank: none.", color=t["muted"], fontsize=8)
    fig.tight_layout()
    save(fig, "fig3-per-task", theme)


PAIRS = [("C", "H", "Documented client, TS (H − C)"), ("F", "I", "Documented client, TS, gated (I − F)"),
         ("PC", "PH", "Documented client, Python (PH − PC)"), ("B", "H", "flong vs JSON Schema, TS (H − B)"),
         ("PB", "PH", "flong vs JSON Schema, Python (PH − PB)"), ("C", "D", "tsc gate (D − C)"),
         ("H", "I", "tsc gate on documented client (I − H)"), ("PH", "PI", "mypy --strict gate (PI − PH)")]


def forest(theme):
    """Figure 4: paired effects with task-clustered intervals."""
    t = THEMES[theme]
    fig, axes = figure(9.6, 5.0, theme, cols=2)
    for ax, (metric, title, scale) in zip(axes, [("badCalls", "Change in invalid calls per episode", 1), ("cost", "Change in cost per episode (% of the first setup)", None)]):
        style(ax, theme)
        ax.axvline(0, color=t["muted"], linewidth=1)
        for k, (a, b, label) in enumerate(reversed(PAIRS)):
            for j, (suite, _) in enumerate(SUITES):
                d = next(x for x in SUMMARY["runs"][suite]["diffs"] if x["a"] == a and x["b"] == b)[metric]
                base = d["meanA"] if scale is None else 1
                f = (lambda v: v / base * 100) if scale is None else (lambda v: v)
                y = k + (0.16 if j == 0 else -0.16)
                ax.plot([f(d["clusterLo"]), f(d["clusterHi"])], [y, y], color=t["series"][j], linewidth=2, solid_capstyle="round")
                ax.scatter([f(d["mean"])], [y], s=36, color=t["series"][j], edgecolors=t["surface"], linewidths=2, zorder=3)
        ax.set_yticks(range(len(PAIRS)), [p[2] for p in reversed(PAIRS)] if ax is axes[0] else [], color=t["text"], fontsize=9)
        ax.set_title(title, color=t["text"], fontsize=10, loc="left")
    handles = [plt.Line2D([], [], color=c, linewidth=2, marker="o", markersize=6) for c in t["series"][:2]]
    legend(fig, theme, handles, [name for _, name in SUITES], y=1.06)
    fig.tight_layout()
    save(fig, "fig4-paired-effects", theme)


def injected(theme):
    """Figure 5: where injected mistakes surface, without and with the type check."""
    t = THEMES[theme]
    order = [("caught_by_checker", "Caught by tsc"), ("rejected_by_server", "Rejected by the server"), ("crashed", "Program crashed"),
             ("latent", "Latent (wrong past page one)"), ("silent_wrong", "Silently wrong")]
    families = {}
    for suite in ("standard", "hard"):
        for row in SUMMARY["mutation"][suite]["rows"]:
            if row["unchecked"] == "benign":
                continue
            entry = families.setdefault(row["family_label"], {"unchecked": {}, "checked": {}, "control": row["control"] == "yes"})
            for side in ("unchecked", "checked"):
                entry[side][row[side]] = entry[side].get(row[side], 0) + 1
    names = [n for n, e in families.items() if not e["control"]] + [n for n, e in families.items() if e["control"]]
    fig, (ax,) = figure(8.6, 5.4, theme)
    style(ax, theme)
    rows = []
    for name in names:
        rows += [(name, "checked"), (name, "unchecked")]
    rows.reverse()
    for i, (name, side) in enumerate(rows):
        left = 0
        for k, (key, _) in enumerate(order):
            v = families[name][side].get(key, 0)
            if v:
                ax.barh(i, v - 0.6, left=left, height=0.7, color=t["outcomes"][k], zorder=2)
                left += v
        ax.text(left + 1.5, i, f"{side}", va="center", fontsize=7, color=t["muted"])
    ax.set_yticks(range(len(rows)), [name if side == "unchecked" else "" for name, side in rows], color=t["text"], fontsize=9)
    ax.set_xlabel("Injected mistakes that changed the outcome, both APIs", color=t["muted"], fontsize=9)
    handles = [plt.Rectangle((0, 0), 1, 1, color=c) for c in t["outcomes"]]
    legend(fig, theme, handles, [label for _, label in order], y=1.04)
    save(fig, "fig5-injected-mistakes", theme)


TURNS = json.loads((ROOT / "results" / "turns.json").read_text())


def cost_parts(theme):
    """Figure 6: what an episode's cost is spent on, from src/turns.mts."""
    t = THEMES[theme]
    setups = ["B", "C", "H", "PC", "PH"]
    parts = ["One program and the answer", "Recovery turns (after an error)", "Exploration turns (after a read-only success)"]
    fig, axes = figure(7.6, 3.0, theme, cols=2)
    rows = list(reversed(setups))
    for ax, (suite, name) in zip(axes, SUITES):
        style(ax, theme)
        for i, s in enumerate(rows):
            r = next(r for r in TURNS["rows"] if r["suite"] == suite and r["setup"] == s)
            cost = r["cost"] * 1000
            values = [cost * (1 - r["share"]["recovery"] - r["share"]["exploration"]), cost * r["share"]["recovery"], cost * r["share"]["exploration"]]
            left = 0
            for k, v in enumerate(values):
                ax.barh(i, v, left=left, height=0.62, color=t["series"][k], edgecolor=t["surface"], linewidth=1.5, zorder=2)
                left += v
            ax.text(left + 0.15, i, f"${cost / 1000:.4f}", va="center", fontsize=8, color=t["muted"])
        ax.set_title(name, color=t["text"], fontsize=10, loc="left")
        ax.set_xlim(0, 15.5)
        ax.set_yticks(range(len(rows)), [LABEL[s] for s in rows] if suite == "standard" else [""] * len(rows), color=t["text"], fontsize=9)
        ax.set_xlabel("Cost per episode, thousandths of a dollar", color=t["muted"], fontsize=9)
    handles = [plt.Rectangle((0, 0), 1, 1, color=c) for c in t["series"]]
    legend(fig, theme, handles, parts, y=1.1)
    save(fig, "fig6-cost-parts", theme)


for theme in THEMES:
    invalid_calls(theme)
    cost_vs_invalid(theme)
    per_task(theme)
    forest(theme)
    injected(theme)
    cost_parts(theme)
print("wrote", sorted(p.name for p in OUT.iterdir()))
