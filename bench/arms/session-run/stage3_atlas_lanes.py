"""MCP-Atlas's lanes for stage 3 (stage3-atlas-lanes.txt): the tasks installed on this machine (atlas/prepare.py),
in the order of the SHA-256 of their ids, dealt to the lanes in turn.

    python stage3_atlas_lanes.py <.work/atlas/tasks.json> <lanes> > stage3-atlas-lanes.txt
"""
import hashlib, json, sys

ids = sorted((t["id"] for t in json.load(open(sys.argv[1])) if t.get("installed")), key=lambda i: hashlib.sha256(i.encode()).hexdigest())
lanes = int(sys.argv[2])
for n in range(lanes): print(f"a{n + 1:02} {','.join(ids[n::lanes])}")
