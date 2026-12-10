#!/bin/sh
# Stage 2: start every chain of a chains file, each in the background, and wait for them all.
#
#   stage2_start.sh <root> <chains file>      chains file: one line per chain, "<name> <order> <task>,<task>,..."
here=$(dirname "$0")
root=$1
mkdir -p "$root"
while read -r name order tasks; do
  [ -n "$name" ] || continue
  sh "$here/stage2_chain.sh" "$root" "$name" "$order" "$tasks" > "$root/$name.chain.log" 2>&1 &
done < "$2"
wait
echo "all chains have ended"
