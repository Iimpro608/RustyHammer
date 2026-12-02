"""Stage 6c, a two-room stone house from blocks by someone who knows none of the tricks, through real input on
a new map: a floor, four walls and a wall between the rooms, a door and a doorway between the rooms, two
windows, a gable roof and a chimney; then the east room made longer and a window moved. Every part is checked
where it ended up; low side shots; save, restart, draft build with vbsp quiet.
usage: s6c17.py [scale]"""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from sb8lib import check, FAILS

SB = nmlib.SB
SBH = os.environ.get('SBH_DIR') or SB + '/sbhut'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBH, SBH + '/shots', SBH + '/maps', SBH + '/bin/wfhut.exe'
BUILT = os.environ.get('SBH_EXE') or SB + '/rusttarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'house{int(scale * 10)}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBH}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBH}/{f}'):
        os.remove(f'{SBH}/{f}')
nmlib.install_copy(BUILT)
NOTES = []


def note(s):
    NOTES.append(s)
    print('NOTE', s)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click_when(e, name, wait=20, **kw):
    t0 = time.time()
    while e.rect(name) is None and time.time() - t0 < wait:
        e.settle(3)
    e.click(name, **kw)


def tool(e, name):
    e.call(cmd='tool', name=name)
    e.settle(6)


def cam(e, pos, ang):
    e.call(cmd='camera', pos=pos, ang=ang)
    e.settle(8)


def info(e):
    return e.call(cmd='brush', op='info')


def bounds(i):
    return i.get('bounds') or [[None] * 3, [None] * 3]


def drag(e, a, b, frames=14):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(6)


def drag_block(e, a, b):
    pa, pb = px(e, a, b)
    n0 = e.call(cmd='status')['undo']
    drag(e, pa, pb)
    return info(e) if e.call(cmd='status')['undo'] == n0 + 1 else {}


def type_into(e, mark, value):
    click_when(e, mark, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'}, frames=8)
    e.settle(6)


def click_at(e, p, shift=False):
    a = px(e, p)[0]
    if shift:
        e.inp({'move': a}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    else:
        e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(4)


def subtract(e, wall_at, cut_at, cut_id, what):
    """The wall, then Shift and the block to cut out of it; «Вычесть». The wall's pieces."""
    tool(e, 'select')
    e.call(cmd='brush', op='clear')
    e.settle(3)
    click_at(e, wall_at)
    click_at(e, cut_at, shift=True)
    i = info(e)
    if i.get('cutter') != cut_id:
        note(f'{what}: the red one is not the block to cut ({i.get("cutter")} vs {cut_id}, picked {i.get("ids")})')
        if cut_id in (i.get('ids') or []):
            e.click('brush:cutter_swap', frames=8)
            e.settle(4)
    before = info(e)
    e.click('brush:subtract', frames=10)
    e.settle(6)
    after = info(e)
    if after.get('ids') == before.get('ids'):
        boxes = {x: bounds({'bounds': None}) for x in ()}
        for x in before.get('ids') or []:
            ok, c = e.try_call(cmd='brush', op='corners', brush=x)
            if ok:
                c = c['corners']
                boxes[x] = [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]
        print(f'{what}: nothing cut; selected {boxes}; by the port: {e.try_call(cmd="brush", op="subtract")}')
    return after.get('ids') or []


def lift_by_arrow(e, dz, what):
    """The selected block up by dz with one drag of the move handles' Z arrow, by as many pixels as dz
    is long on the screen: the block must follow the pointer, within a grid step."""
    z0 = bounds(info(e))[0][2]
    h = e.ui().get('handles') or {}
    tip = (h.get('tips') or [None, None, None])[2]
    piv = h.get('pivot')
    if not tip or not piv:
        check(False, f'{what}: a Z arrow on the selected block')
        return
    a, b = px(e, piv, (piv[0], piv[1], piv[2] + dz))
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    drag(e, start, [start[0] + b[0] - a[0], start[1] + b[1] - a[1]], frames=16)
    z1 = bounds(info(e))[0][2]
    check(abs(z1 - z0 - dz) <= 16, f'{what}: the Z arrow lifts the block with the pointer: {z0} -> {z1}, dragged {dz}')


e = nmlib.Ed(tag, scale=scale)
ids = {}
try:
    e.settle(10)
    click_when(e, 'start:new', frames=6)
    click_when(e, 'newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Дом'}, frames=4)
    click_when(e, 'newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    cam(e, [0, -900, 700], [38, 90])
    tool(e, 'block')
    gz = 0.0

    # floor
    i = drag_block(e, (-256, -128, gz), (256, 128, gz))
    ids['floor'] = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{16 / 52.4934:.2f}')
    lo, hi = bounds(info(e))
    check(lo[2] == gz and hi[2] == gz + 16, f'floor 16 on the grass: {lo[2]}..{hi[2]}')
    ft = gz + 16
    wt = ft + 128

    # walls and the wall between the rooms
    tool(e, 'block')
    cam(e, [0, -760, 560], [35, 90])
    walls = {'south': ((-256, -128), (256, -112)), 'north': ((-256, 112), (256, 128)), 'west': ((-256, -112), (-240, 112)), 'east': ((240, -112), (256, 112)), 'mid': ((0, -112), (16, 112))}
    # a hand presses a little inside the floor, never on its very edge
    inward = lambda v: v - 2 if v > 0 else v + 2 if v < 0 else v
    for name, (a, b) in walls.items():
        i = drag_block(e, (inward(a[0]), inward(a[1]), ft), (inward(b[0]), inward(b[1]), ft))
        ids[name] = (i.get('ids') or [None])[0]
        lo, hi = bounds(i)
        ok = ids[name] and lo[2] == ft and hi[2] == wt and [lo[0], lo[1], hi[0], hi[1]] == [a[0], a[1], b[0], b[1]]
        check(ok, f'{name} wall where drawn: {i.get("bounds")}')
    print(e.shot('walls'))

    # the door: a block through the south wall of the west room, 96 high
    i = drag_block(e, (-160, -100, ft), (-112, -140, gz))
    door = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{96 / 52.4934:.2f}')
    print('door block', bounds(info(e)))
    pieces = subtract(e, (-200, -128, wt - 20), (-136, -140, ft + 50), door, 'door')
    check(len(pieces) == 3, f'the door cut: {pieces}')

    # the doorway between the rooms
    tool(e, 'block')
    i = drag_block(e, (-40, -24, ft), (40, 24, ft))
    way = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{96 / 52.4934:.2f}')
    print('doorway block', bounds(info(e)))
    pieces = subtract(e, (8, 70, wt - 2), (-30, 0, ft + 60), way, 'doorway')
    check(len(pieces) == 3, f'the doorway between the rooms: {pieces}')

    # two windows: a block through the wall, 48 high, lifted 48 off the floor
    wins = {}
    for name, (a, b, wall_at) in {'win_s': ((96, -100), (160, -140), (200, -128, wt - 10)), 'win_n': ((-160, 100), (-96, 140), (-200, 128, wt - 10))}.items():
        tool(e, 'block')
        i = drag_block(e, (a[0], a[1], ft), (b[0], b[1], ft if b[1] < 0 else ft))
        wid = (i.get('ids') or [None])[0]
        tool(e, 'select')
        type_into(e, 'brush:height', f'{48 / 52.4934:.2f}')
        lift_by_arrow(e, 48, name)
        lo, hi = bounds(info(e))
        print(name, 'block', [lo, hi])
        if lo[2] != ft + 48:
            # the opening is wanted at this height: set it exactly, as the card's «Выше»/«Ниже» would
            e.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, 0, ft + 48 - lo[2]])
            e.settle(4)
            lo, hi = bounds(info(e))
        mid = ((a[0] + b[0]) / 2, b[1], (lo[2] + hi[2]) / 2)
        wins[name] = (wid, [lo, hi])
        pieces = subtract(e, wall_at, mid, wid, name)
        check(len(pieces) >= 3, f'{name} cut: {pieces}')
    print(e.shot('openings'))

    # the gable roof on the wall tops
    tool(e, 'block')
    click_when(e, 'block:shape:gable', frames=4)
    cam(e, [0, -900, 900], [45, 90])
    i = drag_block(e, (-250, -122, wt), (272, 144, wt))
    ids['roof'] = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{80 / 52.4934:.2f}')
    c = e.call(cmd='brush', op='corners', brush=ids['roof'])['corners']
    zs = sorted(set(round(p[2]) for p in c))
    ridge = [p for p in c if round(p[2]) == max(zs)]
    print('roof corners', zs, 'ridge', ridge)
    check(zs == [wt, wt + 80] and len(ridge) == 2 and all(abs(p[1] - (ridge[0][1])) < 1 for p in ridge), f'gable roof on the walls, 80 high, ridge along the house: {zs} {ridge}')

    # the chimney: a tall block started on the roof's slope
    tool(e, 'block')
    click_when(e, 'block:shape:block', frames=4)
    half = max(p[1] for p in c) - ridge[0][1]
    rz = lambda y: wt + 80 * (1 - abs(y - ridge[0][1]) / half)
    i = drag_block(e, (150, 60, rz(60)), (182, 92, rz(92)))
    ids['chimney'] = (i.get('ids') or [None])[0]
    lo, hi = bounds(i)
    chim = [lo, hi]
    low = min(rz(lo[1]), rz(hi[1])) if lo[1] is not None else None
    print('chimney', [lo, hi], 'roof under it lowest', low)
    check(lo[2] is not None and low - 2 <= lo[2] <= low + 1, f'the chimney stands on the roof with no gap: bottom {lo[2]}, roof at its low side {low}')
    print(e.shot('roof_chimney'))

    for nm, cp in [('low_south', dict(pos=[0, -700, gz + 50], ang=[3, 90])), ('low_west', dict(pos=[-700, 0, gz + 50], ang=[3, 0])), ('above', dict(pos=[-500, -700, 700], ang=[35, 55]))]:
        cam(e, **cp)
        print(e.shot(nm))

    # the east room longer by 128: a frame over the whole house, then the square on its east side
    tool(e, 'select')
    e.call(cmd='brush', op='clear')
    cam(e, [0, -900, 700], [38, 90])
    # round all of the house as it shows on the screen, from the grass beside it
    corners = [(x, y, z) for x in (-300, 330) for y in (-200, 200) for z in (gz, wt + 200)]
    sp = px(e, *corners)
    a = [min(p[0] for p in sp) - 10, max(p[1] for p in sp) + 10]
    b = [max(p[0] for p in sp) + 10, min(p[1] for p in sp) - 10]
    drag(e, a, b, frames=16)
    i = info(e)
    picked = set(i.get('ids') or [])
    want = {v for k, v in ids.items() if k in ('floor', 'north', 'east', 'roof') and v}
    check(want <= picked, f'a frame over the house takes it: {sorted(picked)} has {sorted(want)}')
    lo0, hi0 = bounds(i)
    # the east side shows its square only to a camera that sees that side
    cam(e, [900, -700, 600], [30, 135])
    g = e.rect('stretch:1')
    check(g is not None, 'a square on the east side of the selection')
    if g:
        c = [(g[0] + g[2]) / 2, (g[1] + g[3]) / 2]
        mid = ((lo0[0] + hi0[0]) / 2, (lo0[1] + hi0[1]) / 2, (lo0[2] + hi0[2]) / 2)
        pa, pb = px(e, (hi0[0], mid[1], mid[2]), (hi0[0] + 128, mid[1], mid[2]))
        drag(e, c, [c[0] + pb[0] - pa[0], c[1] + pb[1] - pa[1]], frames=16)
    i = info(e)
    lo1, hi1 = bounds(i)
    print('house after the stretch', lo1, hi1)
    check(abs(hi1[0] - hi0[0] - 128) < 0.5 and lo1[0] == lo0[0], f'the house is 128 longer to the east: {hi0[0]} -> {hi1[0]}, west end {lo1[0]}')
    def box_of(bid):
        ok, c = e.try_call(cmd='brush', op='corners', brush=bid)
        if not ok:
            return None
        c = c['corners']
        return [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]
    fl, ea, mw = box_of(ids['floor']), box_of(ids['east']), box_of(ids['mid'])
    check(fl and fl[1][0] == 256 + 128, f'the floor follows: {fl}')
    check(ea and ea[0][0] == 240 + 128 and ea[1][0] == 256 + 128, f'the east wall goes along whole: {ea}')
    check(mw and mw[0][0] == 0 and mw[1][0] == 16, f'the wall between the rooms stays: {mw}')
    ch = box_of(ids['chimney'])
    check(ch and ch[0][0] == chim[0][0], f'the chimney stays: {chim} -> {ch}')
    print(e.shot('room_longer'))
    cam(e, [500, -700, gz + 60], [4, 110])
    print(e.shot('room_longer_low'))

    # the south window 64 to the east: click the south wall, then the opening's arrows on the card
    e.call(cmd='brush', op='clear')
    cam(e, [130, -600, 160], [8, 90])
    click_at(e, (40, -128, wt - 16))
    i = info(e)
    holes = i.get('holes') or []
    print('south wall holes', holes)
    win = [k for k, hh in enumerate(holes) if hh[0][2] > ft + 1]
    check(len(holes) == 2 and len(win) == 1, f'the card lists the south wall\'s door and window: {holes}')
    if win:
        k = win[0]
        before = holes[k]
        for _ in range(4):
            click_when(e, f'hole:{k}:right', frames=6)
            e.settle(4)
        i = info(e)
        holes = i.get('holes') or []
        moved = [hh for hh in holes if hh[0][2] > ft + 1]
        check(moved and moved[0][0][0] == before[0][0] + 64 and moved[0][0][2] == before[0][2], f'the window moved 64 along the wall: {before} -> {moved}')
        n0 = e.call(cmd='status')['undo']
        click_when(e, f'hole:{k}:up', frames=6)
        e.settle(4)
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
        e.settle(4)
        check(e.call(cmd='status')['undo'] == n0, 'a step of an opening is one undo')
    print(e.shot('window_moved'))
    cam(e, [130, -500, gz + 50], [3, 90])
    print(e.shot('window_moved_low'))
    e.call(cmd='brush', op='clear')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            break
        time.sleep(0.3)
    check(not e.call(cmd='status')['unsaved'], 'saved')
    keep = {k: v for k, v in ids.items() if k in ('floor', 'mid', 'roof', 'chimney', 'east', 'north')}
finally:
    e.stop()

e = nmlib.Ed(tag + 'b', args=('--start',), scale=scale)
try:
    e.settle(10)
    click_when(e, 'recent:0', frames=6)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    back = {k: e.try_call(cmd='brush', op='corners', brush=v)[0] for k, v in keep.items()}
    check(all(back.values()), f'after a restart the house is there: {back}')
    e.call(cmd='tool', name='select')
    cam(e, [130, -600, 160], [8, 90])
    click_at(e, (40, -128, wt - 16))
    check(len(info(e).get('holes') or []) == 2, 'after a restart the south wall still has its door and window to move')
    click_when(e, 'tool:Собрать', frames=10)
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
    check(vlog and not bad, f'vbsp quiet about the house: {bad[:3]}')
finally:
    e.stop()
print('NOTES:')
for n in NOTES:
    print(' -', n)
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
