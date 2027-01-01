"""The check of the session judge against pilot 11's: the answers it is given, written as ungraded records.

    python judge_check_sample.py <pilot 11's atlas-all/runs.jsonl> <tasks.json> <out folder>

<out folder>/sample/atlas-all/runs.jsonl    60 answers pilot 11's judge (Claude Sonnet through the API) graded: 15
    from each of the study's two clients that it passed, and 15 from each that it failed. In each of the four
    groups the tasks are taken in the order of the SHA-256 of their ids, one answer from each in turn (a task's
    answers in the order of the SHA-256 of "model|task|run|client") until the group has 15.
<out folder>/controls/atlas-all/runs.jsonl  for each task of pilot 11, the controls of src/judge-check.mts:
    claims   the task's own claims written out as the answer      should pass
    other    the next task's claims (by id, the last wraps round) should fail
    altered  the claims with every digit d changed to d+3 mod 10  should fail (tasks with a digit in a claim)

Each record is pending for the judge that graded it in the pilot. session-run/judge_check_report.py compares.
"""
import collections, hashlib, json, os, sys

runs, tasks_file, out = sys.argv[1], sys.argv[2], sys.argv[3]
CLIENTS, EACH, JUDGE = ("raw", "flong-next"), 15, "claude-sonnet-5-5"
digest = lambda text: hashlib.sha256(text.encode()).hexdigest()
key = lambda r: f"{r['model']}|{r['task']}|{r['rep']}|{r['arm']}"
answer = lambda r: r.get("lastText") or r.get("finalText") or ""
claims = {t["id"]: t["claims"] for t in json.load(open(tasks_file))}

graded = [r for r in map(json.loads, filter(str.strip, open(runs))) if not r.get("harnessError") and r["grade"].get("judge") == JUDGE and r["grade"].get("perClaim") and answer(r).strip()]
for r in graded:
    if [c["claim"] for c in r["grade"]["perClaim"]] != claims[r["task"]]: sys.exit(f"{key(r)}: the claims pilot 11 graded are not the task file's")
sample = []
for arm in CLIENTS:
    for passed in (True, False):
        by_task = collections.defaultdict(list)
        for r in graded:
            if r["arm"] == arm and r["pass"] == passed: by_task[r["task"]].append(r)
        queues = [sorted(by_task[t], key=lambda r: digest(key(r))) for t in sorted(by_task, key=digest)]
        group = []
        while len(group) < EACH and any(queues):
            for q in queues:
                if q and len(group) < EACH: group.append(q.pop(0))
        if len(group) < EACH: sys.exit(f"pilot 11 has {len(group)} {arm} answers that {'passed' if passed else 'failed'}, fewer than {EACH}")
        sample += group
pending = {"judge": JUDGE, "pending": True}
rows = [{"bench": r["bench"], "model": r["model"], "task": r["task"], "rep": r["rep"], "arm": r["arm"], "stop": r["stop"], "finalText": r["finalText"], "lastText": r["lastText"], "pass": False, "grade": pending, "at": r["at"]}
        for r in sorted(sample, key=lambda r: digest(key(r)))]

ids = sorted({r["task"] for r in graded})
prose = lambda task: "\n".join(claims[task])
alter = lambda text: "".join(str((int(c) + 3) % 10) if c in "0123456789" else c for c in text)
controls = []
for i, task in enumerate(ids):
    kinds = [("claims", prose(task)), ("other", prose(ids[(i + 1) % len(ids)]))]
    if any(c in "0123456789" for c in prose(task)): kinds.append(("altered", alter(prose(task))))
    controls += [{"bench": "atlas-all", "model": "control", "task": task, "rep": 0, "arm": kind, "stop": "answered", "finalText": text, "lastText": text, "pass": False, "grade": pending, "at": "2026-12-10T00:00:00.000Z"} for kind, text in kinds]

for name, records in (("sample", rows), ("controls", controls)):
    path = f"{out}/{name}/atlas-all/runs.jsonl"
    if os.path.exists(path): sys.exit(f"{path} exists: the check's answers are written once")
    os.makedirs(os.path.dirname(path))
    open(path, "w").write("".join(json.dumps(r) + "\n" for r in records))
count = collections.Counter((r["arm"], r["model"]) for r in rows)
print(f"sample: {len(rows)} answers of {len({r['task'] for r in rows})} tasks, {sum(len(claims[r['task']]) for r in rows)} claims; " + ", ".join(f"{a} {m[7:]} {n}" for (a, m), n in sorted(count.items())))
print(f"controls: {len(controls)} answers of {len(ids)} tasks, {sum(len(claims[r['task']]) for r in controls)} claims; " + ", ".join(f"{k} {n}" for k, n in sorted(collections.Counter(r['arm'] for r in controls).items())))
