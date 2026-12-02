"""Stage 6c, the hut again, by someone who knows none of the tricks, through real input. «Блок» is picked in a
flat view and tips it down by itself; nothing is typed before a drag (every block is drawn at the height the
card already has); walls whose start is hidden behind another wall are drawn from a slanted view and still
start on the floor behind it; the doorway is made 96 high after the drag by the top face's square, the floor
and the roof by the number on the card; «Вычесть» shows the red block it will cut out, «Поменять» swaps it;
the roof is sloped with «Скат», without Alt. Each part is checked where it ended up, then low side shots,
save, restart, draft build with vbsp quiet.
usage: s6c15.py [scale]"""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from sb8lib import check, FAILS

SB = nmlib.SB
SBH = os.environ.get('SBH_DIR') or SB + '/sbhut'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBH, SBH + '/shots', SBH + '/maps', SBH + '/bin/wfhut.exe'
BUILT = os.environ.get('SBH_EXE') or SB + '/rusttarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'hutb{int(scale * 10)}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBH}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBH}/{f}'):
        os.remove(f'{SBH}/{f}')
nmlib.install_copy(BUILT)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def click_when(e, name, wait=20, **kw):
    t0 = time.time()
    while e.rect(name) is None and time.time() - t0 < wait:
        e.settle(3)
    e.click(name, **kw)


def tool(e, name):
    e.call(cmd='tool', name=name)
    e.settle(6)


def drag_block(e, a, b):
    pa, pb = px(e, a, b)
    n0 = e.call(cmd='status')['undo']
    e.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(6)
    return e.call(cmd='brush', op='info') if e.call(cmd='status')['undo'] == n0 + 1 else {}


def bounds(i):
    return i.get('bounds') or [[None] * 3, [None] * 3]


def type_height(e, h):
    """The number on the brush card, typed in metres (h in units)."""
    e.click('brush:height', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': f'{h / 52.4934:.2f}'}, {'key': 'Enter'}, frames=8)
    e.settle(6)
    return e.call(cmd='brush', op='info')


def rects(e, prefix):
    return {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith(prefix)}


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def nearest(rs, p):
    return min(rs, key=lambda k: (mid(rs[k])[0] - p[0]) ** 2 + (mid(rs[k])[1] - p[1]) ** 2) if rs else None


e = nmlib.Ed(tag, scale=scale)
ids = {}
try:
    e.settle(10)
    click_when(e, 'start:new', frames=6)
    click_when(e, 'newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Хижина'}, frames=4)
    click_when(e, 'newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    no_tour(e)

    # 1. «Блок» picked while looking nearly level: the view tips down by itself
    e.call(cmd='camera', pos=[0, -900, 90], ang=[6, 90])
    e.settle(8)
    tool(e, 'block')
    e.settle(6)
    pitch = e.call(cmd='status')['camera']['ang'][0]
    check(pitch >= 45, f'«Блок» tips a flat view down: pitch {pitch}')
    print(e.shot('tilted'))

    # where the grass is
    c = px(e, (0, 0, 0))[0]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 60, c[1] + 40], 'frames': 6}}, {'wait': 3}, frames=3)
    gz = ((e.ui().get('block') or {}).get('box') or [[0, 0, 0]])[0][2]
    u0 = e.call(cmd='status')['undo']
    e.inp({'release': 'left'}, frames=8)
    if e.call(cmd='status')['undo'] > u0:
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.settle(4)
    h0 = (e.ui().get('block') or {}).get('height')
    print('ground', gz, 'card height', h0)

    # 2. the floor at whatever height the card has, then made 16 by the number on the card
    i = drag_block(e, (-126, -126, gz), (126, 126, gz))
    ids['floor'] = (i.get('ids') or [None])[0]
    tool(e, 'select')
    i = type_height(e, 16)
    print(e.shot('floor_height'))
    lo, hi = bounds(i)
    check(ids['floor'] and lo[2] == gz and hi[2] == gz + 16, f'the floor, drawn {h0} high, is 16 on the card: {lo[2]}..{hi[2]}')
    ft = gz + 16

    # 3. walls from a slanted view: the west and east ones start behind the south wall, out of sight
    e.call(cmd='camera', pos=[0, -560, 420], ang=[35, 90])
    e.settle(8)
    tool(e, 'block')
    walls = {'south': ((-126, -126), (126, -114)), 'north': ((-126, 114), (126, 126)), 'west': ((-126, -110), (-114, 110)), 'east': ((114, -110), (126, 110))}
    for name, (a, b) in walls.items():
        i = drag_block(e, (a[0], a[1], ft), (b[0], b[1], ft))
        ids[name] = (i.get('ids') or [None])[0]
        lo, hi = bounds(i)
        print(name, i.get('bounds'))
        check(ids[name] and lo[2] == ft and abs(lo[0] - min(a[0], b[0])) <= 2 and abs(hi[1] - max(a[1], b[1])) <= 2, f'the {name} wall stands on the floor where drawn: {i.get("bounds")}')
    print(e.shot('walls'))

    # 4. the doorway block, drawn as tall as the walls, brought down to 96 by its top square
    i = drag_block(e, (-30, -104, ft), (30, -140, gz))
    door = (i.get('ids') or [None])[0]
    lo, hi = bounds(i)
    print('door block', i.get('bounds'))
    check(door and lo[2] == ft, f'the doorway block stands on the floor: {lo[2]}')
    tool(e, 'select')
    top = ((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2])
    a, b = px(e, top, (top[0], top[1], ft + 96))
    g = nearest(rects(e, 'grip:'), a)
    if g:
        s = mid(rects(e, 'grip:')[g])
        e.inp({'move': s}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [s[0] + b[0] - a[0], s[1] + b[1] - a[1]], 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=12)
        e.settle(6)
    lo, hi = bounds(e.call(cmd='brush', op='info'))
    check(hi[2] == ft + 96 and lo[2] == ft, f'the top square takes the doorway block to 96: {lo[2]}..{hi[2]}')

    # 5. «Вычесть»: the door picked first this time, the wall second; the card shows the red one and swaps
    e.call(cmd='brush', op='clear')
    e.settle(4)
    wt = ft + 128
    # the wall is taken low on its face: the bar over the picked door stands above the door, by the wall's top
    a, b = px(e, (24, -141, ft + 60), (90, -129, ft + 40))
    e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    bar = e.rect('bar:area')
    check(not bar or not (bar[0] <= b[0] <= bar[2] and bar[1] <= b[1] <= bar[3]), f'the bar over the door leaves the wall clear: {bar} {b}')
    e.inp({'move': b}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    e.settle(6)
    i = e.call(cmd='brush', op='info')
    check(sorted(i.get('ids') or []) == sorted([door, ids['south']]), f'door and wall picked: {i.get("ids")}')
    check(e.rect('brush:cutter_note') is not None, 'the card says the red one is cut out')
    print('cutter', i.get('cutter'), 'wall', ids['south'], 'door', door)
    print(e.shot('cutter_wrong'))
    if i.get('cutter') != door:
        e.click('brush:cutter_swap', frames=8)
        e.settle(6)
    i = e.call(cmd='brush', op='info')
    check(i.get('cutter') == door, f'«Поменять» makes the doorway block the red one: {i.get("cutter")}')
    print(e.shot('cutter_door'))
    e.click('brush:subtract', frames=10)
    e.settle(6)
    pieces = e.call(cmd='brush', op='info').get('ids') or []
    check(len(pieces) == 3 and not e.try_call(cmd='brush', op='corners', brush=door)[0], f'the wall is three pieces round the doorway: {pieces}')

    # 6. the roof: drawn at the card's height from a wall top, then 24 on the card, then «Скат»
    tool(e, 'block')
    e.call(cmd='camera', pos=[0, -700, 900], ang=[55, 90])
    e.settle(8)
    i = drag_block(e, (-124, -124, wt), (140, 140, wt))
    ids['roof'] = (i.get('ids') or [None])[0]
    tool(e, 'select')
    i = type_height(e, 24)
    lo, hi = bounds(i)
    check(ids['roof'] and lo[2] == wt and hi[2] == wt + 24, f'the roof lies on the walls, 24 thick: {lo[2]}..{hi[2]}')
    e.click('brush:slope', frames=8)
    e.settle(6)
    vr = rects(e, 'edge:')
    allv = rects(e, 'vert:')
    check(vr and len(allv) == 4, f'«Скат» shows only the top: {len(allv)} corners, {len(vr)} edges')
    target = (0, hi[1], hi[2])
    tp = px(e, target, (target[0], target[1], target[2] + 48))
    near = nearest(vr, tp[0])
    if near:
        s = mid(vr[near])
        e.inp({'move': s}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [s[0] + tp[1][0] - tp[0][0], s[1] + tp[1][1] - tp[0][1]], 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=12)
        e.settle(6)
    cs = e.call(cmd='brush', op='corners', brush=ids['roof'])['corners']
    tops = sorted(set(round(p[2]) for p in cs))
    check(len(tops) == 3 and max(tops) >= hi[2] + 32, f'the roof slopes without Alt: corner heights {tops}')
    print(e.shot('sloped'))

    tool(e, 'select')
    e.call(cmd='brush', op='clear')
    e.settle(4)
    for nm, cam in [('low_south', dict(pos=[60, -420, gz + 40], ang=[2, 90])), ('low_east', dict(pos=[420, 40, gz + 40], ang=[2, 180])), ('low_west', dict(pos=[-420, -40, gz + 40], ang=[2, 0]))]:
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
finally:
    e.stop()

e = nmlib.Ed(tag + 'b', args=('--start',), scale=scale)
try:
    e.settle(10)
    click_when(e, 'recent:0', frames=6)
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
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
