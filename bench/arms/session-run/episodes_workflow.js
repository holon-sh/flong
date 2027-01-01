export const meta = {
  name: 'session-run-episodes',
  description: 'Answer benchmark episodes lane by lane: one shell-only stand-in subagent per episode, a lane in order, a declined episode offered again',
  phases: [
    { title: 'First episode', detail: 'one episode alone: the run stops here if the stand-in type is missing or the episode is not answered' },
    { title: 'Episodes', detail: 'one subagent per episode; each lane runs its episodes one after another' },
  ],
}
// args: { brief, lanes: [{ name, dir, episodes } | { name, segments: [{ dir, episodes }] }], model, effort, agentType }
//   brief      the text of `session-relay.mts brief /LANEDIR 77777`
//   lanes      a lane is one relay folder and its number of episodes, or several folders answered one after another
//              (a chain of runners that follow each other: stage2_chain.sh). In place of a number, episodes may give
//              each episode's reasoning effort in order, one letter each: l, m or h (stage3_args.py, from the
//              runner's --plan)
//   model      'haiku' | 'sonnet' | 'opus'; effort 'low' | 'medium' | 'high', for episodes that name none
//   agentType  the stand-in's type; the default is the shell-only one in bench/arms/.claude/agents/model-standin.md.
//              A session started before that file existed does not list it: the first episode fails and nothing else starts.
// Start the runners first (start_lanes.sh, stage2_start.sh): each waits 480 seconds for an answer.
// A session that stops to ask instead of answering is followed by a fresh one for the same episode, twice at most.
// If the first had answered part of the episode, the relay ends that episode when the second arrives (its `ready`),
// so no episode is ever answered by two sessions.
const type = args.agentType || 'model-standin'
const model = args.model || 'haiku'
const effort = args.effort || 'medium'
const LEVEL = { l: 'low', m: 'medium', h: 'high' }
const levels = (episodes) => {
  if (typeof episodes !== 'string') return Array.from({ length: episodes }, () => effort)
  const named = episodes.split('').map((c) => LEVEL[c])
  if (named.includes(undefined)) throw new Error('episodes "' + episodes + '" names a level that is not l, m or h')
  return named
}
const done = (r) => typeof r === 'string' && /^\s*done\b/i.test(r)
// A lane's episodes in order: [{ dir, ep, label }]
const steps = (lane) => (lane.segments || [{ dir: lane.dir, episodes: lane.episodes }]).flatMap((s, k) =>
  levels(s.episodes).map((level, i) => ({ dir: s.dir, ep: i + 1, effort: level, label: lane.name + (lane.segments ? ' ' + s.dir.split('/').pop() : '') + ' e' + (i + 1) })))
const episode = async (step, phaseName) => {
  const prompt = args.brief.split('/LANEDIR').join(step.dir).split('77777').join(String(step.ep))
  let got = 'lost'
  for (let t = 1; t <= 3; t++) {
    const r = await agent(prompt, { label: step.label + (t > 1 ? ' again' : ''), phase: phaseName, model, effort: step.effort, agentType: type })
    if (done(r)) { got = t === 1 ? 'done' : 'done, session ' + t; break }
    got = 'declined: ' + String(r).slice(0, 80)
  }
  return got
}

phase('First episode')
const first = args.lanes[0]
let opening
try { opening = await episode(steps(first)[0], 'First episode') } catch (e) { opening = 'failed: ' + String(e && e.message ? e.message : e).slice(0, 200) }
if (!opening.startsWith('done')) {
  log('stopped after the first episode: ' + opening)
  return { stopped: true, lane: first.name, first: opening }
}

phase('Episodes')
const results = await parallel(args.lanes.map((lane, i) => async () => {
  const todo = steps(lane)
  const out = i === 0 ? [opening] : []
  for (let k = out.length; k < todo.length; k++) out.push(await episode(todo[k], 'Episodes'))
  return { lane: lane.name, out }
}))
const all = results.filter(Boolean).flatMap((r) => r.out)
log(all.filter((x) => x === 'done').length + ' of ' + all.length + ' episodes answered by their first session')
return results
