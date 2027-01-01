#!/bin/sh
# Start one runner per lane, each behind its own session relay: Haiku, both clients, pilot 11's flong build and
# pilot 11's prompt wording. A lane's episodes run one after another and are answered by one session each.
#
#   start_lanes.sh <root> <lanes file>      lanes file: one line per lane, "<name> <task>,<task>,..."
S=/private/tmp/claude-501/s/578564358864/scratchpad
root=$1
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
export FLONG_NEXT=$S/flong-pilot/cli/target/release/flong
export ARMS_PROMPT=pilot11
mkdir -p "$root"
while read -r name tasks; do
  [ -n "$name" ] || continue
  mkdir -p "$root/$name"
  node src/session-relay.mts run "$root/$name/relay" --bench mcpmark --tasks "$tasks" --models claude-haiku-5-5 --arms raw,flong-next --out "$root/$name/out" > "$root/$name.log" 2>&1 &
done < "$2"
wait
echo "all runners have ended"
