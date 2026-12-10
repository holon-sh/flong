#!/bin/sh
# Stage 3 on Haiku, one lane of MCP-Atlas tasks: the segments, runs and effort levels of stage3_lane.sh, on
# MCP-Atlas with each task's own tools. No answer is graded as its episode ends (ATLAS_DEFER_JUDGE=1): there is no
# API to grade with, and sessions judge the answers afterwards (judge_args.py, judge_start.sh, judge_apply.py).
#
#   stage3_atlas_lane.sh <root> <lane> <task>,<task>,... <pass>         <pass> names this start's relay folders
#   stage3_atlas_lane.sh <root> <lane> <task>,<task>,... <pass> plan    prints "<segment> <relay folder> <efforts>", runs nothing
root=$1; lane=$2; tasks=$3; pass=$4; mode=$5
cd "$(dirname "$0")/.." || exit 1
export FLONG_NEXT=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/study-build/cli/target/release/flong
export ATLAS_DEFER_JUDGE=1
unset ARMS_PROMPT ATLAS_JUDGE
mkdir -p "$root/$lane"
for segment in clients tools; do
  case $segment in
    clients) set -- --arms raw,flong-next --reps 5 --effort low,high,medium,low,high ;;
    tools)   set -- --arms tools --reps 1 --effort medium ;;
  esac
  job="--bench atlas --tasks $tasks --models claude-haiku-5-5 $* --out $root/$lane/out-$segment"
  [ -f "$root/$lane/again-$segment.jsonl" ] && job="$job --again $root/$lane/again-$segment.jsonl"
  plan=$(node src/run.mts $job --plan 2>&1) || { echo "$plan" >&2; exit 1; }
  efforts=$(echo "$plan" | sed -n 's/^{"plan":.*"effort":"\([a-z]*\)"}}$/\1/p' | paste -sd, -)
  relay="$root/$lane/relay-$pass-$segment"
  if [ "$mode" = plan ]; then echo "$segment $relay $efforts"; continue; fi
  [ -n "$efforts" ] || continue
  RELAY_EFFORTS=$efforts node src/session-relay.mts run "$relay" $job > "$root/$lane/$pass-$segment.log" 2>&1
done
[ "$mode" = plan ] || echo "lane $lane has ended"
