"""The paper's cost figure: flong's cost relative to raw JSON and to native tools, per set and model, from a
compare.py JSON of pilot 7 (merged with its Opus cells). Dots: each task's cost ratio over its runs. Bar: cost per
successful run, pooled, with its 95% interval. Needs matplotlib and a LaTeX install (text is set with usetex).

    python analysis/fig_cost.py compare.json out/fig-cost.pdf
"""
import json, random, sys
import matplotlib
matplotlib.use("pdf")
import matplotlib.pyplot as plt

cmp, out = json.load(open(sys.argv[1])), sys.argv[2]
INK, QUIET, GREY = "#1f1f1f", "#5f5f5f", "#9b9b96"
BLUE = "#257de0"
plt.rcParams.update({"text.usetex": True, "text.latex.preamble": r"\usepackage{lmodern}\usepackage[T1]{fontenc}", "font.family": "serif", "font.size": 8.5,
                     "axes.edgecolor": QUIET, "axes.labelcolor": INK, "xtick.color": QUIET, "ytick.color": INK,
                     "axes.spines.top": False, "axes.spines.right": False})
CELLS = [("mcpmark|claude-haiku-5-5", "MCPMark, Haiku"), ("mcpmark|claude-sonnet-5-5", "MCPMark, Sonnet"), ("mcpmark|claude-opus-5-5", "MCPMark, Opus"),
         ("atlas-all|claude-haiku-5-5", "MCP-Atlas, all servers, Haiku"), ("atlas-all|claude-sonnet-5-5", "MCP-Atlas, all servers, Sonnet"),
         ("atlas-all|claude-opus-5-5", "MCP-Atlas, all servers, Opus"), ("atlas|claude-haiku-5-5", "MCP-Atlas, each task's tools, Haiku")]

fig, axes = plt.subplots(1, 2, figsize=(6.5, 3.8), sharey=True)
for ax, pair, lim, ticks in ((axes[0], "flong vs raw", (0.4, 2.5), [0.5, 1, 2]), (axes[1], "flong vs tools", (0.04, 2.5), [0.05, 0.1, 0.25, 0.5, 1, 2])):
    rng = random.Random(3)
    for i, (key, _) in enumerate(CELLS):
        c = cmp[key]["pairs"][pair]
        xs = list(c["per_task"].values())
        ax.scatter(xs, [i + rng.uniform(-0.22, 0.22) for _ in xs], s=7, color=GREY, lw=0, alpha=0.8, zorder=2)
        est, lo, hi = (1 + v for v in c["per_success"][:3])
        ax.plot([lo, hi], [i, i], color=BLUE, lw=2.2, solid_capstyle="round", zorder=3)
        ax.plot([est], [i], "o", ms=5, color=BLUE, mec="white", mew=1, zorder=4)
        ax.text(lim[1] * 0.97, i - 0.32, f"${100 * (est - 1):+.0f}$\\%", ha="right", va="center", fontsize=7.5, color=INK)
    ax.axvline(1, color=QUIET, lw=0.8, ls=(0, (3, 2)), zorder=1)
    ax.set_xscale("log"); ax.set_xlim(*lim); ax.set_xticks(ticks); ax.set_xticklabels([f"{t:g}$\\times$" for t in ticks]); ax.minorticks_off()
    ax.set_ylim(len(CELLS) - 0.5, -0.6); ax.tick_params(axis="y", length=0)
    ax.set_xlabel(r"flong cost $\div$ " + ("raw JSON" if "raw" in pair else "native tools") + " cost (log scale)", fontsize=8, color=QUIET)
    ax.set_title(r"\textbf{flong vs " + ("raw JSON" if "raw" in pair else "native tools") + "}", loc="left", fontsize=8.5, color=INK)
axes[0].set_yticks(range(len(CELLS))); axes[0].set_yticklabels([n for _, n in CELLS], fontsize=7.5)
fig.tight_layout(w_pad=1.5)
fig.savefig(out)
print(f"wrote {out}")
