#!/bin/sh
# One lane of the Gemini 4 stand-in experiment (Hydrogen, Neon, Carbon) on MCPMark (l..) or MCP-Atlas (a..).
#
#   gemini_lane.sh <root> <lane> <task>,<task>,... <pass>         <pass> names this start's relay folder
#   gemini_lane.sh <root> <lane> <task>,<task>,... <pass> plan    prints "clients <relay folder> <efforts>", runs nothing
root=$1; lane=$2; tasks=$3; pass=$4; mode=$5
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/.." || exit 1
model=$(cat "$root/model" 2>/dev/null)
case $model in
  gemini-4-hydrogen|gemini-4-neon|gemini-4-carbon) ;;
  *) echo "$root/model names no Gemini 4 model: run gemini_setup.py first" >&2; exit 1 ;;
esac
case $lane in
  l*) bench=mcpmark; export MCPMARK_ROOT=${MCPMARK_ROOT:-/Users/hughhan/src/eval-sys/mcpmark} ;;
  a*) bench=atlas; export ATLAS_DEFER_JUDGE=1; export ATLAS_JUDGE=${ATLAS_JUDGE:-gemini-4-neon}
      [ "$mode" = plan ] || [ -f src/judge-session.mts ] || { echo "judge-session.mts missing" >&2; exit 1; } ;;
  *) echo "lane $lane is neither an MCPMark lane (l..) nor an MCP-Atlas lane (a..)" >&2; exit 1 ;;
esac
if [ -z "${FLONG_NEXT:-}" ]; then
  echo "FLONG_NEXT must point to the compiled flong release binary" >&2
  exit 1
fi
export FLONG_NEXT
unset ARMS_PROMPT
levels=$(cat "$root/efforts" 2>/dev/null || echo low,medium,high)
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
[ -n "$efforts" ] && RELAY_PATIENCE_S=${RELAY_PATIENCE_S:-900} RELAY_EFFORTS=$efforts node src/session-relay.mts run "$relay" $job > "$root/$lane/$pass-clients.log" 2>&1
echo "lane $lane has ended"
