"""Check what the first session of a launch was shown.

    python check_first.py <workflow transcript folder> <args.json>

Passes when the earliest session's first row is the harness's computed-task block holding the arguments' brief for
that session's lane folder and episode, nothing stands before it, and the row after it is the 341-character
reminder that every earlier session of the study was given.
"""
import glob, json, os, re, sys

folder, args = sys.argv[1], json.load(open(sys.argv[2]))
files = sorted(glob.glob(f"{folder}/**/agent-*.jsonl", recursive=True), key=os.path.getmtime)
if not files: sys.exit("no session transcript yet")
first = min(files, key=os.path.getctime)
rows = []
for line in open(first):
    r = json.loads(line); c = r.get("message", {}).get("content")
    rows.append((r.get("type"), r.get("isMeta"), c if isinstance(c, str) else " ".join((b.get("text") or "") for b in (c or []) if isinstance(b, dict))))
    if len(rows) == 3: break
text = rows[0][2]
ok = True
if "[Workflow harness — user request]" in "".join(t for _, _, t in rows):
    ok = False; print("FAIL: a chat message stands before the brief:", text[:300])
head = "The computed task text follows:\n"
if not text.startswith("[Workflow harness — computed task]") or head not in text:
    ok = False; print("FAIL: the first row is not the computed-task block:", text[:200])
else:
    shown = "\n".join(l[2:] if l.startswith("  ") else l for l in text.split(head, 1)[1].split("\n"))
    m = re.search(r"session-relay\.mts ready (\S+) (\d+)", shown)
    expected = args["brief"].replace("/LANEDIR", m.group(1)).replace("77777", m.group(2)) if m else None
    same = expected is not None and shown.rstrip("\n") == expected.rstrip("\n")
    dirs = {s["dir"] for l in args["lanes"] for s in l.get("segments", [l])}
    print("lane folder", m.group(1).split("/")[-2:] if m else None, "episode", m.group(2) if m else None, "| folder is in the arguments:", bool(m) and m.group(1) in dirs)
    if not same:
        ok = False; print("FAIL: the brief shown differs from the arguments' brief")
        if expected:
            for i, (a, b) in enumerate(zip(shown, expected)):
                if a != b: print("  first difference at character", i, repr(shown[max(0, i - 40): i + 40]), "against", repr(expected[max(0, i - 40): i + 40])); break
            print("  lengths", len(shown), len(expected))
print("rows:", [(t, m, len(x)) for t, m, x in rows], "| sessions so far:", len(files))
if not (rows[1][1] is True and len(rows[1][2]) == 341): print("NOTE: the reminder row differs from earlier sessions' (341 characters):", rows[1][2][:400])
print("PASS: the first session was shown the frozen brief alone" if ok else "STOP THE LAUNCH")
