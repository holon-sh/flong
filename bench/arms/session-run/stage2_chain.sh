#!/bin/sh
# Stage 2, one chain: a set of filesystem tasks run under each cell in turn, one runner after another, so that no
# two runners ever hold the same task's work folder (the folder's name is the task's and the slot's, and every
# runner's slot is slot0). A cell is one runner behind its own session relay, in <root>/<chain>-<cell>/{relay,out}.
#
#   cell a   pilot 11's flong build, pilot 11's prompt      code mode and flong   (the bridge's set-up)
#   cell b   merged main's flong build, the study's prompt  code mode and flong   (what the study runs)
#   cell c   merged main's flong build, pilot 11's prompt   flong only            (parts the build from the prompt)
#   cell d   the fixed flong build, the study's prompt   code mode and flong   (cell b again, a whole result's text once)
#
#   stage2_chain.sh <root> <chain> <order, as in bca> <task>,<task>,...
S=/private/tmp/claude-501/s/578564358864/scratchpad
root=$1; chain=$2; order=$3; tasks=$4
cd /Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms || exit 1
export MCPMARK_ROOT=/Users/hughhan/src/eval-sys/mcpmark
pilot=$S/flong-pilot/cli/target/release/flong
main=$S/flong-main/cli/target/release/flong
fixed=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/whole-result-text-once/cli/target/release/flong
mkdir -p "$root"
for cell in $(echo "$order" | fold -w1); do
  lane="$root/$chain-$cell"
  mkdir -p "$lane"
  case $cell in
    a) build=$pilot; wording=pilot11; arms=raw,flong-next ;;
    b) build=$main;  wording=;        arms=raw,flong-next ;;
    c) build=$main;  wording=pilot11; arms=flong-next ;;
    d) build=$fixed; wording=;        arms=raw,flong-next ;;
    *) echo "no cell $cell" >&2; exit 2 ;;
  esac
  FLONG_NEXT=$build ARMS_PROMPT=$wording node src/session-relay.mts run "$lane/relay" --bench mcpmark --tasks "$tasks" --models claude-haiku-5-5 --arms "$arms" --out "$lane/out" > "$lane.log" 2>&1
done
echo "chain $chain has ended"
