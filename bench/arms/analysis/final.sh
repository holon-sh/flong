#!/bin/bash
# The paper's analyses with one grader: every MCP-Atlas answer takes the grade of the judge files below (MCP-Atlas's
# own judge, Gemini 3.1 Pro at temperature 0); MCPMark is graded by its own scripts as recorded. No API calls.
#
#   bash analysis/final.sh <out_dir>        (run from bench/arms or anywhere; paths are relative to bench/arms)
#
# Each experiment's regraded results go to <out_dir>/eN (and eN-all before complete groups), its analyses to
# <out_dir>/eN-*.txt and .json. An experiment whose judge file is missing is skipped. PY runs the analyses; FIGPY the
# figure (it needs matplotlib and LaTeX).
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=$(realpath -m "${1:?usage: final.sh <out_dir>}")
J1=${J1:-results/pilot-v7/judge-mcpatlas.jsonl}    # E1: pilot 7 and its Opus cells
J2=${J2:-results/pilot-v9/judge-mcpatlas.jsonl}    # E2: the main run
J3=${J3:-results/pilot-v10/judge-mcpatlas.jsonl}   # E3: pilot 10
J4=${J4:-results/pilot-v11/judge-mcpatlas.jsonl}   # E4: pilot 11
PY=${PY:-python3}
FIGPY=${FIGPY:-python3}
mkdir -p "$OUT"

# Runs one analysis, writing its output to <out_dir>/<name>.txt; stops the script if it fails.
run() { local name=$1; shift; if ! "$@" > "$OUT/$name.txt" 2>&1; then echo "failed: $name"; tail -20 "$OUT/$name.txt"; exit 1; fi; echo "  $name"; }
# Regraded copy, then complete groups (every arm a model ran was scored), as the main run's analysis did.
regrade() { local e=$1 judge=$2; shift 2; rm -rf "$OUT/$e-all" "$OUT/$e"; run "$e-regrade" $PY analysis/regrade.py "$OUT/$e-all" "$judge" "$@"; run "$e-groups" $PY analysis/complete_groups.py "$OUT/$e-all" "$OUT/$e"; }
pending() { grep -l '"pending": *true' "$@" 2>/dev/null | head -1; }

if [ -f "$J1" ]; then
  echo "E1"
  # Pilot 7 recorded the flat price only; it ran before complete groups mattered (every group is complete).
  rm -rf "$OUT/e1"; run e1-regrade $PY analysis/regrade.py "$OUT/e1" "$J1" results/pilot-v7 results/pilot-v7-opus
  run e1-compare $PY analysis/compare.py "$OUT/e1" --json "$OUT/e1-compare.json"
  run e1-sensitivity $PY analysis/sensitivity.py "$OUT/e1" --cost costUsd --json "$OUT/e1-sensitivity.json"
  run e1-judges $PY analysis/judge_sensitivity.py results/pilot-v7,results/pilot-v7-opus "$J1" --cost costUsd --pair raw,flong --pair tools,flong --json "$OUT/e1-judges.json"
  run e1-figure $FIGPY analysis/fig_cost.py "$OUT/e1-compare.json" "$OUT/fig-cost.pdf"
else echo "E1 skipped: $J1 missing"; fi

if [ -f "$J2" ]; then
  echo "E2"
  regrade e2 "$J2" results/pilot-v9
  run e2-compare $PY analysis/compare.py "$OUT/e2" --cost costUsdTiered --json "$OUT/e2-compare.json"
  run e2-sensitivity $PY analysis/sensitivity.py "$OUT/e2" --json "$OUT/e2-sensitivity.json"
  run e2-prefix $PY analysis/prefix_sensitivity.py "$OUT/e2" --json "$OUT/e2-prefix.json"
  run e2-judges $PY analysis/judge_sensitivity.py results/pilot-v9 "$J2" --pair raw,flong --json "$OUT/e2-judges.json"
else echo "E2 skipped: $J2 missing"; fi

for e in e3 e4; do
  if [ $e = e3 ]; then J=$J3; ROOT=results/pilot-v10; else J=$J4; ROOT=results/pilot-v11; fi
  if [ ! -f "$J" ]; then echo "${e^^} skipped: $J missing"; continue; fi
  if [ -n "$(pending $ROOT/*/runs.jsonl)" ]; then echo "${e^^} skipped: $ROOT has answers the first judge has not graded (run src/judge-batch.mts)"; continue; fi
  echo "${e^^}"
  regrade $e "$J" $ROOT
  run $e-compare $PY analysis/compare.py "$OUT/$e" --cost costUsdTiered --json "$OUT/$e-compare.json"
  run $e-sensitivity $PY analysis/sensitivity.py "$OUT/$e" --pair raw,flong-next --json "$OUT/$e-sensitivity.json"
  run $e-prefix $PY analysis/prefix_sensitivity.py "$OUT/$e" --json "$OUT/$e-prefix.json"
  run $e-why-fail $PY analysis/why_fail.py "$OUT/$e-fails.jsonl" "$OUT/$e"
  run $e-failures $PY analysis/fail_taxonomy.py "$OUT/$e-fails.jsonl" "$OUT/$e" --json "$OUT/$e-failures.json"
  run $e-judges $PY analysis/judge_sensitivity.py $ROOT "$J" --pair raw,flong-next --pair raw,flong --pair raw,flong-next-full --pair tools,flong-next --json "$OUT/$e-judges.json"
done
echo "done: $OUT"
