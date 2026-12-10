#!/bin/sh
# As start_lanes.sh, with the clients named per lane: used to run chosen episodes again.
#
#   start_lanes_arms.sh <root> <lanes file>      lanes file: one line per lane, "<name> <clients> <task>,<task>,..."
S=/private/tmp/claude-501/s/578564358864/scratchpad
root=$1
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
export FLONG_NEXT=$S/flong-pilot/cli/target/release/flong
export ARMS_PROMPT=pilot11
mkdir -p "$root"
while read -r name arms tasks; do
  [ -n "$name" ] || continue
  mkdir -p "$root/$name"
  node src/session-relay.mts run "$root/$name/relay" --bench mcpmark --tasks "$tasks" --models claude-haiku-5-5 --arms "$arms" --out "$root/$name/out" > "$root/$name.log" 2>&1 &
done < "$2"
wait
echo "all runners have ended"
