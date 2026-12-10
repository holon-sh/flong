export const meta = {
  name: 'session-run-episodes',
  description: 'Answer benchmark episodes lane by lane: one Haiku subagent per episode, a lane in order, a declined episode offered again',
  phases: [{ title: 'Episodes', detail: 'one subagent per episode; each lane runs its episodes one after another' }],
}
// args: { brief: the text of `session-relay.mts brief /LANEDIR 77777`, lanes: [{ name, dir, episodes }] }
// Start the runners first (tools/start_lanes.sh): each waits 480 seconds for an answer.
// A session that stops to ask instead of answering is followed by a fresh one for the same episode, twice at most.
// If the first had answered part of the episode, the relay ends that episode when the second arrives (its `ready`),
// so no episode is ever answered by two sessions.
phase('Episodes')
const done = (r) => typeof r === 'string' && /^\s*done\b/i.test(r)
const results = await parallel(args.lanes.map((lane) => async () => {
  const out = []
  for (let ep = 1; ep <= lane.episodes; ep++) {
    const prompt = args.brief.split('/LANEDIR').join(lane.dir).split('77777').join(String(ep))
    let got = 'lost'
    for (let t = 1; t <= 3; t++) {
      const r = await agent(prompt, { label: lane.name + ' e' + ep + (t > 1 ? ' again' : ''), phase: 'Episodes', model: 'haiku', effort: 'medium', agentType: 'general-purpose' })
      if (done(r)) { got = t === 1 ? 'done' : 'done, session ' + t; break }
      got = 'declined: ' + String(r).slice(0, 80)
    }
    out.push(got)
  }
  return { lane: lane.name, out }
}))
const all = results.filter(Boolean).flatMap((r) => r.out)
log(all.filter((x) => x === 'done').length + ' of ' + all.length + ' episodes answered by their first session')
return results
