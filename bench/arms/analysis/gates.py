"""Pilot 11's gates (pilots/pilot11-plan.md): pipeline and cost only, never outcomes. Per set, model and arm:
episodes, harness errors, mean cost per episode against an estimate, and the first request's cache reads as a share
of its prompt (the prompt-cache design: under 5% in every arm).

    python analysis/gates.py results/<run> [--estimate model:arm:set=usd ...]
"""
import collections, json, os, sys

root = sys.argv[1].rstrip("/")
est = dict((k, float(v)) for k, v in (a.split("=") for a in sys.argv[2:] if "=" in a))
for bench in ("mcpmark", "atlas-all"):
    p = f"{root}/{bench}/runs.jsonl"
    if not os.path.exists(p): continue
    by = collections.defaultdict(list)
    for r in map(json.loads, open(p)): by[(r["model"], r["arm"])].append(r)
    for (m, a), rs in sorted(by.items()):
        ok = [r for r in rs if not r.get("harnessError")]
        first = [r["perTurn"][0] for r in ok if r.get("perTurn")]
        share = sum(f[1] for f in first) / max(1, sum(f[0] + f[1] + f[2] for f in first))
        cost = sum(r.get("costUsdTiered", r["costUsd"]) for r in ok) / max(1, len(ok))
        e = est.get(f"{m.split('-')[1]}:{a}:{bench}")
        print(f"{bench:9s} {m.split('-')[1]:7s} {a:16s} episodes {len(rs):4d} harness errors {len(rs) - len(ok):3d}"
              f" ({100 * (len(rs) - len(ok)) / max(1, len(rs)):.1f}%)  $/episode {cost:.4f}"
              + (f" (estimate {e:.4f}, {100 * (cost / e - 1):+.0f}%)" if e else "")
              + f"  first-request cache reads {100 * share:.1f}% of its prompt")
