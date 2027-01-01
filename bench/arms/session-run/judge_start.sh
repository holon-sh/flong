#!/bin/sh
# One judging pass of MCP-Atlas answers by sessions: every lane's relay is started in the background, and the
# script waits for them all. The machine is kept awake while a lane runs. Start the sessions next
# (episodes_workflow.js, with the arguments judge_args.py wrote); when they and this have ended, judge_apply.py
# writes the grades that count.
#
#   judge_start.sh <judge folder> <pass> <lanes> <runs.jsonl>...
here=$(cd "$(dirname "$0")" && pwd)
dir=$1; pass=$2; lanes=$3; shift 3
n=$#
while [ "$n" -gt 0 ]; do
  f=$1; shift
  case $f in /*) ;; *) f=$PWD/$f ;; esac
  set -- "$@" "$f"; n=$((n - 1))
done
mkdir -p "$dir"
i=0
while [ "$i" -lt "$lanes" ]; do
  caffeinate -i node "$here/../src/session-relay.mts" judge "$dir/relay-$pass-$i" --lane "$i/$lanes" "$@" > "$dir/$pass-$i.log" 2>&1 &
  i=$((i + 1))
done
wait
echo "all lanes have ended"
