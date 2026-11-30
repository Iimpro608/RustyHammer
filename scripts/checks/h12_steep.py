"""«Строить» on a steep slope, through real input on a «Новая карта» map whose ground rises 256 over 512
along +x (relief.py).

A room dragged across the slope and «Дом целиком» put on it are refused with a plain reason, and the card
offers «Выровнять площадку под дом». One click on it levels the ground under the house; the house then
goes down on a low plinth, standing on the ground. Ctrl+Z takes the house back, then the ground. Save and
reopen keep the house and the levelled ground.
usage: h12_steep.py [scale] [exe]; leaves maps/h12_<scale>.vmf for h_vbsp.py"""
import os, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
from onground import stands
import relief

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h12_' + scale.replace('.', '')
MAPS = f'{W}/newmaps_{tag}'
shutil.rmtree(MAPS, ignore_errors=True)
os.makedirs(MAPS, exist_ok=True)
install_copy(sys.argv[2]) if len(sys.argv) > 2 else install_copy()

RISE = 256.0
CELLS = {}
for cy in (-512, 0, 512):
    CELLS[(0, cy)] = lambda u, v: RISE * u
    CELLS[(512, cy)] = lambda u, v: RISE
HOUSE = (256, 256)
# «Маленький»: 256 along x, 192 along y between wall centrelines
FOOT = [(128 + i * 32, 160 + j * 32) for i in range(9) for j in range(7)]


def G(x, y):
    return relief.ground(CELLS, x, y)


def start(name, args):
    return Ed(name, {'WF_SCALE': scale, 'WF_MAPS_DIR': MAPS}, args=args)


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def parts():
    return info()['parts']


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def tool(name):
    if ed.rect('seg:' + name) is None:
        ed.click('group:build') if ed.rect('tool:Стена') is None else None
        ed.click('tool:Стена')
    ed.click('seg:' + name)


def ground_at(pts):
    return ed.house(op='ground_z', pts=[[x, y, 0] for x, y in pts])['z']


def hover(p):
    q = px(p)[0]
    v = ed.ui()['view_rect']
    check(q is not None and v[0] < q[0] < v[2] and v[1] < q[1] < v[3], f'{p} on screen at {q}')
    ed.inp({'move': q}, {'wait': 6}, frames=6)


def side_cam():
    # low, from the foot of the slope to the south-west: the house's low side faces the camera
    ed.call(cmd='camera', pos=[-300, -150, G(-300, -150) + 90], ang=[-2, 36])
    ed.settle(10)


ed = start(tag, ('--start',))
try:
    time.sleep(3)
    r = ed.call(cmd='new_map', name=tag, size='small', ground='grass', time='day', force=True)
    ed.wait_loaded()
    path = r['opened']
    ed.stop()
    t = open(path, encoding='utf-8').read()
    open(path, 'w', encoding='utf-8').write(relief.shape(t, CELLS))
    ed = start(tag + 'a', (path,))
    ed.wait_loaded()
    time.sleep(2)
    gz = ground_at([(128, 256), (384, 256)])
    check(abs(gz[0] - 64) < 1 and abs(gz[1] - 192) < 1, f'the slope as meant: {gz}')

    # 1. a room dragged across the slope is refused, and the card offers to level it
    ed.call(cmd='camera', pos=[256, 380, 700], ang=[50, 90])
    ed.settle(8)
    tool('Комната')
    a, b = (160, 672), (352, 864)
    pa, pb = px((a[0], a[1], G(*a)), (b[0], b[1], G(*b)))
    n0 = len(parts())
    ed.inp({'move': pa}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 12}}, {'wait': 4}, frames=4)
    i = info()
    check(i['error'] and 'крутой склон' in i['error'] and 'комнатой' in i['error'], f'room on the slope: refused while dragging: {i["error"]}')
    check(i.get('steep') and i['steep']['drop'] > 96, f'room: the card knows the fall: {i.get('steep')}')
    ed.shot('1_room_refused')
    ed.inp({'release': 'left'}, frames=8)
    check(len(parts()) == n0, f'room on the slope: nothing built ({len(parts()) - n0} parts)')
    check(ed.rect('build:level_site') is not None, 'room: «Выровнять площадку» on the card')
    ed.key('Escape')

    # 2. «Дом целиком» on the slope: refused, with the reason in plain words
    side_cam()
    tool('Дом целиком')
    ed.click('build:house_size:s')
    hover((HOUSE[0], HOUSE[1], G(*HOUSE)))
    i = info()
    check(i['error'] and 'крутой склон' in i['error'] and 'домом' in i['error'] and 'Выровнять площадку' in i['error'], f'house on the slope: refused: {i["error"]}')
    check(i.get('steep') and i['steep']['drop'] > 96, f'house: the card knows the fall: {i.get('steep')}')
    ed.shot('2_house_refused')
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    check(len(parts()) == n0, f'a click on the refused house builds nothing ({len(parts()) - n0} parts)')
    rl = ed.rect('build:level_site')
    check(rl is not None, '«Выровнять площадку под дом» on the card')
    ed.shot('3_card')
    if rl is None:
        raise SystemExit(1)

    # 3. one click levels the site
    before = ground_at(FOOT)
    ed.click('build:level_site', frames=10)
    time.sleep(0.5)
    ed.settle(6)
    after = ground_at(FOOT)
    spread = max(after) - min(after)
    check(max(before) - min(before) > 96 and spread <= 4, f'site levelled: fall {max(before) - min(before):.0f} → {spread:.1f}')
    i = info()
    check(i.get('steep') is None and not i['error'], f'after levelling no warning: steep {i.get('steep')}, error {i["error"]}')
    side_cam()
    ed.shot('4_levelled')

    # 4. the house goes down on the levelled site; aimed from above, as the filled low side now hides
    # the middle of the pad from the side camera (and off the x = 256 vertex column: a pick ray running
    # exactly along a mesh edge can slip between its two triangles)
    ed.call(cmd='camera', pos=[230, -250, 750], ang=[48, 87])
    ed.settle(8)
    hover((HOUSE[0], HOUSE[1], after[len(after) // 2]))
    i = info()
    check(not i['error'] and i['readout'], f'house on the levelled site: a ghost, no error: {i["error"]} · {i["hint"]}')
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    ps = parts()
    walls = [p for p in ps if p['kind'] == 'wall' and p['group']]
    found = [p for p in ps if p['kind'] == 'found']
    i = info()
    check(len(walls) >= 4, f'house built: {len(walls)} walls' + ('' if walls else f' · error {i["error"]} · hint {i["hint"]} · steep {i.get("steep")}'))
    face = max((f['z'][1] - min(ground_at([q for q in f['poly']])) for f in found), default=0)
    check(found and face <= 40, f'plinth stands at most 40 over the ground at its corners: {face:.0f}')
    stands(ed, check, 'house on the levelled site')
    ed.key('Escape')
    side_cam()
    ed.shot('5_house_side')
    ed.call(cmd='camera', pos=[-120, 256, G(-120, 256) + 50], ang=[2, 0])
    ed.settle(10)
    ed.shot('6_house_front_low')

    # 5. undo: the house first, then the ground
    n1 = len(ps)
    ctrl('z')
    check(len(parts()) == n0, f'Ctrl+Z takes the house ({len(parts())} parts, was {n1})')
    ctrl('z')
    back = ground_at(FOOT)
    check(max(abs(x - y) for x, y in zip(back, before)) < 1, 'second Ctrl+Z brings the slope back')
    ctrl('y')
    ctrl('y')
    check(len(parts()) == n1 and max(ground_at(FOOT)) - min(ground_at(FOOT)) <= 4, 'Ctrl+Y twice: levelled site and house again')

    want = sorted((p['kind'], str(p.get('a', p.get('poly'))), str(p.get('z', p.get('bottom')))) for p in parts())
    gwant = ground_at(FOOT)
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = start(tag + 'b', (path,))
    ed.wait_loaded()
    time.sleep(1)
    got = sorted((p['kind'], str(p.get('a', p.get('poly'))), str(p.get('z', p.get('bottom')))) for p in parts())
    check(got == want, f'after reopening the same {len(got)} parts')
    g2 = ground_at(FOOT)
    check(max(abs(x - y) for x, y in zip(g2, gwant)) < 1, 'after reopening the same levelled ground')
    shutil.copy2(path, f'{W}/maps/{tag}.vmf')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
