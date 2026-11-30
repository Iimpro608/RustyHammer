"""Build tool, item 5 (stairs, fence, foundation), through real input on the sbhouse test map:
a foundation and a room standing on it; a room with a floor and a stair inside it up one storey; a short
stair on the ground; a too-steep stair refused; a rail fence by dragging and a palisade by two clicks;
right click drops a drag; one undo per part; save and reopen.
usage: h5_site.py [scale]; leaves maps/h5_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h5_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def of(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def drag(a, b, frames=14):
    # off any room first: an arrow of a room under the cursor would take the press
    ed.inp({'move': px((a[0], a[1] - 900, 0))[0]}, {'wait': 3}, frames=3)
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=8)


def hover_drag(a, b):
    """Press at a and drag to b, holding: for reading the ghost."""
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 12}}, {'wait': 3}, frames=4)


def click(p, frames=8):
    ed.inp({'move': px(p)[0]}, {'wait': 3}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-260, -1300, 900], [40, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')

    # 1. foundation, then a room standing on it
    ed.click('seg:Фундамент')
    check(info()['kind'] == 'Found', 'card on «Фундамент»')
    ed.click('build:found_h:16')
    drag((-672, -288, 0), (-288, -32, 0))
    fd = of('floor') + of('found')
    found = [p for p in info()['parts'] if p['kind'] == 'found']
    check(len(found) == 1 and found[0]['brushes'] == 1, f'one foundation brush: {found}')
    top = found[0]['z'][1] if found else None
    check(info()['level'] == top and top is not None and top >= 16, f'working level is the foundation top {top}: {info()["level"]}')
    ed.click('seg:Комната')
    drag((-640, -256, 0), (-320, -64, 0))
    walls = of('wall')
    check(len(walls) == 4 and all(w['base'] == top and w['bottom'] == top for w in walls), f'room walls stand on the foundation: {[(w["bottom"], w["base"]) for w in walls]}')
    ctrl('z')
    check(len(of('wall')) == 0 and len(found and of('found')) == 1, 'one undo takes the room, the foundation stays')
    ctrl('y')
    ed.click('build:level_ground')
    check(info()['level'] is None, 'back on the ground')

    # 2. a room with a floor on the ground, a stair inside up one storey
    ed.click('build:room_ceiling')
    drag((-192, -256, 0), (128, 64, 0))
    fl = [p for p in of('floor') if p['poly'][0][0] >= -192]
    check(len(fl) == 1, f'room with a floor: {len(fl)}')
    ftop = fl[0]['z'][1] if fl else 4
    ed.click('seg:Лестница')
    check(info()['kind'] == 'Stairs', 'card on «Лестница»')
    ed.click('build:rise:144')
    ed.click('build:stair_w:48')
    ed.inp({'move': px((-140, -220, ftop))[0]}, {'wait': 4}, frames=4)
    check('ступень до 12' in info()['hint'] and 'на 18' in info()['hint'], f'hint states the step heights: {info()["hint"]}')
    hover_drag((-140, -220, ftop), (-140, -200, ftop))
    i = info()
    check(i['error'] and 'круто' in i['error'], f'a too-steep stair is refused while dragging: {i["error"]}')
    ed.inp({'drag': {'to': px((-140, 20, ftop))[0], 'frames': 10}}, {'wait': 4}, frames=4)
    i = info()
    check(i['error'] is None and i['readout'] and '12 ступ.' in i['readout'], f'readout while dragging: {i["readout"]}')
    ed.shot('1_stair_ghost')
    ed.inp({'release': 'left'}, frames=8)
    st = of('stair')
    check(len(st) == 1 and st[0]['steps'] == 12 and st[0]['z'][1] == ftop and st[0]['z'][2] == ftop + 144 and st[0]['brushes'] == 12,
          f'stair from the floor top up 144 in 12 steps: {st}')

    # 3. a short stair on the ground (two clicks)
    ed.click('build:rise:48')
    cam([420, -1200, 760], [36, 90])
    click((300, -300, 0))
    click((300, -204, 0))
    st = of('stair')
    s2 = [s for s in st if s['a'][0] > 200]
    check(len(s2) == 1 and s2[0]['steps'] == 4 and s2[0]['z'][0] < s2[0]['z'][1], f'ground stair by two clicks, 4 steps, foot in the ground: {s2}')
    n = len(info()['parts'])
    ctrl('z')
    check(len(info()['parts']) == n - 1, 'one undo per stair')
    ctrl('y')

    # 4. fences: rails by dragging, a palisade by two clicks; right click drops a drag
    ed.click('seg:Ограда')
    check(info()['kind'] == 'Fence', 'card on «Ограда»')
    ed.click('build:fence:0')
    ed.click('build:fence_h:48')
    drag((448, -320, 0), (704, -320, 0))
    fe = of('fence')
    # the ground starts rising at x 512, so the rails bend with it at every 32-unit station past there
    check(len(fe) == 1 and fe[0]['fence'] == 'rail' and len(fe[0]['posts']) == 5 and fe[0]['brushes'] > 7
          and all(lo < hi - 48 + 1 for _, _, lo, hi in fe[0]['posts']) and fe[0]['posts'][-1][3] > fe[0]['posts'][0][3] + 4,
          f'rail fence: 5 posts, rails following the rise: {fe}')
    pa, pb = px((448, -200, 0), (704, -200, 0))
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 10}}, {'click': 'right'}, {'wait': 2}, {'release': 'left'}, frames=6)
    check(len(of('fence')) == 1 and info()['drawing'] is None, 'right click during the drag: no fence')
    ed.click('build:fence:1')
    click((448, -160, 0))
    click((704, -96, 0))
    fe = of('fence')
    check(len(fe) == 2 and fe[1]['fence'] == 'stake' and fe[1]['brushes'] >= 20, f'palisade by two clicks: {fe[1:] }')
    ed.key('Escape')
    check(ed.ui().get('tool') == 'Build' or ed.ui().get('tool') == 'Select', 'Esc steps back')

    cam([-900, -1000, 420], [20, 40])
    ed.shot('2_found_room')
    cam([-40, -620, 260], [22, 90])
    ed.shot('3_stairs')
    cam([-30, -90, 70], [10, 80])
    ed.shot('3b_stair_inside')
    cam([560, -560, 120], [14, 90])
    ed.shot('4_fences')
    cam([840, -40, 70], [8, 215])
    ed.shot('4b_fences_back')

    before = sorted((p['kind'], str(p.get('a', p.get('poly')))) for p in info()['parts'])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((p['kind'], str(p.get('a', p.get('poly')))) for p in info()['parts'])
    check(after == before, f'after reopening the same {len(after)} parts')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
