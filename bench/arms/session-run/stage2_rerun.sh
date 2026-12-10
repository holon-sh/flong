#!/bin/sh
# Stage 2: run again the episodes a plan file lists (stage2_rerun_plan.py), with the cell's own build and prompt.
# A group's runners follow each other; groups run side by side. A lane is <root>/<lane>/{relay,out}, and its name
# ends in its cell (a, b, c or d: see stage2_chain.sh).
#
#   stage2_rerun.sh <root> <plan file>      plan file: "<group> <lane> <clients> <task>,<task>,..." per line
S=/private/tmp/claude-501/s/578564358864/scratchpad
root=$1; plan=$2
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
pilot=$S/flong-pilot/cli/target/release/flong
main=$S/flong-main/cli/target/release/flong
fixed=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/whole-result-text-once/cli/target/release/flong
mkdir -p "$root"
for group in $(cut -d' ' -f1 "$plan" | sort -u); do
  (
    grep "^$group " "$plan" | while read -r g lane clients tasks; do
      cell=${lane##*-}
      case $cell in
        a) build=$pilot; wording=pilot11 ;;
        b) build=$main;  wording= ;;
        c) build=$main;  wording=pilot11 ;;
        d) build=$fixed; wording= ;;
        *) echo "no cell $cell" >&2; exit 2 ;;
      esac
      mkdir -p "$root/$lane"
      FLONG_NEXT=$build ARMS_PROMPT=$wording node src/session-relay.mts run "$root/$lane/relay" --bench mcpmark --tasks "$tasks" --models claude-haiku-5-5 --arms "$clients" --out "$root/$lane/out" > "$root/$lane.log" 2>&1 < /dev/null
    done
  ) &
done
wait
echo "the rerun's runners have ended"
