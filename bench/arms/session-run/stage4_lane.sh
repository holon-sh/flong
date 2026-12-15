#!/bin/sh
# Stage 4, one lane: the root's model (<root>/model, written by stage4_lanes.py) runs each of the lane's tasks once
# with code mode and once with flong at each reasoning effort <root>/efforts lists (medium if there is no such file),
# behind one session relay; with <root>/arms, the clients it names in place of raw,flong-next. No native-tools run. An l.. lane
# holds MCPMark tasks; an a.. lane holds MCP-Atlas tasks, whose answers sessions grade afterwards
# (ATLAS_DEFER_JUDGE=1, as stage3_atlas_lane.sh).
#
# A start runs what is left of the tasks it is given: nothing twice, an episode recorded as a harness error again,
# and an episode that was thrown away again (<root>/<lane>/again-clients.jsonl, written by stage4_thrown.py).
#
#   stage4_lane.sh <root> <lane> <task>,<task>,... <pass>         <pass> names this start's relay folder
#   stage4_lane.sh <root> <lane> <task>,<task>,... <pass> plan    prints "clients <relay folder> <efforts>", runs nothing
root=$1; lane=$2; tasks=$3; pass=$4; mode=$5
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
model=$(cat "$root/model" 2>/dev/null)
case $model in
  claude-haiku-5-5|claude-sonnet-5-5|claude-opus-5-5) ;;
  *) echo "$root/model names no stage 4 model: run stage4_lanes.py first" >&2; exit 1 ;;
esac
case $lane in
  l*) bench=mcpmark; export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark ;;
  a*) bench=atlas; export ATLAS_DEFER_JUDGE=1; unset ATLAS_JUDGE
      # Haiku's MCP-Atlas records carry the commit that holds the session judge; so do these.
      [ "$mode" = plan ] || [ -f src/judge-session.mts ] || { echo "MCP-Atlas runs on the commit that holds the session judge, and this checkout is before it" >&2; exit 1; } ;;
  *) echo "lane $lane is neither an MCPMark lane (l..) nor an MCP-Atlas lane (a..)" >&2; exit 1 ;;
esac
export FLONG_NEXT=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/study-build/cli/target/release/flong
unset ARMS_PROMPT
levels=$(cat "$root/efforts" 2>/dev/null || echo medium)
reps=$(echo "$levels" | tr ',' '\n' | wc -l | tr -d ' ')
arms=$(cat "$root/arms" 2>/dev/null || echo raw,flong-next)
mkdir -p "$root/$lane"
job="--bench $bench --tasks $tasks --models $model --arms $arms --reps $reps --effort $levels --out $root/$lane/out-clients"
[ -f "$root/$lane/again-clients.jsonl" ] && job="$job --again $root/$lane/again-clients.jsonl"
plan=$(node src/run.mts $job --plan 2>&1) || { echo "$plan" >&2; exit 1; }
efforts=$(echo "$plan" | sed -n 's/^{"plan":.*"effort":"\([a-z]*\)"}}$/\1/p' | paste -sd, -)
relay="$root/$lane/relay-$pass-clients"
if [ "$mode" = plan ]; then
  [ -n "$efforts" ] && echo "clients $relay $efforts"
  exit 0
fi
[ -n "$efforts" ] && RELAY_EFFORTS=$efforts node src/session-relay.mts run "$relay" $job > "$root/$lane/$pass-clients.log" 2>&1
echo "lane $lane has ended"
