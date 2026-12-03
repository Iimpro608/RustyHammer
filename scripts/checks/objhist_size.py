"""How much the things' histories weigh and cost, by port: a scripted session, not a proof of the card.

new: a map from «Новая карта», 300 blocks, 2000 edits spread over them (moves, turns, a face's material, a free
     turn), saved and opened again: entries, bytes per entry in memory and on disk, main-thread time per step.
wf:  a sandbox copy of Widows Field, 300 edits on 150 of its own blocks and 150 props, saved, opened again.
steps: 5000 undo steps on one map: the time spent matching the undo stacks per step, early and late, to show
     it does not grow with the length of the history.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python objhist_size.py new
    TER_EXE=<exe> TER_SB=<sandbox> TER_PORT=<port> python objhist_size.py wf
"""
import os, random, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import freegeo as G  # noqa: E402

MODE = sys.argv[1] if len(sys.argv) > 1 else 'new'
rng = random.Random(7)
MATS = ['concrete/concretefloor001a', 'brick/brickwall001a', 'wood/woodfloor005a', 'metal/metalfloor001a']


def session(e, brushes, props, n, label):
    t0 = time.time()
    kinds = {}
    for _ in range(n):
        r = rng.random()
        if props and r < 0.3:
            e.call(cmd='move', ids=[rng.choice(props)], delta=[rng.choice([-32, 16, 64]), rng.choice([0, 32]), 0])
            k = 'prop move'
        else:
            b = rng.choice(brushes)
            e.call(cmd='brush', op='select', brush=b)
            if r < 0.7:
                e.call(cmd='brush', op='move', delta=[rng.choice([-16, 8, 32, 64]), rng.choice([0, 16, -8]), rng.choice([0, 0, 8])])
                k = 'move'
            elif r < 0.8:
                e.call(cmd='brush', op='rotate', deg=rng.choice([15, 45, 90]))
                k = 'turn'
            elif r < 0.95:
                e.call(cmd='face', op='select', brush=b, side=rng.randrange(6))
                e.call(cmd='face', op='material', material=rng.choice(MATS))
                e.call(cmd='face', op='clear')
                k = 'material'
            else:
                e.call(cmd='brush', op='rotate', deg=5)
                k = 'free turn'
        kinds[k] = kinds.get(k, 0) + 1
    wall = time.time() - t0
    st = e.call(cmd='objhist', op='flush')
    s = st['stats']
    print(f'{label}: {n} edits {kinds} in {wall:.1f} s')
    print(f'  things {st["things"]}, entries {st["entries"]}, in memory {st["raw_bytes"]} B ({st["raw_bytes"] / max(1, st["entries"]):.0f} B/entry), '
          f'file {st["file_bytes"]} B ({(st["file_bytes"] or 0) / max(1, st["entries"]):.1f} B/entry on disk)')
    print(f'  main thread per step: max {s["max_us"]} us, mean {s["total_us"] / max(1, s["steps"]):.0f} us over {s["steps"]} steps; '
          f'{s["flushes"]} flushes, {s["compacted"]} rewrites, {s["written"]} B handed to the writer')


def reopen(e, path, wait):
    e.call(cmd='save')
    t0 = time.time()
    e.call(cmd='open', path=path)
    wait()
    st = e.call(cmd='objhist', op='stats')
    print(f'  saved and opened again in {time.time() - t0:.1f} s: things {st["things"]}, entries {st["entries"]}, file {st["file_bytes"]} B, note {st["note"]}')


def matching(st):
    s = st['stats']
    return s['sync_total_us'] - s['total_us'], s['syncs']


if MODE == 'steps':
    import fixlib as F
    exe = F.setup()
    e = F.Ed(exe, 'objhist_steps')
    try:
        e.new_map('steps', size='small')
        b = e.call(cmd='brush', op='box', lo=[0, 0, 0], hi=[96, 96, 96])['created']
        e.call(cmd='brush', op='select', brush=b)
        marks = {}
        last = matching(e.call(cmd='objhist', op='stats'))
        for i in range(1, 5001):
            e.call(cmd='brush', op='move', delta=[8 if i % 2 else -8, 0, 0])
            if i in (100, 1000, 2500, 5000):
                st = e.call(cmd='objhist', op='stats')
                now = matching(st)
                undo = e.status()['undo']
                marks[i] = ((now[0] - last[0]) / max(1, now[1] - last[1]), st['stats']['sync_max_us'], undo)
                last = now
                print(f'  after {i} steps (undo holds {undo}): matching the stacks {marks[i][0]:.1f} us a step since the last mark, longest sync so far {marks[i][1]} us')
    finally:
        e.stop()
elif MODE == 'new':
    import fixlib as F
    exe = F.setup()
    e = F.Ed(exe, 'objhist_size')
    try:
        e.new_map('size', size='small')
        ids = []
        for i in range(300):
            x, y = (i % 20) * 160 - 1600, (i // 20) * 160 - 1200
            ids.append(e.call(cmd='brush', op='box', lo=[x, y, 0], hi=[x + 96, y + 96, 96 + (i % 5) * 32])['created'])
        e.call(cmd='brush', op='clear')
        session(e, ids, [], 2000, 'new map, 300 blocks')
        reopen(e, e.status().get('map'), e.wait_loaded)
    finally:
        e.stop()
else:
    import terlib as T
    PRI = T.SB + '/sbter/pristine'
    os.makedirs(T.W + '/edit', exist_ok=True)
    for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
        shutil.copy2(f'{PRI}/{f}', f'{T.W}/edit/{f}')
    shutil.rmtree(T.W + '/lad/RustyHammer/histories', ignore_errors=True)
    for f in (T.W + '/edit/.rp_widowsfield_a1.rhhist', T.W + '/owner_edits.json'):
        if os.path.exists(f):
            os.remove(f)
    vmf = T.W + '/edit/rp_widowsfield_a1.vmf'
    world = open(vmf, encoding='utf-8', errors='replace').read()
    world = world[:world.find('\nentity')]
    # ground (displacements) is shaped in «Земля», not moved as a block
    brushes = rng.sample(sorted(i for i, t in G.solids_of(world).items() if 'dispinfo' not in t), 150)
    e = T.Ed('objhist_wf')
    try:
        e.opened()
        props = [x['id'] for x in e.call(cmd='list', **{'class': 'prop_static'}, limit=2000)['entities']]
        props = rng.sample(props, min(150, len(props)))
        session(e, brushes, props, 300, 'Widows Field copy, 150 blocks and 150 props')
        reopen(e, vmf, e.opened)
    finally:
        e.stop()
        for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json', '.rp_widowsfield_a1.rhhist'):
            if os.path.exists(f'{T.W}/edit/{f}'):
                os.remove(f'{T.W}/edit/{f}')
