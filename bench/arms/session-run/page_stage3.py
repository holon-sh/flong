"""Write stage 3's result into the plan page: four figures at the head of the "Now" section, and the lines at the
page's top and in the ladder that the stage moves.

    python -I page_stage3.py <index.html> <stage3_report.py's --json> [<the first pass's --json>]

Every number written is read from the report. While the report is partial the figures say so. Everything written sits
between s3 markers, so a run with a later report replaces it; a first run needs each of its anchors exactly once, or
nothing is written. The sentence on the first pass's unfinished episodes takes its counts from the first pass's
report: name it third when the second argument is a later report.
"""
import datetime, json, math, re, sys

page_path, report_path = sys.argv[1], sys.argv[2]
page = open(page_path).read()
R = json.load(open(report_path))
F = json.load(open(sys.argv[3])) if len(sys.argv) > 3 else R
BENCH, MODEL = "mcpmark", "claude-haiku-5-5"
assert R["stage"] == "3" and list(R["benches"]) == [BENCH] and list(R["benches"][BENCH]["models"]) == [MODEL], "this script draws MCPMark on Haiku only"
M = R["benches"][BENCH]["models"][MODEL]
E, A, C, S = M["episodes"], M["arms"], M["comparisons"], M["by_service"]
E1 = F["benches"][BENCH]["models"][MODEL]["episodes"]
assert (E1["planned"], E1["kept"], E1["thrown"], E1["pending"], E1["records"]["error"]) == (561, 470, 48, 43, 13), "name the first pass's report as the third argument"
assert E["planned"] == R["episodes_planned"] and E["kept"] == R["episodes_kept"] and all(g["planned"] for g in E["by"])

# The first pass: seconds that each answer held by the machine's command-safety plugin waited for approval, from the
# sessions' transcripts, and the seconds after which the relay gives up on an answer.
HELD, LIMIT = [294, 368, 1159, 1318, 1889, 2046], 480
ATLAS = "MCP-Atlas has not started: it waits on the check of its judge."

ARMS, LEVELS = ("raw", "flong-next", "tools"), ("low", "medium", "high", "all")
NAME = {"raw": "code mode", "flong-next": "flong", "tools": "native tools"}
HEAD = {"raw": "Code mode", "flong-next": "flong", "tools": "Native tools"}
RUNS = {"low": "Low effort", "medium": "Medium effort", "high": "High effort", "all": "All runs"}
SERVICE = {"filesystem": "filesystem", "postgres": "Postgres"}
FILL = {"raw": "f-mute", "flong-next": "f-ink", "tools": "f-tint"}
KINDS = [("kept", "Kept", "f-ink", "ink"), ("ungraded", "Waiting for a grade", "f-inktint", "inkt"), ("thrown", "Thrown away, waiting for another run", "f-mute", ""),
         ("lost", "Lost, waiting for another run", "f-tint", "tint"), ("pending", "No result yet", "hollowbar", "hol")]

partial, first_pass = not M["complete"], E["records"] == E1["records"]
tasks, planned, kept, err = M["tasks"], E["planned"], E["kept"], E["records"]["error"]
waiting = E["thrown"] + E["lost"] + E["pending"]
day = datetime.date(*map(int, re.search(r"(\d{4})-(\d\d)-(\d\d)$", F["root"]).groups()))
long_day, short_day = f"{day.day} {day:%B %Y}", f"{day.day} {day:%b}"
again = "a second pass" if first_pass else "another pass"


def sign(v, unit):
    return ("+" if v > 0 else "−" if v < 0 else "") + f"{abs(v):.1f}{unit}"


change = lambda ratio: round((ratio - 1) * 100, 1)
pct = lambda ratio: sign(change(ratio), "%")
points = lambda diff: sign(round(diff * 100, 1), "")
trio = lambda s: [change(s["point"]), change(s["lo95"]), change(s["hi95"])]
span = lambda s: f"{s['point']:.3f} ({s['lo95']:.3f} to {s['hi95']:.3f})"
cents = lambda dollars: "none passed" if dollars is None else f"{dollars * 100:.3f}"
share = lambda v: f"{v * 100:.1f}%"
both = lambda xs: ", ".join(xs[:-1]) + (" and " if len(xs) > 1 else "") + "".join(xs[-1:])
fc, ft, ct = C["flong-next_vs_raw"], C["flong-next_vs_tools"]["medium"], C["raw_vs_tools"]["medium"]
top = fc["all"]["cost_per_success_ratio"]
assert top["point"] is not None and ft["cost_per_success_ratio"]["point"] is not None and ct["cost_per_success_ratio"]["point"] is not None


def waits():
    if first_pass: items = [(E["thrown"], "thrown away"), (E["lost"], "lost"), (err, "ended on a harness error"), (E["pending"] - err, "not started")]
    else: items = [(E["thrown"], "thrown away"), (E["lost"], "lost"), (E["pending"], "with no result yet")]
    return both([f"{n} {what}" for n, what in items if n])


def headline():
    v = fc["all"]["verdict"].removeprefix("partial: ")
    if v.startswith("flong costs"): return f"flong costs {abs(change(top['point'])):.1f}% {'less' if top['point'] < 1 else 'more'} per successful run than code mode"
    if v.startswith("no meaningful"): return "flong and code mode cost the same per successful run, to within 3%"
    if v.startswith("not settled"): return "which client costs less per successful run is not settled"
    return v.split(":")[0]


def compared(label, c):
    s = c["cost_per_success_ratio"]
    cells = ["no estimate", "", ""] if s["point"] is None else [f"{s['point']:.3f}", f"{s['lo95']:.3f} to {s['hi95']:.3f}", pct(s["point"])]
    return f"<tr><td>{label}</td>" + "".join(f'<td class="num">{x}</td>' for x in [c["tasks"], c.get("runs", ""), *cells]) + f"<td>{c.get('verdict', '').removeprefix('partial: ')}</td></tr>"


# the page's top and the ladder
changes = []


def put(key, body, old=None, new=None, js=False):
    global page
    a, b = (f"/*s3:{key}*/", f"/*/s3:{key}*/") if js else (f"<!--s3:{key}-->", f"<!--/s3:{key}-->")
    if a in page:
        assert page.count(a) == 1 and page.count(b) == 1 and page.index(a) < page.index(b), key
        page = page[:page.index(a)] + a + body + b + page[page.index(b) + len(b):]
    else:
        assert page.count(old) == 1 and new.count("{}") == 1, (key, page.count(old), old[:90])
        page = page.replace(old, new.replace("{}", a + body + b))
    changes.append(key)


state = f"{kept} of {planned} episodes" if partial else f"all {planned} episodes"
ran = "'s first pass has run" if first_pass else " is under way" if partial else " has run"
began = "'s first pass ran" if first_pass else " began"
put("eyebrow", f"; stage 3{ran} on MCPMark, {state} kept",
    "166 of the 337 planned tasks run</div>", "166 of the 337 planned tasks run{}</div>")
if partial: told = f"{kept} of {planned} episodes are kept and {waiting} wait for {again}. {ATLAS} The partial result is the first figure, and the task set the second."
else: told = f"all {planned} of its episodes are kept. {ATLAS} The result on MCPMark is the first figure, and the task set the second."
put("now", f" Stage 3{began} on {long_day}, on MCPMark's {tasks} tasks with Haiku: {told}",
    "before any study episode: the first figure. Stage 2's result comes next", "before any study episode.{} Stage 2's result comes next")
put("amt", f"{kept:,} kept of ", '<span class="sn">Haiku</span><span class="amt">', '<span class="sn">Haiku</span><span class="amt">{}')
put("ladder", f" MCPMark's first pass ran on {short_day} {day.year}: " + (f"{kept} of its {planned} episodes are kept and {waiting} wait for {again} ({waits()})." if partial else f"all {planned} of its episodes are kept.") + f" {ATLAS}",
    "each record joined to one session at the right level.</p>", "each record joined to one session at the right level.{}</p>")
gate = "<b>" + ("Partial" if partial else "Result on MCPMark") + f"</b>flong against code mode {pct(top['point'])} ({pct(top['lo95'])} to {pct(top['hi95'])}) in cost per successful run on MCPMark, whose tasks the pilots had seen: not the confirmatory result."
put("gate", f'<div class="gate" style="margin-top:0">{gate}</div>',
    """<div class="gate"><b>Stop</b>The runner's pause rules, and any session outside its steps.</div></li>""", """<div class="gate"><b>Stop</b>The runner's pause rules, and any session outside its steps.</div>{}</li>""")

# the figures
long_held = [s for s in HELD if s > LIMIT]
not_done = (f"In the first pass {E1['pending']} episodes did not finish because a command-safety plugin on the study's machine held {len(HELD)} answers to PostgreSQL tasks for the experimenter's approval, "
            f"{len(long_held)} of them for {round(min(long_held) / 60)} to {round(max(long_held) / 60)} minutes: the harness gives up on an answer after {LIMIT // 60} minutes and stops a lane after two such errors in a row, "
            f"which accounts for {E1['records']['error'] - 1} of the {E1['records']['error']} harness errors and the {E1['pending'] - E1['records']['error']} episodes not started "
            "(the other error is a second session arriving at an episode that was already part answered); kept records are not affected.")
by_client = [f"{E['records_thrown_by_client'][a]} on {NAME[a]}" for a in ARMS if a in E["records_thrown_by_client"]]
thrown = (f"{E['records']['thrown']} runs have been thrown away so far, {both(by_client)}: "
          "the answering session called the benchmark's tools as its own or ran a command outside its instructions, so its record does not count and the episode is run again. ") if E["records"]["thrown"] else ""
left = (f"Partial: {kept} of {planned} episodes are kept and {waiting} wait for {again}, so each number can still move. " if partial else f"All {planned} episodes are kept. ")
rows = "".join(compared(RUNS[l], fc[l]) for l in ("all", "low", "medium", "high") if l in fc)
rows += compared("All runs, each first run kept in place of its rerun", fc["all"]["first_runs"])
rows += "".join(compared(f"{s.capitalize()} tasks, all runs", v["comparisons"]["flong-next_vs_raw"]["all"]) for s, v in S.items())
kinds = [k for k in KINDS if k[0] == "kept" or E[k[0]]]
sw = lambda cls, text: f'<span><i class="sw{" " + cls if cls else ""}"></i>{text}</span>'
overall = {a: A[a]["all"] for a in ARMS}
passes = f"flong passes {share(overall['flong-next']['success_rate'])} of its kept runs and code mode {share(overall['raw']['success_rate'])}; native tools, at medium effort only, {share(overall['tools']['success_rate'])}"
services = "; ".join(f"on the {v['tasks']} {SERVICE.get(s, s)} tasks flong {span(v['comparisons']['flong-next_vs_tools']['medium']['cost_per_success_ratio'])} and code mode {span(v['comparisons']['raw_vs_tools']['medium']['cost_per_success_ratio'])}"
                     for s, v in S.items() if v["comparisons"]["flong-next_vs_tools"]["medium"]["cost_per_success_ratio"]["point"] is not None and v["comparisons"]["raw_vs_tools"]["medium"]["cost_per_success_ratio"]["point"] is not None)
moves = " Partial: the episodes still waiting are not in it." if partial else ""
tag = f"partial: {kept} of {planned} episodes kept" if partial else f"{planned} episodes"

figures = f"""<figure class="fig" id="n-stage3">
    <div class="fig-head"><span class="fno">Stage 3 · first pass ran {short_day} · {tag} · Haiku · MCPMark's {tasks} tasks</span><h3>Stage 3{", partial" if partial else ""}: on MCPMark's {tasks} tasks {headline()}{f"; {kept} of {planned} episodes are kept" if partial else ""}, and the pilots had seen these tasks, so this is not the confirmatory result</h3></div>
    <div class="legend">{sw("dot ink", "All tasks, by effort")}{sw("dot hol", "Each first run kept in place of its rerun")}{sw("dot", "One service's tasks, all runs")}{sw("tint", "Within 3%: no meaningful difference")}</div>
    <div class="scroll chart w-wide" id="c-nstage3"></div>
    <div class="tblwrap">
    <table style="min-width:920px">
      <thead><tr><th>Runs compared</th><th class="num">Tasks</th><th class="num">Runs of each client</th><th class="num">flong ÷ code mode</th><th class="num">95% interval</th><th class="num">Change</th><th>Reading</th></tr></thead>
      <tbody>{rows}</tbody>
    </table>
    </div>
    <figcaption>{left}This is not the confirmatory result: the pilots saw all {tasks} of MCPMark's tasks and flong was shaped on them. The confirmatory comparison is on MCP-Atlas's new tasks, which have not run. The measure is cost per successful run, flong's divided by code mode's, so a value below 1 means flong costs less. The task is the unit: a task's runs are averaged, the two clients are compared on the same tasks and the same runs, and the 95% interval comes from {R["draws"]:,} resamples of whole tasks. {fc["all"]["runs_left_out"]} kept runs whose pair is not kept are left out. A run's cost is what the API would bill at list prices for the tokens its session used. The resampling test on all runs gives p = {top["p"]:.4f}. Harness {both(M["builds"]["harness"])}, flong build {both(M["builds"]["flong"])}.</figcaption>
  </figure>
  <figure class="fig" id="n-s3eps">
    <div class="fig-head"><span class="fno">Stage 3 · episodes · Haiku · MCPMark</span><h3>{f"{kept} of {planned} episodes are kept; {waiting} wait for {again}: {waits()}" if partial else f"All {planned} episodes are kept"}</h3></div>
    <div class="legend">{"".join(sw(k[3], k[1]) for k in kinds)}</div>
    <div class="scroll chart w-wide" id="c-ns3eps"></div>
    <figcaption>Each bar is the episodes planned for one client at one effort level. {thrown}{not_done}</figcaption>
  </figure>
  <div class="grid2">
    <figure class="fig" id="n-s3pass">
      <div class="fig-head"><span class="fno">Stage 3 · pass rates · {"partial · " if partial else ""}kept runs</span><h3>{passes[0].upper() + passes[1:] if not passes.startswith("flong") else passes}</h3></div>
      <div class="legend">{sw("ink", "flong")}{sw("", "Code mode")}{sw("tint", "Native tools")}</div>
      <div class="scroll chart w-mid" id="c-ns3pass"></div>
      <figcaption>Share of kept runs that MCPMark's own verifier passed. On the tasks and runs both clients have kept, flong's pass rate differs from code mode's by {points(fc["all"]["success_rate_diff"]["point"])} points ({points(fc["all"]["success_rate_diff"]["lo95"])} to {points(fc["all"]["success_rate_diff"]["hi95"])}).{moves}</figcaption>
    </figure>
    <figure class="fig" id="n-s3tools">
      <div class="fig-head"><span class="fno">Stage 3 · against native tools · medium effort · a reference, in no test</span><h3>At medium effort a successful run costs flong {ft["cost_per_success_ratio"]["point"]:.2f} and code mode {ct["cost_per_success_ratio"]["point"]:.2f} of what it costs native tools</h3></div>
      <div class="legend">{sw("dot ink", "flong")}{sw("dot", "Code mode")}{sw("dot hol", "One service's tasks")}</div>
      <div class="scroll chart w-mid" id="c-ns3tools"></div>
      <figcaption>Cost per successful run divided by native tools' on the same tasks, one run a task, with 95% intervals; below 1 the client costs less. By service: {services}.{moves}</figcaption>
    </figure>
  </div>"""
put("figures", figures, '  <figure class="fig" id="n-taskset">', '  {}\n  <figure class="fig" id="n-taskset">')

# the charts
drawn = [[f"{RUNS[l]} · {fc[l]['tasks']} tasks", trio(fc[l]["cost_per_success_ratio"]), "ink"] for l in ("all", "low", "medium", "high") if l in fc and fc[l]["cost_per_success_ratio"]["point"] is not None]
first = fc["all"]["first_runs"]["cost_per_success_ratio"]
if first["point"] is not None: drawn.insert(1, ["All runs · first runs kept", trio(first), "ink", False])
drawn += [[f"{s.capitalize()} · {v['tasks']} tasks", trio(x), "mute"] for s, v in S.items() for x in [v["comparisons"]["flong-next_vs_raw"]["all"]["cost_per_success_ratio"]] if x["point"] is not None]
lo = math.floor(min(d[1][1] for d in drawn) / 10) * 10
hi = max(10, math.ceil(max(d[1][2] for d in drawn) / 10) * 10)
order = sorted(E["by"], key=lambda g: (ARMS.index(g["arm"]), LEVELS.index(g["effort"])))
eps = [["All episodes", planned, [E[k[0]] for k in kinds]]] + [[f"{HEAD[g['arm']]} · {g['effort']}", g["planned"], [g[k[0]] for k in kinds]] for g in order]
passed = [[f"{RUNS[l].split()[0] if l != 'all' else RUNS[l]} · {NAME[a]}", v["successes"], v["runs"], FILL[a], cents(v["cost_per_success"]), cents(v["cost_per_run"])]
          for l in LEVELS for a in ARMS for v in [A[a].get(l)] if v and v["runs"] and (a != "tools" or l == "medium")]
against = []
for key, a, colour in (("flong-next_vs_tools", "flong-next", "ink"), ("raw_vs_tools", "raw", "mute")):
    for label, c, whole in [(f"{NAME[a]} · {C[key]['medium']['tasks']} tasks", C[key]["medium"], True)] + [(f"{NAME[a]} · {SERVICE.get(s, s)}, {v['comparisons'][key]['medium']['tasks']}", v["comparisons"][key]["medium"], False) for s, v in S.items()]:
        s = c["cost_per_success_ratio"]
        if s["point"] is not None: against.append([label, s["point"], s["lo95"], s["hi95"], colour, whole, c["tasks"], points(c["success_rate_diff"]["point"]) + " pt"])
reach = math.ceil(max(d[3] for d in against) * 2) / 2
js = """
/* stage 3: flong against code mode, the episodes, pass rates, and both clients against native tools */
forest('c-nstage3','n-stage3',@drawn@,@lo@,@hi@,@ticks@,'Change in cost per successful run with flong against code mode in stage 3, with 95% intervals',3);
(function(){
  const D=@eps@,K=@kinds@;
  const W=720,rh=34,top=6,H=top+D.length*rh,x0=200,x1=560;
  const s=svg('c-ns3eps',W,H,'Stage 3 episodes planned, kept, thrown away and without a result, by client and effort');
  D.forEach((d,i)=>{const y=top+i*rh;let x=x0;
    const l=txt(s,x0-12,y+18,d[0],{class:'rowlab','text-anchor':'end'});if(!i)l.setAttribute('font-weight','600');
    d[2].forEach((n,j)=>{if(!n)return;const w=(x1-x0)*n/d[1];bar(s,x,y+4,Math.max(w-2,1),20,K[j][1],false);hitRect(s,x,y+2,w,24,num(n)+' of '+num(d[1])+' episodes',d[0]+' · '+K[j][0]);x+=w;});
    txt(s,x1+10,y+18,num(d[2][0])+' of '+num(d[1])+' kept',{class:i?'valm':'val'});});
  table('n-s3eps',['Client and effort','Planned'].concat(K.map(k=>k[0])),D.map(d=>[d[0],num(d[1])].concat(d[2].map(num))));
})();
(function(){
  const D=@passed@;
  const W=480,rh=30,top=28,H=top+D.length*rh,x0=176,x1=366,X=v=>x0+(x1-x0)*v;
  const s=svg('c-ns3pass',W,H,'Share of kept stage 3 runs that passed, by effort and client');
  [0,.25,.5,.75,1].forEach(v=>{el('line',{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'},s);txt(s,X(v),14,Math.round(v*100)+'%',{class:'tick','text-anchor':'middle'});});
  D.forEach((d,i)=>{const y=top+i*rh,v=d[1]/d[2];txt(s,x0-10,y+18,d[0],{class:'rowlab','text-anchor':'end'});bar(s,x0,y+5,X(v)-x0,18,d[3]);
    txt(s,X(v)+8,y+18,(v*100).toFixed(1)+'%',{class:d[3]==='f-ink'?'val':'valm'});hitRect(s,x0,y+2,x1-x0,rh-4,d[1]+' of '+d[2]+' kept runs passed',d[0]);});
  table('n-s3pass',['Effort and client','Kept runs','Passed','Pass rate','Cents per successful run','Cents per run'],D.map(d=>[d[0],d[2],d[1],(100*d[1]/d[2]).toFixed(1)+'%',d[4],d[5]]));
})();
(function(){
  const D=@against@,hi=@reach@;
  const W=480,rh=32,top=28,H=top+D.length*rh,x0=206,x1=410,X=v=>x0+(x1-x0)*Math.min(v,hi)/hi;
  const s=svg('c-ns3tools',W,H,'Cost per successful run of flong and of code mode divided by native tools, medium effort, with 95% intervals');
  for(let v=0;v<=hi+1e-9;v+=.5){el('line',{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v===1?'base':'grid'},s);txt(s,X(v),14,String(v),{class:'tick','text-anchor':'middle'});}
  D.forEach((d,i)=>{const y=top+i*rh+rh/2,c=d[4];
    const l=txt(s,x0-14,y+4,d[0],{class:'rowlab','text-anchor':'end'});if(d[5])l.setAttribute('font-weight','600');
    el('line',{x1:X(d[2]),x2:X(d[3]),y1:y,y2:y,class:'ln s-'+c},s);
    el('circle',{cx:X(d[1]),cy:y,r:5,class:d[5]?'f-'+c+' ring':'hollow s-'+c},s);
    txt(s,W-4,y+4,d[1].toFixed(2),{class:d[5]?'val':'valm','text-anchor':'end'});
    hitRect(s,x0,y-12,x1-x0,24,d[1].toFixed(3)+' ('+d[2].toFixed(3)+' to '+d[3].toFixed(3)+')',d[0]);});
  table('n-s3tools',['Client and tasks','Tasks','Ratio to native tools','95% interval','Pass rate against native tools'],D.map(d=>[d[0],d[6],d[1].toFixed(3),d[2].toFixed(3)+' to '+d[3].toFixed(3),d[7]]));
})();
"""
data = {"drawn": drawn, "lo": lo, "hi": hi, "ticks": list(range(lo, hi + 1, 10 if hi - lo <= 80 else 20)), "eps": eps, "kinds": [[k[1], k[2]] for k in kinds],
        "passed": passed, "against": against, "reach": reach}
for key, value in data.items(): js = js.replace(f"@{key}@", json.dumps(value, ensure_ascii=False))
assert "@" not in js
anchor = "/* stage 2: flong against code mode in five data sets, and what changed between cells */"
put("js", js, anchor, "{}\n\n" + anchor, js=True)

open(page_path, "w").write(page)
print(f"{len(changes)} blocks written to {page_path}: {', '.join(changes)}")
print(f"episodes: planned {planned}, kept {kept}, waiting {waiting} ({waits()})")
for d in drawn: print(f"  {d[0]:32} {sign(d[1][0], '%')} ({sign(d[1][1], '%')} to {sign(d[1][2], '%')})")
for d in passed: print(f"  {d[0]:32} {d[1]} of {d[2]} passed, {d[4]} cents per successful run")
for d in against: print(f"  {d[0]:32} {d[1]:.3f} ({d[2]:.3f} to {d[3]:.3f}) of native tools")
