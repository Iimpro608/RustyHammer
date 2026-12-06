"""New ground away from the ground that is there, as a beginner makes it, through real input:
«Новый рельеф» pulled on a block's top makes land at the block's height without asking to replace the ground under
the block; pulled past the ground's edge it says why not (outside the map's sky) and where to go instead; pressed at
the sky it says so. «Добавить землю…» with nothing selected puts a piece beside the ground; «Указать мышью» far away
lays ground of its own with a sky box of its own and an arrival point; a tier below still works. Save → reopen is the
same map; a draft build with the game's compilers has every square and no leak.

usage: new_ground_off.py   env TER_SB (sandbox), TER_EXE (editor), TER_PORT, TER_SCALE (UI scale), NG_FULL=1 («Полный»)"""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from tierlib import *  # noqa: F401,F403
import newmap_bsp as B

MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
full = os.environ.get('NG_FULL') == '1'
tag = f'ngo{int(scale * 100)}{"f" if full else "s"}'


def skies(text):
    slabs = [box(b) for b in solids(text).values() if ('TOOLS/TOOLSSKYBOX' in b or b.count('TOOLS/TOOLSNODRAW') == 6) and 'dispinfo' not in b]
    groups = []
    for s in slabs:
        hit = [g for g in groups if any(all(s[0][a] <= o[1][a] and o[0][a] <= s[1][a] for a in range(3)) for o in g)]
        g = [s] + [x for h in hit for x in h]
        groups = [x for x in groups if x not in hit] + [g]
    out = [([min(b[0][a] for b in g) for a in range(3)], [max(b[1][a] for b in g) for a in range(3)]) for g in groups]
    return sorted(out, key=lambda b: b[0][0])


def tn(e):
    return (e.ui() or {}).get('terrain_new') or {}


def undo_n(e):
    return len(e.call(cmd='history').get('undo') or [])


def new_relief(e):
    """«Новый рельеф» the way a beginner finds it: «Земля» on the left, then the item in its list."""
    to_select(e)
    click(e, 'group:ground', frames=6)
    click(e, 'tool:Новый рельеф', frames=8)
    check(tn(e).get('drawing'), '«Земля» → «Новый рельеф» arms the drawing')


def add_land(e, at, keep=False):
    """«Добавить землю…» from the right-button menu on the ground, nothing selected unless `keep`."""
    if not keep:
        to_select(e)
        e.call(cmd='ground_sel', op='clear')
    e.inp({'move': px(e, at)}, {'sleep': 150}, {'click': 'right'}, {'sleep': 200}, frames=8)
    click(e, 'ctx:Добавить землю…', frames=8)
    return wait_rect(e, 'ground:add:window', 5) is not None


def look_at(e, x, y, z, up=1800, back=1400):
    e.call(cmd='camera', pos=[x, y - back, z + up], ang=[52, 90])
    e.settle(10)


os.makedirs(SHOTS, exist_ok=True)
shutil.rmtree(MAPS, ignore_errors=True)
if os.path.exists(f'{W}/settings.json'):
    os.remove(f'{W}/settings.json')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS, 'WF_WINDOW': '1280x800', 'WF_TOOLSPP': 'none'}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='земля в стороне', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)
    calm(e)
    if full:
        e.call(cmd='settings', set={'simple': False})
        e.settle(6)
    MAP['path'] = e.call(cmd='app', op='state').get('map')
    t0 = text_of(save(e))
    g0 = ground_ids(t0)
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    Z = r['point'][2] if r.get('hit') else 0.0

    # ---------------------------------------------------------------- on a block: land at the block's height
    blk = e.call(cmd='brush', op='box', lo=[-512, -512, Z], hi=[0, 0, Z + 192])
    e.call(cmd='brush', op='clear')
    look_at(e, -256, -256, Z + 192)
    new_relief(e)
    n0 = undo_n(e)
    a, b = px(e, (-480, -480, Z + 192)), px(e, (-32, -32, Z + 192))
    drag(e, a, b)
    e.settle(8)
    s = tn(e)
    print('   on the block:', s)
    check(not s.get('ask'), 'on a block it does not ask to replace the ground under it')
    check(undo_n(e) == n0 + 1 and last_label(e) == 'Новый рельеф', f'one step «Новый рельеф» ({last_label(e)})')
    t1 = text_of(save(e))
    new = ground_ids(t1) - g0
    s1 = solids(t1)
    tops = sorted({round(box(s1[k])[1][2]) for k in new})
    check(new and tops == [round(Z + 192)], f'the new land lies on the block top {Z + 192:.0f}: {len(new)} squares, tops {tops}')
    print(e.shot('on_block'))
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- past the ground's edge: refused with the reason
    look_at(e, 2400, 0, Z, up=1600, back=1600)
    new_relief(e)
    n0 = undo_n(e)
    a, b = px(e, (2200, -300, Z)), px(e, (2800, 300, Z))
    drag(e, a, b)
    e.settle(8)
    why = tn(e).get('last') or ''
    print('   past the edge:', why)
    check(undo_n(e) == n0, 'past the edge nothing is made')
    check('за небом карты' in why and 'Добавить землю' in why, 'it says why and where to go instead')
    check(wait_rect(e, 'terrain_new:why', 3) is not None, 'the reason is on the card')
    print(e.shot('past_edge'))
    # at the sky: the press says there is no place
    e.call(cmd='camera', pos=[0, -1000, Z + 400], ang=[-40, 90])
    e.settle(8)
    v = (e.ui() or {}).get('view_rect') or [0, 0, 1280, 800]
    e.inp({'move': [(v[0] + v[2]) / 2, v[1] + 60]}, {'sleep': 150}, {'click': 'left'}, {'sleep': 200}, frames=8)
    why = tn(e).get('last') or ''
    check('нет места' in why or 'за небом' in why, f'a press at the sky says why nothing is made: {why}')
    e.key('Escape', frames=4)
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- «Добавить землю…» with nothing selected: beside
    look_at(e, -2048, 0, Z, up=5000, back=3000)
    check(add_land(e, (-1500, 0, Z)), '«Добавить землю…» opens from the right-button menu with nothing selected')
    click(e, 'ground:add:place:west', frames=4)
    print(e.shot('add_window'))
    audit(e, 'window', ['ground:add:box'])
    n0 = undo_n(e)
    click(e, 'ground:add:yes', frames=12)
    check(last_label(e) == 'Добавить землю', f'beside the biggest ground: one step ({last_label(e)})')
    t2 = text_of(save(e))
    s2 = solids(t2)
    new = ground_ids(t2) - ground_ids(t1)
    xs = sorted({box(s2[k])[1][0] for k in new})
    check(new and xs[-1] == -2048.0 and len(skies(t2)) == 1, f'west of the ground, edge to edge, in one grown sky: {len(new)} squares, east edge {xs[-1:]}, skies {len(skies(t2))}')
    print(e.shot('beside'))

    # ---------------------------------------------------------------- by mouse, far away: ground of its own
    look_at(e, 0, 0, Z, up=5000, back=3000)
    check(add_land(e, (1500, 0, Z)), '«Добавить землю…» opens again')
    click(e, 'ground:add:mouse', frames=6)
    e.call(cmd='camera', pos=[9000, -2500, Z + 9000], ang=[70, 90])
    e.settle(12)
    p = px(e, (9200, 0, Z))
    e.inp({'move': [p[0] + 3, p[1]]}, {'sleep': 200}, {'move': p}, {'sleep': 300}, frames=10)
    e.settle(6)
    gh = (gs(e).get('adding') or {}).get('ghost') or {}
    print('   far ghost:', gh)
    check(gh and not gh.get('why'), f'far away the outline may be laid: {gh.get("why")}')
    print(e.shot('far_ghost'))
    e.inp({'click': 'left'}, {'sleep': 300}, frames=12)
    check(last_label(e) == 'Добавить землю', f'a click lays it ({last_label(e)})')
    t3 = text_of(save(e))
    sk = skies(t3)
    new = ground_ids(t3) - ground_ids(t2)
    check(len(new) > 0 and len(sk) == 2, f'ground of its own in a sky of its own: {len(new)} squares, {len(sk)} skies')
    check(t3.count('"info_teleport_destination"') >= 1, 'an arrival point keeps it in the build')
    if len(sk) == 2:
        gap = sk[1][0][0] - sk[0][1][0]
        check(gap >= 256, f'the two skies are {gap:.0f} apart')
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- a tier below, as before
    look_at(e, 0, 1000, Z, up=3000, back=2000)
    take_ground(e, (0, 1000, Z))
    check(add_land(e, (0, 1000, Z), keep=True), '«Добавить землю…» opens on the selected ground')
    click(e, 'ground:add:place:below', frames=4)
    click(e, 'ground:add:yes', frames=12)
    check(last_label(e) == 'Новый ярус', f'a tier below: one step ({last_label(e)})')
    t4 = text_of(save(e))
    check(len(skies(t4)) == 3, f'three sky boxes now ({len(skies(t4))})')

    # ---------------------------------------------------------------- save → reopen
    t5 = reopened(e)
    check(same_map(t5, t4), 'save → reopen → save from memory: the same map')

    # ---------------------------------------------------------------- a draft build with the game's compilers
    to_select(e)
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 1200:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0 and not job.get('error'), f'draft build ({ {k: job.get(k) for k in ("exit", "error", "why")} })')
    out = (job.get('finished') or {}).get('out')
    if out and os.path.exists(out):
        bb = B.read(out)
        n = len(ground_ids(t5))
        check(bb['dispinfo'] == n, f'BSP: {bb["dispinfo"]}/{n} squares')
        print('   tools:', (job.get('finished') or {}).get('tools') or job.get('tools'))
    else:
        check(False, f'the built map is there ({out})')
    print(e.shot('built'))
finally:
    e.stop()
finish()
