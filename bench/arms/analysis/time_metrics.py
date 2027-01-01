"""Measures of how long an episode takes that do not depend on how fast the vendor is that day: turns, the model's
tool calls, server calls, output tokens, prompt tokens, failed turns and their share, turns to the first program that
works, beside recorded seconds. Per metric: levels for raw and flong-next, the four planned effects with 95%
intervals (task-clustered bootstrap, 2000 draws, seed 7; equal weight per model, benchmarks 127:210), signal against
noise beside cost's, how well turns and output tokens explain seconds, and the correlation with the cost effect.

    python analysis/time_metrics.py results/pilot-v11
"""
import json, math, collections, random, re, os, sys, statistics as st

def solve(A, b):  # Gaussian elimination with partial pivoting
    n = len(A); A = [row[:] + [b[i]] for i, row in enumerate(A)]
    for i in range(n):
        p = max(range(i, n), key=lambda r: abs(A[r][i])); A[i], A[p] = A[p], A[i]
        for r in range(n):
            if r != i:
                f = A[r][i] / A[i][i]; A[r] = [x - f * y for x, y in zip(A[r], A[i])]
    return [A[i][n] / A[i][i] for i in range(n)]
def ols(X, y):
    k = len(X[0]); XtX = [[sum(r[i] * r[j] for r in X) for j in range(k)] for i in range(k)]; Xty = [sum(r[i] * v for r, v in zip(X, y)) for i in range(k)]
    beta = solve(XtX, Xty); my = sum(y) / len(y)
    return beta, 1 - sum((v - sum(b * x for b, x in zip(beta, r))) ** 2 for r, v in zip(X, y)) / sum((v - my) ** 2 for v in y)
def corr(a, b):
    ma, mb = sum(a) / len(a), sum(b) / len(b)
    return sum((x - ma) * (y - mb) for x, y in zip(a, b)) / math.sqrt(sum((x - ma) ** 2 for x in a) * sum((y - mb) ** 2 for y in b))
R = sys.argv[1].rstrip('/')
ARMS = ['raw', 'raw-compact', 'flong-next-full', 'flong-next']
# Every model in the records is analysed: the Claude models first, then the others by name. (A fixed list of the
# three Claude models left the other vendors' models out without a word.)
CLAUDE = ['claude-haiku-5-5', 'claude-sonnet-5-5', 'claude-opus-5-5']
short = lambda m: m.split('-')[1] if m.startswith('claude-') else m.split('-')[0]
NP = {'mcpmark': 127, 'atlas-all': 210}
LOGM = ['cost', 'turns', 'modelCalls', 'serverCalls', 'outTok', 'promptTok', 'seconds', 'refTime']
REF = {'claude-haiku-5-5': (1.88, 283), 'claude-sonnet-5-5': (1.70, 214), 'claude-opus-5-5': (2.39, 152)}  # s/turn, tok/s from section 4; another model's are fitted below
DIFM = ['failTurns', 'failShare', 'firstOk']                                             # differences
eps = []; miss = 0; caveat = collections.Counter()
for b in NP:
    for l in open(f'{R}/{b}/runs.jsonl'):
        r = json.loads(l)
        if r['arm'] not in ARMS: continue
        if r.get('harnessError'): caveat['harnessError'] += 1; continue
        tid = re.sub(r'[^\w.-]', '_', r['task'])
        f = f"{R}/{b}/transcripts/{r['model']}__{tid}__{r['rep']}__{r['arm']}.json"
        if not os.path.exists(f): miss += 1; continue
        t = json.load(open(f)); ms = t['messages']
        uses = 0; toolTurns = 0; failTurns = 0; firstOk = None; names = {}; par = 0
        for i, m in enumerate(ms):
            if m['role'] != 'assistant' or isinstance(m['content'], str): continue
            tu = [x for x in m['content'] if x.get('type') == 'tool_use']
            if not tu: continue
            toolTurns += 1; uses += len(tu); par += len(tu) > 1
            for x in tu: names[x['id']] = x['name']
            res = [x for x in (ms[i + 1]['content'] if i + 1 < len(ms) and isinstance(ms[i + 1]['content'], list) else []) if x.get('type') == 'tool_result']
            if any(x.get('is_error') for x in res): failTurns += 1
            if firstOk is None and any(names.get(x['tool_use_id']) == 'execute' and not x.get('is_error') for x in res): firstOk = toolTurns
        if r['stop'] != 'answered': caveat['stop=' + r['stop']] += 1
        if r['programs'] == 0: caveat['zero programs'] += 1
        if firstOk is None: caveat['no successful execute'] += 1
        if par: caveat['episodes with a parallel-call turn'] += 1
        if toolTurns != r['turns'] - (1 if r['stop'] in ('answered', 'max_tokens') else 0): caveat['toolTurns != turns-1'] += 1
        eps.append(dict(b=b, m=r['model'], t=r['task'], a=r['arm'], rep=r['rep'], cost=r.get('costUsdTiered', r['costUsd']), turns=r['turns'], modelCalls=uses, serverCalls=r['toolCalls'],
                        outTok=r['outputTokens'], promptTok=sum(p[0] + p[1] + p[2] for p in r['perTurn']), seconds=r['seconds'], failTurns=failTurns,
                        failShare=100 * failTurns / toolTurns if toolTurns else float('nan'), firstOk=firstOk if firstOk is not None else float('nan'),
                        toolTurns=toolTurns, passed=r['pass']))
M = [m for m in CLAUDE if any(e['m'] == m for e in eps)] + sorted({e['m'] for e in eps} - set(CLAUDE))
# refTime, seconds at a fixed speed: turns x seconds a turn + output tokens / tokens a second. A model with no
# reference speeds takes those fitted to its own records (the regression of section 4), or has no refTime.
for m in M:
    if m in REF: continue
    E = [e for e in eps if e['m'] == m]
    try:
        beta, _ = ols([[1.0, float(e['turns']), float(e['outTok'])] for e in E], [e['seconds'] for e in E])
        REF[m] = (beta[1], 1 / beta[2]) if beta[1] > 0 and beta[2] > 0 else None
    except (ZeroDivisionError, ValueError, IndexError): REF[m] = None
    print(f"{m}: reference speeds fitted to its own records: " + (f"{REF[m][0]:.2f} s/turn, {REF[m][1]:.0f} tok/s" if REF[m] else "none could be fitted, so it has no refTime"))
for e in eps: e['refTime'] = REF[e['m']][0] * e['turns'] + e['outTok'] / REF[e['m']][1] if REF[e['m']] else float('nan')
print(f'episodes {len(eps)}  transcripts missing {miss}  caveats {dict(caveat)}')
ALL = LOGM + DIFM
cell = collections.defaultdict(lambda: collections.defaultdict(list))
for e in eps:
    for k in ALL:
        if not (isinstance(e[k], float) and math.isnan(e[k])): cell[(e['b'], e['m'], e['t'], e['a'])][k].append(e[k])
mean = {k: {x: st.mean(v[x]) for x in v} for k, v in cell.items()}
zero = collections.Counter()
def val(k, x):
    v = mean[k].get(x)
    if v is None: return None
    if x in LOGM:
        if v <= 0: zero[x] += 1; return None
        return math.log(v)
    return v
def con(b, m, t, x):
    g = {a: val((b, m, t, a), x) if (b, m, t, a) in mean else None for a in ARMS}
    if any(v is None for v in g.values()): return None
    r, rc, ff, f = g['raw'], g['raw-compact'], g['flong-next-full'], g['flong-next']
    return dict(headline=f - r, brevity=.5 * ((rc - r) + (f - ff)), typing=.5 * ((ff - r) + (f - rc)), interaction=(f - ff) - (rc - r))
keys = sorted({(b, t) for (b, m, t, a) in mean})
D = {x: {k: {m: c for m in M if (c := con(k[0], m, k[1], x))} for k in keys} for x in ALL}
def est(ks, x, c):
    cm = collections.defaultdict(list)
    for k in ks:
        for m, v in D[x][k].items(): cm[(k[0], m)].append(v[c])
    mu = {k: st.mean(v) for k, v in cm.items()}
    return st.mean(sum(mu[(b, m)] * NP[b] for b in NP if (b, m) in mu) / sum(NP[b] for b in NP if (b, m) in mu) for m in M if any((b, m) in mu for b in NP))
fmt = lambda x, v: (f'{100 * (math.exp(v) - 1):+.1f}%' if x in LOGM else f'{v:+.2f}')
print('\n1. levels (mean of task means): raw -> flong-next')
for x in ALL:
    row = []
    for b in NP:
        for m in M:
            lv = lambda a: st.mean([mean[(b, m, t, a)][x] for (bb, t) in keys if bb == b and (b, m, t, a) in mean and x in mean[(b, m, t, a)]] or [float('nan')])
            row.append(f"{b[:5]}/{short(m)[:3]} {lv('raw'):.4g}->{lv('flong-next'):.4g}")
    print(f'  {x:11s}', ' | '.join(row))
print('\n2-3. pooled effects (plan weights), 95% CI; headline |est|/SE; per-cell headline est (|t|)')
SN = {}
for x in ALL:
    out = []
    for c in ('headline', 'brevity', 'typing', 'interaction'):
        random.seed(7); bs = [est(random.choices(keys, k=len(keys)), x, c) for _ in range(2000)]; s = sorted(bs); e = est(keys, x, c)
        out.append(f'{c[:5]} {fmt(x, e)} ({fmt(x, s[50])}, {fmt(x, s[1950])})')
        if c == 'headline': SN[x] = abs(e) / st.pstdev(bs)
    cells = []
    for b in NP:
        for m in M:
            v = [D[x][k][m]['headline'] for k in keys if k[0] == b and m in D[x][k]]
            if len(v) < 2: continue
            mu = st.mean(v); se = st.stdev(v) / math.sqrt(len(v))
            cells.append(f"{b[:1]}/{short(m)[:3]} {fmt(x, mu)}({abs(mu) / se:.1f})" if se > 0 else f"{b[:1]}/{short(m)[:3]} {fmt(x, mu)}")
    print(f'  {x:11s} S/N {SN[x]:.2f} | ' + ' | '.join(out)); print('              cells: ' + ' '.join(cells))
print('  zeros dropped from log metrics:', dict(zero))
print('\n4. OLS seconds ~ turns + outTok (+ serverCalls)')
for m in M:
    E = [e for e in eps if e['m'] == m]; y = [e['seconds'] for e in E]
    for cols in (['turns'], ['outTok'], ['turns', 'outTok'], ['turns', 'outTok', 'serverCalls']):
        X = [[1.0] + [float(e[c]) for c in cols] for e in E]; beta, r2 = ols(X, y)
        d = dict(zip(cols, beta[1:]))
        print(f"  {short(m):8s} n={len(E)} {'+'.join(cols):26s} R2={r2:.2f} intercept={beta[0]:.1f}s" + (f" s/turn={d['turns']:.2f}" if 'turns' in d else '') + (f" tok/s={1 / d['outTok']:.0f}" if 'outTok' in d and d['outTok'] > 0 else '') + (f" s/serverCall={d['serverCalls']:.3f}" if 'serverCalls' in d else ''))
print('  run-to-run CV within model/task/arm (groups with >=2 runs): median CV')
for m in M:
    g = collections.defaultdict(list)
    for e in eps:
        if e['m'] == m: g[(e['b'], e['t'], e['a'])].append(e)
    cv = lambda x: st.median(st.stdev([e[x] for e in v]) / st.mean([e[x] for e in v]) for v in g.values() if len(v) >= 2 and st.mean([e[x] for e in v]) > 0)
    if any(len(v) >= 2 for v in g.values()): print(f"  {short(m):8s} " + ' '.join(f'{x}={cv(x):.2f}' for x in ('seconds', 'refTime', 'turns', 'modelCalls', 'outTok', 'promptTok', 'cost')))
print('\n5. correlation of per-task headline effects with cost')
for x in ('turns', 'outTok', 'refTime', 'promptTok', 'seconds', 'failTurns', 'failShare', 'firstOk', 'modelCalls'):
    row = []; allp = []
    for b in NP:
        for m in M:
            p = [(D[x][k][m]['headline'], D['cost'][k][m]['headline']) for k in keys if k[0] == b and m in D[x][k] and m in D['cost'][k]]
            if len(p) < 3: continue
            allp += p; row.append(f"{b[:1]}/{short(m)[:3]} {corr(*zip(*p)):+.2f}")
    print(f'  {x:10s} all {corr(*zip(*allp)):+.2f} | ' + ' '.join(row))
print('\n6. parallel calls: modelCalls/toolTurns by model;  failShare denominators')
for m in M:
    E = [e for e in eps if e['m'] == m]
    print(f"  {short(m):8s} calls/toolTurn={sum(e['modelCalls'] for e in E) / sum(e['toolTurns'] for e in E):.3f} serverCalls/modelCall={sum(e['serverCalls'] for e in E) / sum(e['modelCalls'] for e in E):.2f} episodes with 0 failed turns={100 * sum(e['failTurns'] == 0 for e in E) / len(E):.0f}% pass={100 * sum(e['passed'] for e in E) / len(E):.0f}%")
