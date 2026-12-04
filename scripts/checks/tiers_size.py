"""The size of the ground, as a beginner changes it: a click takes the ground of a «Новая карта», yellow handles sit on
its four sides; dragging the east one out makes the ground longer by whole squares (the old squares untouched, the
new ones carry the edge's hill, the sky box follows); the card's «−» makes it narrower; dragging the west side past
the spawn asks first, «Не обрезать» changes nothing, «Обрезать и убрать их» cuts and takes the spawn and the sun
away in one step; Ctrl+Z gives the file back byte for byte; save → reopen → save is the same file; a draft build has
no leak and the sky is the map's.

usage: tiers_size.py   env TER_SB (sandbox), TER_EXE (editor), TER_PORT, TER_SCALE (UI scale)"""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import newmap_bsp as B

MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tsz{int(scale * 100)}'
# bigger letters make the panels wider and the view narrower: step back so all four edges stay in sight
FAR = scale * scale
from tierlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
if os.path.exists(f'{W}/settings.json'):
    os.remove(f'{W}/settings.json')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS, 'WF_WINDOW': '1280x800'}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='поле', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)
    calm(e)
    MAP['path'] = e.call(cmd='app', op='state').get('map')
    print('map', MAP['path'])
    t_new = text_of(open(MAP['path'], 'rb').read())
    g0 = ground_ids(t_new)
    check(len(g0) == 64 and sky_x(t_new) == (-2064.0, 2064.0), f'a small map: {len(g0)} squares, sky {sky_x(t_new)}')

    # a hill at the east edge with «Лепить», so «heights kept» means something
    e.call(cmd='camera', pos=[2000, 0, 2600], ang=[89.9, 90])
    e.settle(10)
    to_select(e)
    click(e, 'tool:Земля', frames=8)
    click(e, 'tool:Лепить', frames=8)
    a, b = px(e, (2000, -500, 0)), px(e, (2000, 500, 0))
    steps = [{'move': a}, {'sleep': 120}, {'press': 'left'}]
    for k in range(1, 31):
        steps += [{'move': [a[0] + (b[0] - a[0]) * (k % 10) / 10, a[1] + (b[1] - a[1]) * (k % 10) / 10]}, {'sleep': 50}]
    e.inp(*steps, {'release': 'left'}, {'sleep': 100}, frames=8)
    to_select(e)
    t1 = text_of(save(e))
    s1 = solids(t1)
    east = [k for k in g0 if box(s1[k])[1][0] == 2048.0]
    hill = max(max(abs(d) for d in distances(s1[k])) for k in east)
    check(hill > 8, f'the east edge has a hill ({hill:.0f} units)')

    # ---------------------------------------------------------------- the handles, east side out by two squares
    e.call(cmd='camera', pos=[600 * FAR, -3600 * FAR, 2600 * FAR], ang=[40, 90])
    e.settle(10)
    s = take_ground(e, (0, -1000, 0))
    check(s['count'] == 64 and s.get('piece') == {'lo': [-2048.0, -2048.0], 'hi': [2048.0, 2048.0]}, f'a click takes the ground and its piece {s.get("piece")}')
    names = ['ground:edge:' + k for k in ('west', 'east', 'south', 'north')]
    check(all(wait_rect(e, n, 3) for n in names), f'four handles on the sides: {[n for n in names if rects(e).get(n)]}')
    check(wait_rect(e, 'ground:size:value:0', 3) is not None and rects(e).get('ground:size:more:1') is not None, 'the card shows length and width')
    print(e.shot('handles'))
    audit(e, 'card', ['card:view'])
    r = rects(e)['ground:edge:east']
    e.inp({'move': mid(r)}, {'sleep': 200}, frames=8)
    check(wait_rect(e, 'ground:edge:tip', 3) is not None, 'hovering a handle says what it does')
    print(e.shot('hover'))
    edge_drag(e, 'east', 2 * TILE + 100, 0)
    s = gs(e)
    check(s['piece'] and s['piece']['hi'][0] == 2048.0 + 2 * TILE, f'dragging east two squares on: piece {s["piece"]}')
    check(last_label(e) == 'Размер земли', f'one undo step «Размер земли» ({last_label(e)})')
    print(e.shot('longer'))
    t2 = text_of(save(e))
    s2 = solids(t2)
    g2 = ground_ids(t2)
    new = g2 - g0
    check(len(new) == 16 and g0 <= g2, f'16 new squares, the old ones kept ({len(new)} new, {len(g0 - g2)} gone)')
    check(all(s2[k] == s1[k] for k in g0), 'the old squares are byte for byte as they were (hill and paint kept)')
    carried = max(max(abs(d) for d in distances(s2[k])) for k in new)
    check(carried > 8, f'the new squares carry the edge hill ({carried:.0f} units)')
    check(sky_x(t2) == (-2064.0, 3088.0), f'the sky box follows: {sky_x(t2)}')

    # ---------------------------------------------------------------- Ctrl+Z gives the file back
    ctrl(e, 'z')
    t3 = text_of(save(e))
    check(t3 == t1, f'Ctrl+Z: the file is as before the drag ({len(t3)} vs {len(t1)} bytes)')
    ctrl(e, 'y')
    t3 = text_of(save(e))
    check(t3 == t2, 'Ctrl+Y: the longer ground again')

    # ---------------------------------------------------------------- the card: one square narrower
    s = take_ground(e, (0, -1000, 0))
    click(e, 'ground:size:less:1', frames=10)
    s = gs(e)
    check(s['piece'] and s['piece']['hi'][1] - s['piece']['lo'][1] == 7 * TILE, f'«−» on the width: {s["piece"]}')
    check(s.get('note') and 'Земля теперь' in s['note'], f'the card says what happened: {s.get("note")}')
    print(e.shot('narrower'))

    # ---------------------------------------------------------------- the west side past the spawn: asked first
    s = take_ground(e, (1500, -1000, 0))
    before = text_of(save(e))
    e.call(cmd='camera', pos=[-600 * FAR, -3600 * FAR, 2600 * FAR], ang=[40, 90])
    e.settle(10)
    edge_drag(e, 'west', 2048 + 2 * TILE, 0)
    check(wait_rect(e, 'ground:size:ask:title', 5) is not None, 'cutting under the spawn asks first')
    sz = gs(e)['sizing']['ask']
    check(sz and sz['count'] >= 1 and 'появления' in sz['words'], f'the question names what stands there: {sz and sz["words"]}')
    print(e.shot('ask'))
    audit(e, 'question', ['ground:size:ask:box'])
    click(e, 'ground:size:ask:no', frames=8)
    check(rects(e).get('ground:size:ask:title') is None and e.call(cmd='status')['unsaved'] is False, '«Не обрезать» changes nothing')
    edge_drag(e, 'west', 2048 + 2 * TILE, 0)
    click(e, 'ground:size:ask:yes', frames=10)
    s = gs(e)
    check(s['piece'] and s['piece']['lo'][0] == 2 * TILE, f'«Обрезать и убрать их» cuts: {s["piece"]}')
    t4 = text_of(save(e))
    check('info_player_start' not in t4 and 'light_environment' not in t4, 'the spawn and the sun went with the ground')
    check(sky_x(t4)[0] == 2 * TILE - 16, f'the sky box follows the cut: {sky_x(t4)}')
    print(e.shot('cut'))
    ctrl(e, 'z')
    t5 = text_of(save(e))
    if not same_map(t5, before):
        open(f'{SHOTS}/{tag}_before.vmf', 'w', encoding='utf-8').write(before)
        open(f'{SHOTS}/{tag}_undone.vmf', 'w', encoding='utf-8').write(t5)
    check(same_map(t5, before), 'Ctrl+Z after the cut: every brush and thing as it was, spawn and all')

    # ---------------------------------------------------------------- save → reopen → save
    ctrl(e, 'y')
    t6 = text_of(save(e))
    t7 = reopened(e)
    check(same_map(t7, t6), 'save → reopen → save from memory: the same map')

    # the cut map has no spawn: put one back on the ground, as a beginner would, and build
    e.call(cmd='place', **{'class': 'info_player_start'}, pos=[1800, 0, 16], ground=True)
    save(e)

    # ---------------------------------------------------------------- a draft build: no leak, the sky is there
    to_select(e)
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0 and not job.get('error'), f'draft build ({ {k: job.get(k) for k in ("exit", "error", "why")} })')
    out = (job.get('finished') or {}).get('out')
    if out and os.path.exists(out):
        b = B.read(out)
        n = len(ground_ids(t7))
        check(b['dispinfo'] == n and b['sky_faces'] >= 5 and b['skyname'], f'BSP: {b["dispinfo"]}/{n} ground squares, {b["sky_faces"]} sky faces, sky {b["skyname"]}')
    else:
        check(False, f'the built map is there ({out})')
    print(e.shot('built'))
finally:
    e.stop()
finish()
