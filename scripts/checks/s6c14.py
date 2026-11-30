"""Stage 6c, a hut from blocks only on a new map, as a beginner does it, through real input: a floor on the
grass, four walls on the floor, a doorway cut with «Вычесть», a roof laid on the walls and sloped with
«Вершины» (Alt drags a corner up and down). Every part is checked where it ended up: the floor on the ground,
the walls and the roof on what they were drawn on, the doorway open from the floor up. Low side shots, a save,
a restart, and a draft build with vbsp quiet about the hut.
usage: s6c14.py [scale]  (the editor's own UI scale)"""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from sb8lib import check, FAILS

SB = nmlib.SB
SBH = os.environ.get('SBH_DIR') or SB + '/sbhut'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBH, SBH + '/shots', SBH + '/maps', SBH + '/bin/wfhut.exe'
BUILT = os.environ.get('SBH_EXE') or SB + '/rusttarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'hut{int(scale * 10)}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBH}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBH}/{f}'):
        os.remove(f'{SBH}/{f}')
nmlib.install_copy(BUILT)
STUCK = []


def note(s):
    STUCK.append(s)
    print('NOTE', s)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} | {u.get('status_msg') or ''}"


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def set_height(e, h):
    e.click('block:height', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(h)}, {'key': 'Enter'}, frames=6)
    e.settle(3)
    return (e.ui().get('block') or {}).get('height')


def drag_block(e, a, b):
    """A block from world point a to b (on the surfaces there); its box and the new brush's info."""
    pa, pb = px(e, a, b)
    n0 = e.call(cmd='status')['undo']
    e.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 4}, frames=4)
    box = (e.ui().get('block') or {}).get('box')
    e.inp({'release': 'left'}, frames=12)
    e.settle(6)
    made = e.call(cmd='status')['undo'] == n0 + 1
    i = e.call(cmd='brush', op='info') if made else {}
    return box, i


def bottom_on(i, z, what):
    lo, hi = i.get('bounds') or ([None] * 3, [None] * 3)
    check(lo[2] is not None and abs(lo[2] - z) < 1.01, f'{what} stands at {z}: bottom {lo[2]}')


e = nmlib.Ed(tag, scale=scale)
ids = {}
try:
    e.settle(10)
    e.click('start:new', frames=6)
    e.click('newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Хижина'}, frames=4)
    e.click('newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='camera', pos=[0, -620, 760], ang=[52, 90])
    e.settle(10)

    # 1. the floor: «Блок», height 16, dragged on the grass
    e.call(cmd='tool', name='block')
    e.settle(4)
    if e.rect('block:height') is None:
        note('«Блок»: высота не найдена в карточке')
    h = set_height(e, 16)
    check(h == 16, f'the height field takes a typed 16: {h}')
    # where the grass is: a short drag in the middle tells the ground height
    c = px(e, (0, 0, 0))[0]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 60, c[1] + 40], 'frames': 6}}, {'wait': 3}, frames=3)
    gz = ((e.ui().get('block') or {}).get('box') or [[0, 0, 0]])[0][2]
    u0 = e.call(cmd='status')['undo']
    e.inp({'release': 'left'}, frames=8)
    if e.call(cmd='status')['undo'] > u0:
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.settle(4)
    print('ground', gz)
    box, i = drag_block(e, (-126, -126, gz), (126, 126, gz))
    ids['floor'] = (i.get('ids') or [None])[0]
    print('floor', box, i.get('bounds'), i.get('height'))
    hg = i.get('height') or {}
    check(ids['floor'] and hg.get('max', 99) <= 1.0, f'the floor is on the grass: {hg}')
    ft = (i.get('bounds') or [[0, 0, 0], [0, 0, gz + 16]])[1][2]

    # 2. walls, 128 high, drawn on the floor's top; straight from above, or a wall hides where the next starts
    h = set_height(e, 128)
    e.call(cmd='camera', pos=[0, 0, 900], ang=[89, 90])
    e.settle(8)
    walls = {'south': ((-126, -126), (126, -114)), 'north': ((-126, 114), (126, 126)), 'west': ((-126, -110), (-114, 110)), 'east': ((114, -110), (126, 110))}
    for name, (a, b) in walls.items():
        box, i = drag_block(e, (a[0], a[1], ft), (b[0], b[1], ft))
        ids[name] = (i.get('ids') or [None])[0]
        print(name, i.get('bounds'))
        if ids[name]:
            bottom_on(i, ft, f'the {name} wall')
        else:
            note(f'стена {name}: блок не поставился ({say(e)})')
    print(e.shot('walls'))

    # 3. the doorway: a block through the south wall, from the floor inside to the grass outside
    h = set_height(e, 96)
    box, i = drag_block(e, (-30, -104, ft), (30, -140, gz))
    door = (i.get('ids') or [None])[0]
    print('door block', i.get('bounds'))
    if door:
        bottom_on(i, ft, 'the doorway block (started on the floor)')
    e.call(cmd='tool', name='select')
    e.settle(4)
    wt = ft + 128
    # the doorway block's strip outside the wall, aside from the wall's move handles in its middle
    a, b = px(e, (90, -120, wt), (24, -141, ft + 96))
    e.call(cmd='brush', op='clear')
    e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.inp({'move': b}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    e.settle(4)
    sel = sorted(e.call(cmd='brush', op='info').get('ids') or [])
    check(sel == sorted([ids['south'], door]), f'the south wall, then the doorway block with Shift: {sel}')
    if e.rect('brush:subtract'):
        e.click('brush:subtract', frames=10)
        e.settle(6)
    pieces = e.call(cmd='brush', op='info').get('ids') or []
    print('wall pieces', pieces, say(e))
    check(len(pieces) == 3 and not e.try_call(cmd='brush', op='corners', brush=door)[0], f'the wall is three pieces round the doorway: {pieces}')
    print(e.shot('doorway'))

    # 4. the roof: a slab started on a wall top, laid over the whole hut
    e.call(cmd='tool', name='block')
    e.settle(4)
    set_height(e, 24)
    e.call(cmd='camera', pos=[0, -700, 900], ang=[55, 90])
    e.settle(8)
    box, i = drag_block(e, (-124, -124, wt), (140, 140, wt))
    ids['roof'] = (i.get('ids') or [None])[0]
    print('roof', i.get('bounds'))
    if ids['roof']:
        bottom_on(i, wt, 'the roof (started on a wall top)')
    # slope it: the north top edge up by 48 with «Вершины» and Alt
    e.call(cmd='tool', name='vertex')
    e.call(cmd='brush', op='select', brush=ids['roof'])
    e.settle(8)
    rl, rh = i.get('bounds')
    vr = {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('vert:') or k.startswith('edge:')}
    print('vertex grips', sorted(vr)[:20])
    target = (0, rh[1], rh[2])
    tp = px(e, target, (target[0], target[1], target[2] + 48))
    near = min(vr, key=lambda k: (((vr[k][0] + vr[k][2]) / 2 - tp[0][0]) ** 2 + ((vr[k][1] + vr[k][3]) / 2 - tp[0][1]) ** 2)) if vr else None
    if near:
        g = [(vr[near][0] + vr[near][2]) / 2, (vr[near][1] + vr[near][3]) / 2]
        print('edge grip', near, g, 'target', tp)
        e.inp({'move': g}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'drag': {'to': tp[1], 'frames': 14}}, {'wait': 4}, {'release': 'left'}, {'key_up': 'Alt'}, frames=12)
        e.settle(6)
    c = e.call(cmd='brush', op='corners', brush=ids['roof'])['corners']
    tops = sorted(set(round(p[2]) for p in c))
    print('roof corner heights', tops, say(e))
    check(len(tops) == 3 and max(tops) >= rh[2] + 32, f'the roof slopes: corner heights {tops}')
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='clear')
    e.settle(4)
    for nm, cam in [('low_south', dict(pos=[60, -420, gz + 40], ang=[2, 90])), ('low_east', dict(pos=[420, 40, gz + 40], ang=[2, 180])), ('above', dict(pos=[-300, -500, 700], ang=[35, 60]))]:
        e.call(cmd='camera', **cam)
        e.settle(10)
        print(e.shot(nm))
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            break
        time.sleep(0.3)
    check(not e.call(cmd='status')['unsaved'], 'saved')
    path = e.app()['map']
finally:
    e.stop()

e = nmlib.Ed(tag + 'b', args=('--start',), scale=scale)
try:
    e.settle(10)
    e.click('recent:0', frames=6)
    e.wait_loaded()
    no_tour(e)
    back = [e.try_call(cmd='brush', op='corners', brush=v)[0] for v in ids.values() if v]
    check(back and all(back), f'after a restart the hut is there: {back}')
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job and job['exit'] == 0 and not job['error'], f'draft build: exit {job and job["exit"]}, error {job and job["error"]}')
    logs = [os.path.join(dp, f) for dp, _, fs in os.walk(SBH + '/out') for f in fs if f == 'vbsp.log']
    vlog = open(logs[0], encoding='latin1').read() if logs else ''
    bad = [l for l in vlog.splitlines() if re.search(r'leaked|brush.*(invalid|degenerate)|bad brush|mixed face', l, re.I)]
    check(vlog and not bad, f'vbsp quiet about the hut: {bad[:3]}')
finally:
    e.stop()
print('STUCK:', STUCK)
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
