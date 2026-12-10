#!/bin/sh
# Run again the three bridge episodes that ended as harness errors, each in a lane of its own:
#   l14  postgres/employees/executive_dashboard_automation, both clients (set-up failed: database name taken)
#   l15  postgres/chinook/customer_data_migration, flong only (no session answered request 61 in time)
#
#   rerun_lost.sh <root>
S=/private/tmp/claude-501/s/578564358864/scratchpad
root=$1
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
export FLONG_NEXT=$S/flong-pilot/cli/target/release/flong
export ARMS_PROMPT=pilot11
mkdir -p "$root/l14" "$root/l15"
node src/session-relay.mts run "$root/l14/relay" --bench mcpmark --tasks postgres/employees/executive_dashboard_automation --models claude-haiku-5-5 --arms raw,flong-next --out "$root/l14/out" > "$root/l14.log" 2>&1 &
node src/session-relay.mts run "$root/l15/relay" --bench mcpmark --tasks postgres/chinook/customer_data_migration --models claude-haiku-5-5 --arms flong-next --out "$root/l15/out" > "$root/l15.log" 2>&1 &
wait
echo "the rerun's runners have ended"
