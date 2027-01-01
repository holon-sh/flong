#!/bin/sh
# Stage 3 on Haiku: start every lane of a lanes file, each in the background, and wait for them all. The machine
# is kept awake while a lane runs.
#
#   stage3_start.sh <root> <lanes file> <pass> [<lane script>]     lanes file: one line per lane, "<name> <task>,<task>,..."
#
# The lane script is stage3_lane.sh (MCPMark) unless another is named: stage3_atlas_lane.sh for MCP-Atlas.
here=$(dirname "$0")
root=$1; pass=$3; lane=${4:-stage3_lane.sh}
mkdir -p "$root"
while read -r name tasks; do
  [ -n "$name" ] || continue
  caffeinate -i sh "$here/$lane" "$root" "$name" "$tasks" "$pass" > "$root/$name.$pass.log" 2>&1 &
done < "$2"
wait
echo "all lanes have ended"
