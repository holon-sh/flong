"""Put the bridge's result on the plan page: the client difference beside pilot 11's, each session episode beside
the API's five runs, the token checks, what the bridge caught, and the ladder moved on a stage.

    page_bridge_result.py <index.html> <bridge report.json> <later.out> <pilot runs.jsonl>
"""
import collections, json, re, statistics as st, sys

page, report, later, pilot = sys.argv[1:5]
s = open(page).read()
d = json.load(open(report))
S = d["summary"]


def rep(a, b, n=1):
    global s
    assert s.count(a) == n, (s.count(a), a[:90])
    s = s.replace(a, b)


def between(start, end, new):
    global s
    i = s.index(start); j = s.index(end, i) + len(end)
    s = s[:i] + new + s[j:]


def p1(v): return round(100 * v, 1)
def sgn(v): return ("+" if v > 0 else "−" if v < 0 else "") + f"{abs(v):.1f}%"


api = collections.defaultdict(list)
for l in open(pilot):
    r = json.loads(l)
    if r["model"] == "claude-haiku-5-5" and not r.get("harnessError"): api[(r["task"], r["arm"])].append(r)
pts = []
for r in d["rows"]:
    a = sorted(x["costUsd"] for x in api[(r["task"], r["arm"])])
    pts.append([r["task"].split("/")[-1], "flong" if r["arm"] != "raw" else "code mode", round(100 * r["cost"], 3), round(100 * a[0], 3), round(100 * st.median(a), 3),
                round(100 * a[-1], 3), 1 if r["pass"] else 0, sum(x["pass"] for x in api[(r["task"], r["arm"])])])
inside = d["inside"]
diffs = collections.Counter(int(m.group(1)) for l in open(later) if (m := re.search(r"\s([+-]\d+)\s+\(API values", l)))
matched = sum(diffs.values()); near = sum(v for k, v in diffs.items() if abs(k) <= 3)
same, total = d["firstRequestSame"]
rows = d["rows"]
passes = {a: (sum(1 for r in rows if r["arm"] == a and r["pass"]), sum(1 for r in rows if r["arm"] == a)) for a in ("raw", "flong-next")}
agree = sum(1 for r in rows if (n := sum(x["pass"] for x in api[(r["task"], r["arm"])])) in (0, 5) and bool(n) == r["pass"])
settled = sum(1 for r in rows if sum(x["pass"] for x in api[(r["task"], r["arm"])]) in (0, 5))
api_pass = {a: st.mean(x["pass"] for r in rows if r["arm"] == a for x in api[(r["task"], r["arm"])]) for a in ("raw", "flong-next")}
tok = sorted(r["sessionTokens"] for r in rows); secs = sorted(r["seconds"] for r in rows)
A = S["all"]; F = S["filesystem"]; P = S["postgres"]
est = lambda x: f"[{p1(x['sessions'])},{p1(x['sessionsCI'][0])},{p1(x['sessionsCI'][1])}]"
ref = lambda x: f"[{p1(x['api'])},{p1(x['apiCI'][0])},{p1(x['apiCI'][1])}]"
singles = ", ".join(sgn(100 * v) for v in A["apiSingleRuns"])
ratio = sum(r["cost"] for r in rows) / sum(st.mean(x["costUsd"] for x in api[(r["task"], r["arm"])]) for r in rows)

# the result, first in the section
rep('''  <figure class="fig" id="n-change">''', f'''  <figure class="fig" id="n-result">
    <div class="fig-head"><span class="fno">The bridge · ran 9 Dec · {len(rows)} episodes · Haiku · pilot 11's flong build and prompt</span><h3>The bridge passed: on sessions flong cost {abs(p1(A["sessions"]))}% less than code mode, inside pilot 11's interval for the same {A["tasks"]} tasks</h3></div>
    <div class="legend"><span><i class="sw dot ink"></i>Sessions, one run</span><span><i class="sw dot"></i>Pilot 11's bills, mean of five runs</span></div>
    <div class="scroll chart" id="c-nresult"></div>
    <div class="tblwrap">
    <table>
      <thead><tr><th>Gate</th><th>Result</th></tr></thead>
      <tbody>
        <tr><td>The clients' difference lies inside pilot 11's interval</td><td>Yes: {sgn(p1(A["sessions"]))} on sessions, pilot 11 {sgn(p1(A["apiCI"][0]))} to {sgn(p1(A["apiCI"][1]))}. Also for the {F["tasks"]} filesystem tasks and the {P["tasks"]} Postgres tasks taken apart.</td></tr>
        <tr><td>The same tasks pass and fail</td><td>Where the API's five runs agreed ({settled} episodes) the session gave the same result in {agree}. Code mode passed {passes["raw"][0]} of {passes["raw"][1]} ({100 * passes["raw"][0] / passes["raw"][1]:.0f}%; pilot 11 {100 * api_pass["raw"]:.0f}%), flong {passes["flong-next"][0]} of {passes["flong-next"][1]} ({100 * passes["flong-next"][0] / passes["flong-next"][1]:.0f}%; pilot 11 {100 * api_pass["flong-next"]:.0f}%).</td></tr>
        <tr><td>Token counts equal the bills</td><td>First request: equal in {same} of {total} episodes, the other {total - same} within 3 tokens. Later requests with the same results as an API run: {matched} turns, {diffs[0]} equal and {near} within 3 tokens.</td></tr>
        <tr><td>What one usage window holds</td><td>13 lanes answered 99 episodes in 15 minutes. An episode passed a median {st.median(tok) / 1e6:.2f} million tokens through the subscription and took {st.median(secs):.0f} seconds.</td></tr>
      </tbody>
    </table>
    </div>
    <figcaption>Cost of flong against code mode: the total over tasks, with a 95% interval from resampling tasks. Sessions ran each task and client once; pilot 11's line is the mean of five API runs, which one at a time gave {singles}. One session run is as noisy as one API run, so the gate asks that the sessions' estimate lie inside pilot 11's interval, not that the two agree to the point. All {len(rows)} episodes are clean: {len(d["thrown"])} were thrown away and run again, for the reasons in the table further down.</figcaption>
  </figure>
  <figure class="fig" id="n-change">''')
rep("Who answers, how tokens are counted and what the result can claim do.</p>",
    "Who answers, how tokens are counted and what the result can claim do. The first check of that set-up, the bridge, ran on 9 December and passed; its result comes first.</p>")

# token checks
between('<figure class="fig" id="n-count">', "</figure>", f'''<figure class="fig" id="n-count">
      <div class="fig-head"><span class="fno">Checked against pilot 11's bills · the bridge's {total} episodes</span><h3>Tokens are measured on sessions: a session's count of a request equals the API's bill for the same text</h3></div>
      <div class="scroll chart w-mid" id="c-ncount"></div>
      <div class="tblwrap">
      <table>
        <thead><tr><th>Check</th><th>Result</th></tr></thead>
        <tbody>
          <tr><td>An episode's first request</td><td>Equal to pilot 11's bill, to the token, in {same} of {total} episodes. The other {total - same} are 1 to 3 tokens over.</td></tr>
          <tr><td>Later requests</td><td>In {matched} turns a session and a pilot 11 run got back exactly the same results. The session's count equals the bill in {diffs[0]} and is within 3 tokens in {near}.</td></tr>
          <tr><td>Sonnet and Opus</td><td>Pilot 11 bills an episode's first request identically on Haiku, Sonnet and Opus in 102 of 102 task and client pairs, so the one allowance of 312 tokens serves all three.</td></tr>
          <tr><td>Output and thinking</td><td>The API's own figures for the call that sent the answer, less the measured size of the relay command around it. An answer the relay turned back and the session sent again counts once.</td></tr>
          <tr><td>Price</td><td>As the API bills an agent that caches its prompt each turn: earlier turns read from the cache, the results and what the model wrote the turn before written to it, the answer at the output price.</td></tr>
        </tbody>
      </table>
      </div>
      <figcaption>Session count less the bill, for every later request where the session and an API run received identical results. Every count is the API's, read from the session's transcript; nothing is estimated from characters. The count of a request is how much the session's own prompt grew when the request was printed to it, less measured constants for what Claude Code and the relay put around it.</figcaption>
    </figure>''')

# each episode beside the API
between('<figure class="fig" id="n-bridge">', "</figure>", f'''<figure class="fig" id="n-bridge">
      <div class="fig-head"><span class="fno">The stand-in beside the API · the bridge's {len(rows)} episodes · Haiku</span><h3>A session is not the API's agent: it cost {ratio:.2f} of the API's mean, less than all five API runs in {inside.get("below", 0)} episodes and more in {inside.get("above", 0)}</h3></div>
      <div class="legend"><span><i class="sw dot ink"></i>Code mode</span><span><i class="sw dot hol"></i>flong</span><span><i class="sw line"></i>Same cost as the API's median run</span></div>
      <div class="scroll chart w-mid" id="c-nbridge"></div>
      <figcaption>Each dot is one session episode against pilot 11's five API runs of the same task and client, in cents at Haiku's list price, on log scales. Below the line the session cost less than the API's median run. Sessions took as many turns as the API's agent (0.98 of its mean) and wrote 0.78 of its output, 46% of it thinking; they ran at medium effort. This is why the study can compare the two clients, which share whatever the stand-in does, but cannot quote an API price.</figcaption>
    </figure>''')

# the ladder
rep('''<li class="decide"><span class="sn">Bridge</span><span class="amt">102 episodes</span>''', '''<li><span class="sn">Bridge</span><span class="amt">102 done</span>''')
between("<p>Haiku on pilot 11's 51 MCPMark tasks, both clients, with pilot 11's flong build and prompt. Not run to the end yet", "</div></li>",
        f'''<p>Haiku on pilot 11's 51 MCPMark tasks, both clients, with pilot 11's flong build and prompt. Ran on 9 Dec: 13 lanes answered 99 episodes in 15 minutes; 3 lost and {len(d["thrown"])} thrown away were run again.</p>
        <div class="gate"><b>Passed</b>flong against code mode {sgn(p1(A["sessions"]))} on sessions, inside pilot 11's {sgn(p1(A["apiCI"][0]))} to {sgn(p1(A["apiCI"][1]))}. The same result in {agree} of the {settled} episodes where the API's runs agreed.</div></li>''')
rep('''<li><span class="sn">Build and prompt</span>''', '''<li class="decide"><span class="sn">Build and prompt</span>''')
rep("Sessions that decline when the instructions are not their own prompt.</div></li>", "Sessions that decline when the instructions are not their own prompt.</div></li>".replace("</div></li>", "</div></li>"))
between("<figcaption>With one call a turn an episode took a median 53 to 66 seconds", "</figcaption>",
        f"<figcaption>In the bridge an episode took a median {st.median(secs):.0f} seconds and passed {st.median(tok) / 1e6:.2f} million tokens through the subscription, {sum(tok) / 1e6:.0f} million for the {len(rows)} kept. Nearly all of it is Claude Code's own prompt of about 46,000 tokens, read from the cache on every call. At that rate the study's 4,775 to 5,055 episodes pass about 3.4 billion tokens, nearly all read from the cache. A stand-in with only the shell would cut it: the open decision below.</figcaption>")

# what the bridge caught
between('<figure class="fig" id="n-launch">', "</figure>", f'''<figure class="fig" id="n-launch">
      <div class="fig-head"><span class="fno">What the bridge caught · 9 Dec</span><h3>Five faults surfaced in 102 episodes; each is fixed, and the episodes they touched were run again</h3></div>
      <div class="tblwrap">
      <table>
        <thead><tr><th>Fault</th><th>Episodes</th><th>What was done</th></tr></thead>
        <tbody>
          <tr><td>A request over 30,000 characters reached the session as its first 2 KB: Claude Code files a long command output and shows a preview.</td><td>15, in two of them the task itself</td><td>The relay prints a long request in parts of 24,000 characters and refuses an answer until every part is read. All 15 run again; none cut. Checked offline.</td></tr>
          <tr><td>A session called a tool of its own during the episode. Every such call was refused or rejected. Two had called a connector's <code>execute</code>, the name both clients give the tool that runs a program.</td><td>6</td><td>Thrown away and run again, as the rule says; none in the reruns. A stand-in that has only the shell would rule it out: the open decision.</td></tr>
          <tr><td>The reader priced what the model wrote as read from the cache on the next turn. The API bills it as written.</td><td>All</td><td>Fixed. Session cost rose from 0.67 to {ratio:.2f} of the API's mean, and the clients' difference moved from −14.4% to {sgn(p1(A["sessions"]))}.</td></tr>
          <tr><td>A scratch database took the name of one a stopped run had left: Postgres cut the name at the date.</td><td>2</td><td>The time stamp is kept whole. Run again.</td></tr>
          <tr><td>A session declined, or reported at length in place of the one word.</td><td>10 of the main run's 111 sessions</td><td>The workflow gave each such episode to a fresh session. One request went unanswered for 8 minutes; the relay ended that episode and it was run again.</td></tr>
          <tr><td>A session sent its first two commands in one message, so what Claude Code adds to a new session landed in the first request.</td><td>12</td><td>The reader takes off the measured 2,080 tokens and 22 more; those first requests then equal the bill.</td></tr>
        </tbody>
      </table>
      </div>
      <figcaption>Started by the message "Run the bridge", which every session reads ahead of its instructions; the same sentence should start every later launch. The two launches stopped earlier on 9 Dec ran under a message about something else, and about half their sessions declined. The 20 reruns used instructions one sentence longer, on requests that come in parts.</figcaption>
    </figure>''')

rep('''  <div class="grid2">
    <figure class="fig" id="f-fs">''', '''  <figure class="fig" id="n-standin">
    <div class="fig-head"><span class="fno">Open decision · the stand-in's own tools</span><h3>A stand-in that has only the shell cannot call another tool by mistake, and re-reads a shorter prompt on every call</h3></div>
    <div class="tblwrap">
    <table>
      <thead><tr><th>Question</th><th>Answer</th></tr></thead>
      <tbody>
        <tr><td>What would change?</td><td>Sessions are started as an agent type kept in the repository, <code>.claude/agents/model-standin.md</code>, with the shell as its only tool. Today they are general-purpose subagents with every tool of this session.</td></tr>
        <tr><td>Why?</td><td>Six of the bridge's first 102 episodes were thrown away for a call to a tool of the session's own. With no other tool there is nothing to call.</td></tr>
        <tr><td>What else does it buy?</td><td>Each call re-reads Claude Code's prompt, about 46,000 tokens with every tool described. Fewer tools is a shorter prompt; the saving is not measured. The stand-in also becomes one file the protocol can cite, the same for every episode.</td></tr>
        <tr><td>What does it cost?</td><td>The bridge passed with the general-purpose stand-in. Another stand-in needs its own check: stage 2's 60 episodes on pilot 11's build and prompt serve as one, against pilot 11's filesystem interval.</td></tr>
        <tr><td>Why is it a decision?</td><td>It adds a configuration file to the repository.</td></tr>
      </tbody>
    </table>
    </div>
  </figure>
  <div class="grid2">
    <figure class="fig" id="f-fs">''')
rep("<h3>One call a turn in place of two cuts an episode from 1.1 million tokens to between 0.6 and 0.8 million</h3>", "<h3>One call a turn in place of two cut an episode from 1.1 million tokens to 0.7 million in the bridge</h3>")
between("<figcaption>Median tokens a session passes through the subscription for one episode, and its median duration.", "</figcaption>",
        "<figcaption>Median tokens a session passes through the subscription for one episode, and its median duration. The session now sends its answer and receives the next request in one command; before, it wrote the answer to a file and then ran a second command.</figcaption>")
rep("ten amendments are needed before stage 3", "twelve amendments are needed before stage 3")
i = s.index("<tr><td>Agent prompt</td>"); j = s.index("</tr>", i) + 5
s = s[:j] + '''
        <tr><td>Long requests</td><td>Sent whole to the API.</td><td>Printed to the session in parts of 24,000 characters, each by its own command; an answer is refused until all are read. The parts joined are the request.</td></tr>
        <tr><td>Episodes thrown away</td><td>None: the API's agent has only the task's tools.</td><td>An episode whose session called any tool of its own before the episode ended, or was shown less than a whole request, is thrown away and run again.</td></tr>''' + s[j:]

# charts
lo, hi = 0.1, 20
between("/* session episodes beside pilot 11's API episodes */", "})();", "/* session episodes beside pilot 11's API episodes */\n(function(){\n  const D=" + json.dumps(pts, separators=(",", ":")) + f''';
  const W=480,H=380,x0=56,x1=462,y0=24,y1=330,lo={lo},hi={hi},L=v=>Math.log(Math.max(lo,Math.min(hi,v))/lo)/Math.log(hi/lo),X=v=>x0+(x1-x0)*L(v),Y=v=>y1-(y1-y0)*L(v);
  const s=svg('c-nbridge',W,H,'Cost of each session episode against the median of five API episodes of the same task and client, on log scales');
  [.1,.2,.5,1,2,5,10].forEach(v=>{{el('line',{{x1:X(v),x2:X(v),y1:y0,y2:y1,class:'grid'}},s);el('line',{{x1:x0,x2:x1,y1:Y(v),y2:Y(v),class:'grid'}},s);
    txt(s,X(v),y1+16,v+'¢',{{class:'tick','text-anchor':'middle'}});txt(s,x0-8,Y(v)+4,v+'¢',{{class:'tick','text-anchor':'end'}});}});
  el('line',{{x1:X(lo),y1:Y(lo),x2:X(hi),y2:Y(hi),class:'base'}},s);
  txt(s,(x0+x1)/2,H-8,'Pilot 11: median of five API runs',{{class:'tick','text-anchor':'middle'}});
  txt(s,x0+6,y0+12,'session dearer',{{class:'tick'}});txt(s,x1-6,y1-8,'session cheaper',{{class:'tick','text-anchor':'end'}});
  D.forEach(d=>{{const x=X(d[4]),y=Y(d[2]);
    el('line',{{x1:X(d[3]),x2:X(d[5]),y1:y,y2:y,class:'s-mute','stroke-width':1,opacity:.35}},s);
    el('circle',{{cx:x,cy:y,r:4,class:d[1]==='flong'?'hollowbar':'f-ink'}},s);
    hitDot(s,x,y,d[2].toFixed(2)+'¢ on a session; API '+d[3].toFixed(2)+'¢ to '+d[5].toFixed(2)+'¢, median '+d[4].toFixed(2)+'¢',d[0]+', '+d[1]+(d[6]?', passed':', failed')+' (API passed '+d[7]+' of 5)');}});
  table('n-bridge',['Task','Client','Session','API, lowest of five','API, median','API, highest','Session','API passes of 5'],D.map(d=>[d[0],d[1],d[2].toFixed(2)+'¢',d[3].toFixed(2)+'¢',d[4].toFixed(2)+'¢',d[5].toFixed(2)+'¢',d[6]?'passed':'failed',d[7]]));
}})();

forest('c-nresult','n-result',[
  ['All {A["tasks"]} tasks · sessions',{est(A)},'ink'],['All {A["tasks"]} tasks · pilot 11',{ref(A)},'mute'],
  ['Filesystem, {F["tasks"]} · sessions',{est(F)},'ink'],['Filesystem, {F["tasks"]} · pilot 11',{ref(F)},'mute'],
  ['Postgres, {P["tasks"]} · sessions',{est(P)},'ink'],['Postgres, {P["tasks"]} · pilot 11',{ref(P)},'mute'],
],-35,15,[-30,-20,-10,0,10],'Cost of flong against code mode on sessions and on pilot 11 bills, with 95% intervals');''')

ks = sorted(diffs)
between("/* first request: session count less pilot 11's bill */", "})();", "/* later requests: session count less pilot 11's bill */\n(function(){\n  const D=" + json.dumps([[k, diffs[k]] for k in ks]) + f''';
  const W=480,rh=30,top=8,H=top+D.length*rh+4,x0=150,x1=390,m=Math.max(...D.map(d=>d[1])),X=v=>x0+(x1-x0)*v/m;
  const s=svg('c-ncount',W,H,'Later requests by the difference between the session count and the billed count, in tokens');
  D.forEach((d,i)=>{{const y=top+i*rh,lab=d[0]===0?'Equal to the bill':(d[0]>0?d[0]+' over':(-d[0])+' under');
    txt(s,x0-10,y+17,lab,{{class:'rowlab','text-anchor':'end'}});bar(s,x0,y+4,X(d[1])-x0,18,d[0]===0?'f-ink':'f-mute');txt(s,X(d[1])+8,y+17,d[1]+' turns',{{class:d[0]===0?'val':'valm'}});
    hitRect(s,x0,y,x1-x0,rh-4,d[1]+' of {matched} turns',lab);}});
  table('n-count',['Session count less the bill, tokens','Turns'],D.map(d=>[d[0],d[1]]));
}})();''')

between("/* subscription tokens per episode */", "})();", f'''/* subscription tokens per episode */
(function(){{
  const D=[['Two calls a turn · 12 episodes',1.106,104,'f-mute'],['One call a turn · trial of 4',.610,53,'f-mute'],['One call a turn · the bridge, {len(rows)}',{st.median(tok) / 1e6:.3f},{st.median(secs):.0f},'f-ink']];
  const W=480,rh=46,top=28,H=top+D.length*rh,x0=206,x1=400,X=v=>x0+(x1-x0)*v/1.2;
  const s=svg('c-ntokens',W,H,'Median subscription tokens per episode with two calls a turn and with one');
  [0,.4,.8,1.2].forEach(v=>{{el('line',{{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'}},s);txt(s,X(v),14,v?v.toFixed(1)+'M':'0',{{class:'tick','text-anchor':'middle'}});}});
  D.forEach((d,i)=>{{const y=top+i*rh+6;txt(s,x0-10,y+17,d[0],{{class:'rowlab','text-anchor':'end'}});bar(s,x0,y+2,X(d[1])-x0,22,d[3]);
    txt(s,X(d[1])+8,y+17,d[1].toFixed(2)+'M · '+d[2]+' s',{{class:'val'}});hitRect(s,x0,y,x1-x0,rh-10,d[1].toFixed(2)+' million tokens, '+d[2]+' seconds',d[0]);}});
  table('n-tokens',['Batch','Tokens through the subscription, median','Seconds, median'],D.map(d=>[d[0],d[1].toFixed(2)+' million',d[2]]));
}})();''')

assert "—" not in s[s.index('<section id="now">'):s.index('id="n-holds"')], "em dash in the new section"
open(page, "w").write(s)
print("patched", len(s), "| points", len(pts), "| max session cents", max(p[2] for p in pts), "| max api cents", max(p[5] for p in pts), "| ratio", round(ratio, 3), "| later", dict(diffs), "| agree", agree, settled, "| pass", passes, {k: round(v, 3) for k, v in api_pass.items()})
