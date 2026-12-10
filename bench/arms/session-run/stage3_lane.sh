#!/bin/sh
# Stage 3 on Haiku, one lane: tasks no other lane holds (a task's work folder is named for the task), each segment
# behind a session relay of its own, one after the other.
#
#   clients   code mode and flong, five runs of each task: two at low effort, one at medium, two at high
#   tools     native tools, one run of each task at medium
#
# A start runs what is left of each segment: nothing twice, an episode recorded as a harness error again, and an
# episode that was thrown away again (<root>/<lane>/again-<segment>.jsonl, written by stage3_thrown.py). The relay
# is given each episode's effort in order and refuses one whose session was started at another level.
#
#   stage3_lane.sh <root> <lane> <task>,<task>,... <pass>         <pass> names this start's relay folders
#   stage3_lane.sh <root> <lane> <task>,<task>,... <pass> plan    prints "<segment> <relay folder> <efforts>", runs nothing
root=$1; lane=$2; tasks=$3; pass=$4; mode=$5
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
export FLONG_NEXT=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/study-build/cli/target/release/flong
unset ARMS_PROMPT
mkdir -p "$root/$lane"
for segment in clients tools; do
  case $segment in
    clients) set -- --arms raw,flong-next --reps 5 --effort low,high,medium,low,high ;;
    tools)   set -- --arms tools --reps 1 --effort medium ;;
  esac
  job="--bench mcpmark --tasks $tasks --models claude-haiku-5-5 $* --out $root/$lane/out-$segment"
  [ -f "$root/$lane/again-$segment.jsonl" ] && job="$job --again $root/$lane/again-$segment.jsonl"
  plan=$(node src/run.mts $job --plan 2>&1) || { echo "$plan" >&2; exit 1; }
  efforts=$(echo "$plan" | sed -n 's/^{"plan":.*"effort":"\([a-z]*\)"}}$/\1/p' | paste -sd, -)
  relay="$root/$lane/relay-$pass-$segment"
  if [ "$mode" = plan ]; then echo "$segment $relay $efforts"; continue; fi
  [ -n "$efforts" ] || continue
  RELAY_EFFORTS=$efforts node src/session-relay.mts run "$relay" $job > "$root/$lane/$pass-$segment.log" 2>&1
done
[ "$mode" = plan ] || echo "lane $lane has ended"
