"""Write the shell-only stand-in's set-up and its trial into the plan page.

    python page_standin.py <index.html> <trial 1 report.json> <trial 2 report.json> <bridge report.json> <bridge first-call prompt, median>

Every replacement must match exactly once, or nothing is written.
"""
import json, re, statistics as st, sys

page_path, t1_path, t2_path, bridge_path, old_prompt = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5])
page = open(page_path).read()
t1, t2, bridge = json.load(open(t1_path)), json.load(open(t2_path)), json.load(open(bridge_path))
rows = t1["rows"] + t2["rows"]
n1, n2, n = len(t1["rows"]), len(t2["rows"]), len(rows)
measured = [r for r in rows if r["first"] is not None and r["bill"] is not None]
same = sum(1 for r in measured if r["first"] == r["bill"])
off = [r for r in measured if r["first"] != r["bill"]]
assert all(r["parts"] and r["first"] - r["bill"] == 3 for r in off), off
stray1, stray2 = t1["summary"]["stray"], t2["summary"]["stray"]
denied = sum(1 for r in rows if r["denied"])
assert not any(r["otherCommands"] for r in rows)
new_prompt = int(st.median(r["firstPrompt"] for r in t2["rows"]))
est = [r["sessionTokens"] - r["calls"] * (old_prompt - new_prompt) for r in bridge["rows"]]
est_median, ratio = st.median(est), sum(est) / sum(r["sessionTokens"] for r in bridge["rows"])
calls_median = int(st.median(r["calls"] for r in bridge["rows"]))
tasks = len({r["task"] for r in rows})
word = lambda k: ["none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"][k] if k <= 10 else str(k)
print(f"episodes {n} ({n1} + {n2}), first request same {same} of {len(measured)}, stray {stray1} of {n1} then {stray2} of {n2}, refused {denied} of {n}, prompt {new_prompt} against {old_prompt}, estimate {est_median:.0f} per episode, ratio {ratio:.3f}")


def swap(old, new, count=1):
    global page
    assert page.count(old) == count, (page.count(old), old[:80])
    page = page.replace(old, new)


# the figure
start = page.index('  <figure class="fig" id="n-standin">')
end = page.index("</figure>", start) + len("</figure>")
figure = f"""  <figure class="fig" id="n-standin">
    <div class="fig-head"><span class="fno">Set up 10 Dec · a stand-in that has only the shell</span><h3>The shell-only stand-in re-reads {round(new_prompt, -2):,} tokens on each call where the general-purpose one re-read {round(old_prompt, -2):,}, and its first requests still equal the bills</h3></div>
    <div class="scroll chart w-mid" id="c-nstandin"></div>
    <div class="tblwrap">
    <table>
      <thead><tr><th>Check</th><th>Result</th></tr></thead>
      <tbody>
        <tr><td>The definition</td><td><code>bench/arms/.claude/agents/model-standin.md</code>: the shell is its only tool, it reads no CLAUDE.md, and its own prompt is three short paragraphs. The launcher names the model and the effort.</td></tr>
        <tr><td>Does it load?</td><td>A Claude Code process started after the file was written lists the type and gives it one tool: no connector and no skill. The session that ran the bridge started before the file existed, and does not list the type until it is restarted.</td></tr>
        <tr><td>First request against pilot 11's bill</td><td>The same in {same} of {len(measured)} episodes. The other {word(len(off))} came in two parts and are 3 tokens over, as in the bridge.</td></tr>
        <tr><td>Calls to anything but the shell</td><td>{stray1} of the first {n1} sessions called one of the benchmark's tools as their own. Claude Code answered "No such tool available" and nothing ran. The definition then gained a sentence saying those tools are the benchmark's: {word(stray2)} in the next {n2}. No session ran a command that was not the relay's.</td></tr>
        <tr><td>Whole episodes</td><td>Not measured yet. The trial reached the new type the only way open to it, one headless Claude Code process per episode. Claude Code asks for approval of a command that holds braces and quotes, a headless process has nobody to ask, and {denied} of {n} sessions were refused an answer that held a program or JSON. Most stopped and said so; some changed how they worked on the task. No episode of the trial is used.</td></tr>
        <tr><td>What stage 2 uses</td><td>Subagents of the new type, started by the workflow as in the bridge, where the same commands ran without a refusal. The first episode runs alone, and the run stops there if the type is missing or the episode goes unanswered. Stage 2's 60 episodes on pilot 11's build and prompt are this stand-in's check against pilot 11.</td></tr>
      </tbody>
    </table>
    </div>
    <figcaption>Tokens in a session's prompt on its first call, before any request: the median of the bridge's general-purpose sessions and of the trial's shell-only ones in their final wording. A session re-reads that prompt on every call, {calls_median} calls in the bridge's median episode. Trial, 10 Dec: {n} episodes of {tasks} bridge tasks on Haiku, pilot 11's build and prompt, {n1} with the first wording and {n2} with the final one.</figcaption>
  </figure>"""
page = page[:start] + figure + page[end:]

# its chart, after the tokens chart
chart = f"""
/* the stand-in's prompt on its first call */
(function(){{
  const D=[['General-purpose subagent · the bridge',{old_prompt},'f-mute'],['Shell-only stand-in · the trial',{new_prompt},'f-ink']];
  const W=480,rh=46,top=28,H=top+D.length*rh,x0=236,x1=400,X=v=>x0+(x1-x0)*v/50000;
  const s=svg('c-nstandin',W,H,'Tokens in a session prompt on its first call, for the general-purpose subagent and the shell-only stand-in');
  [0,25000,50000].forEach(v=>{{el('line',{{x1:X(v),x2:X(v),y1:top-6,y2:H-4,class:v?'grid':'base'}},s);txt(s,X(v),14,v?(v/1000)+'k':'0',{{class:'tick','text-anchor':'middle'}});}});
  D.forEach((d,i)=>{{const y=top+i*rh+6;txt(s,x0-10,y+17,d[0],{{class:'rowlab','text-anchor':'end'}});bar(s,x0,y+2,X(d[1])-x0,22,d[2]);
    txt(s,X(d[1])+8,y+17,num(d[1]),{{class:'val'}});hitRect(s,x0,y,x1-x0,rh-10,num(d[1])+' tokens',d[0]);}});
  table('n-standin',['Session','Tokens in the prompt on its first call'],D.map(d=>[d[0],num(d[1])]));
}})();
"""
swap("\n/* filesystem episodes that lost a turn to the fs restriction, pilot 11 */", chart + "\n/* filesystem episodes that lost a turn to the fs restriction, pilot 11 */")

# the tokens chart: an estimate for the new stand-in
est_m = round(est_median / 1e6, 2)
swap("['One call a turn · the bridge, 102',0.687,55,'f-ink']];", f"['One call a turn · the bridge, 102',0.687,55,'f-ink'],['Shell-only stand-in · estimate',{est_m},null,'f-tint']];")
swap("txt(s,X(d[1])+8,y+17,d[1].toFixed(2)+'M · '+d[2]+' s',{class:'val'});hitRect(s,x0,y,x1-x0,rh-10,d[1].toFixed(2)+' million tokens, '+d[2]+' seconds',d[0]);});",
     "txt(s,X(d[1])+8,y+17,d[1].toFixed(2)+'M · '+(d[2]?d[2]+' s':'estimate'),{class:'val'});hitRect(s,x0,y,x1-x0,rh-10,d[1].toFixed(2)+' million tokens, '+(d[2]?d[2]+' seconds':'an estimate'),d[0]);});")
swap("D.map(d=>[d[0],d[1].toFixed(2)+' million',d[2]]));", "D.map(d=>[d[0],d[1].toFixed(2)+' million',d[2]||'not measured']));")
swap("<h3>One call a turn in place of two cut an episode from 1.1 million tokens to 0.7 million in the bridge</h3>",
     f"<h3>One call a turn cut an episode from 1.1 million tokens to 0.7 million; the shell-only stand-in should bring it near {est_m:.1f} million</h3>")
swap("before, it wrote the answer to a file and then ran a second command.</figcaption>",
     f"before, it wrote the answer to a file and then ran a second command. The last bar is an estimate and no measurement: the bridge's 102 episodes with the same calls and the shell-only stand-in's prompt of {new_prompt:,} tokens in place of {old_prompt:,}. At that rate the whole study passes about {3.4 * ratio:.1f} billion tokens where the bridge's rate gave 3.4 billion.</figcaption>")

# the bridge's fault table and the amendments
swap("A stand-in that has only the shell would rule it out: the open decision.", "A stand-in that has only the shell can reach no other tool: set up on 10 Dec, below.")
swap("twelve amendments are needed before stage 3", "thirteen amendments are needed before stage 3")
swap("<td>An episode whose session called any tool of its own before the episode ended, or was shown less than a whole request, is thrown away and run again.</td></tr>",
     "<td>An episode whose session made any call but the relay's commands before the episode ended, one Claude Code rejects included, or was shown less than a whole request, is thrown away and run again.</td></tr>\n"
     "        <tr><td>The stand-in</td><td>None: the API's agent is the model.</td><td>A Claude Code subagent of the type <code>bench/arms/.claude/agents/model-standin.md</code>, quoted whole in the protocol: the shell is its only tool. Its text is frozen with the build and the prompt after stage 2.</td></tr>")
open(page_path, "w").write(page)
print("page written")
