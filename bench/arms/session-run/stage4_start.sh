#!/bin/sh
# Stage 4: start every lane of a lanes file, each in the background, and wait for them all. The machine is kept
# awake while a lane runs.
#
#   stage4_start.sh <root> <lanes file> <pass>      a root and lanes file of stage4_lanes.py
here=$(cd "$(dirname "$0")" && pwd)
root=$1; pass=$3
[ -f "$root/model" ] || { echo "$root/model is missing: run stage4_lanes.py first" >&2; exit 1; }
# A filesystem task's work folder is named for the task and not for the run, so two MCPMark runs at once would
# write over each other's files.
if grep -q '^l' "$2" && pgrep -f 'bench mcpmark' > /dev/null; then
  echo "an MCPMark run is live on this machine: start MCPMark lanes when it has ended" >&2; exit 1
fi
# MCP-Atlas runs in 6 lanes because each holds a container of its servers in memory (PROTOCOL.md, "Lanes").
if grep -q '^a' "$2" && pgrep -f 'bench atlas' > /dev/null; then
  echo "an MCP-Atlas run is live on this machine: start MCP-Atlas lanes when it has ended" >&2; exit 1
fi
while read -r name tasks; do
  [ -n "$name" ] || continue
  caffeinate -i sh "$here/stage4_lane.sh" "$root" "$name" "$tasks" "$pass" > "$root/$name.$pass.log" 2>&1 &
done < "$2"
wait
echo "all lanes have ended"
