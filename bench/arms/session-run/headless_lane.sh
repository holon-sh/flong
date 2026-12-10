#!/bin/sh
# One lane's episodes, each answered by a fresh headless Claude Code session of the type model-standin
# (bench/arms/.claude/agents/model-standin.md): the shell is its only tool, and the relay is the only command it may run.
#
#   headless_lane.sh <lane folder> <episodes> [model] [effort]
#
# NOT FOR MEASUREMENT. Used on 10 Dec to try the stand-in's definition from a session that did not list the type.
# Claude Code asks for approval of a command that holds braces and quotes, a headless process has nobody to ask,
# and 20 of 24 sessions were refused an answer that held a program or JSON (standin-trial-2026-12-10/).
# Episodes are answered by subagents of the type instead: episodes_workflow.js.
#
# Start the runners first (start_lanes.sh): each waits 480 seconds for an answer. A session that does not end with
# the word "done" is followed by a fresh one for the same episode, twice at most; the relay ends an episode that a
# second session arrives at half answered, so no episode is answered by two sessions.
# Each session's id is kept in <lane>/e<episode>.<try>.id; its transcript is ~/.claude/projects/*/<id>.jsonl.
arms=/Users/hughhan/src/holon-sh/flong/.claude/worktrees/code-mode-bench/bench/arms
relay="$arms/src/session-relay.mts"
lane=$1; episodes=$2; model=${3:-haiku}; effort=${4:-medium}
cd "$arms" || exit 1
ep=1
while [ "$ep" -le "$episodes" ]; do
  try=1
  while [ "$try" -le 3 ]; do
    id=$(uuidgen | tr 'A-Z' 'a-z')
    echo "$id" > "$lane/e$ep.$try.id"
    brief=$(node "$relay" brief "$lane/relay" "$ep")
    claude -p "$brief" --agent model-standin --model "$model" --effort "$effort" \
      --strict-mcp-config --disable-slash-commands \
      --allowedTools "Bash(node $relay *)" --permission-prompts none \
      --session-id "$id" --output-format json < /dev/null > "$lane/e$ep.$try.json" 2> "$lane/e$ep.$try.err"
    if grep -q -i -E '"result":"[[:space:]]*done' "$lane/e$ep.$try.json"; then break; fi
    try=$((try + 1))
  done
  ep=$((ep + 1))
done
echo "lane $(basename "$lane"): sessions ended"
