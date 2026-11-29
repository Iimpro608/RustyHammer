"""Build tool, item 3 (openings), through real input on the sbhouse test map: a room, then a door and a
window put in by clicking its walls, the ghost sliding along the wall, a door dragged along it, an
opening refused at a corner, Delete filling an opening in (the wall heals to one brush), undo, save,
reopen and a vbsp++-ready file.
usage: h3_open.py [scale]; leaves maps/h3_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h3_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def south():
    """The room's south wall (y = -256)."""
    return next(p for p in info()['parts'] if p['kind'] == 'wall' and p['a'][1] == -256 and p['b'][1] == -256)


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-64, -900, 200], [8, 90])
    ed.click('tool:Строить')
    ed.click('seg:Комната')
    ed.click('build:room_ceiling')
    a, b = px((-256, -256, 0), (128, 64, 0))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 2}, {'release': 'left'}, frames=8)
    check(len([p for p in info()['parts'] if p['kind'] == 'wall']) == 4, 'a room to cut openings into')
    ed.click('seg:Проём')
    ed.click('build:op:door')
    check(info()['kind'] == 'Opening', 'card on «Проём», door chosen')

    # 1. the ghost follows the cursor along the wall; a click puts the door in
    p1, p2 = px((-150, -262, 40), (40, -262, 40))
    ed.inp({'move': p1}, {'wait': 4}, frames=4)
    r1 = info()['readout']
    ed.inp({'move': p2}, {'wait': 4}, frames=4)
    r2 = info()['readout']
    check(r1 and r2 and r1 != r2 and 'слева' in r1, f'ghost slides along the wall: «{r1}» → «{r2}»')
    ed.shot('1_ghost')
    d1 = px((-128, -262, 40))[0]
    click(d1)
    w = south()
    check(w['openings'] == 1 and w['brushes'] == 4, f'door: wall in 4 brushes (two piers, a lintel, the buried threshold): {w["openings"]} {w["brushes"]}')
    ed.inp({'move': px((-128, -300, 300))[0]}, {'wait': 3}, frames=3)
    ed.shot('1b_door')

    # 2. a window next to it: sill and lintel too
    ed.click('build:op:window')
    click(px((32, -262, 64))[0])
    w = south()
    check(w['openings'] == 2 and w['brushes'] == 7, f'window: piers, sill, lintel: {w["openings"]} openings, {w["brushes"]} brushes')

    # 3. a door too close to the corner is refused, the reason by the cursor
    ed.click('build:op:door')
    ed.inp({'move': px((-226, -262, 40))[0]}, {'wait': 4}, frames=4)
    i = info()
    corner_ok = i['error'] is None
    n0 = south()['openings']
    click(px((-226, -262, 40))[0])
    check(south()['openings'] == n0 + (1 if corner_ok else 0), f'near the corner the door is pushed clear or refused: error {i["error"]}')
    if corner_ok:
        ctrl('z')

    # 4. the door dragged 48 along the wall; the hint over it says so
    d = px((-128, -262, 40))[0]
    ed.inp({'move': d}, {'wait': 4}, frames=4)
    check('сдвинуть проём' in info()['hint'], f'hint over an opening: {info()["hint"]}')
    tgt = px((-80, -262, 40))[0]
    ed.inp({'press': 'left'}, {'drag': {'to': tgt, 'frames': 14}}, {'wait': 3}, frames=4)
    s = info()['slide']
    check(s is not None and abs(s['at'] - (176 - 0)) <= 1, f'sliding: {s}')
    ed.inp({'release': 'left'}, frames=8)
    w = south()
    check(w['openings'] == 2, 'still two openings after the move')
    ctrl('z')
    ctrl('y')

    # 5. Delete over the window fills it in; the wall heals
    ed.inp({'move': px((32, -262, 64))[0]}, {'wait': 4}, frames=4)
    ed.key('Delete')
    ed.settle(6)
    w = south()
    check(w['openings'] == 1 and w['brushes'] == 4, f'window filled in: {w["openings"]} openings, {w["brushes"]} brushes')
    cam([-120, -520, 90], [5, 75])
    ed.shot('2_after')
    cam([-120, 0, 70], [5, -100])
    ed.shot('2b_inside')

    # 5b. an arch in the east wall (x = 128): wedges under a chord line, valid brushes for vbsp
    cam([700, -96, 160], [8, 180])
    ed.click('build:op:arch')
    click(px((134, -96, 60))[0])
    east = next(p for p in info()['parts'] if p['kind'] == 'wall' and p['a'][0] == 128 and p['b'][0] == 128)
    check(east['openings'] == 1 and east['brushes'] > 4, f'arch: {east["openings"]} opening, {east["brushes"]} brushes')
    ed.inp({'move': px((400, 300, 300))[0]}, {'wait': 3}, frames=3)
    cam([420, -96, 90], [4, 180])
    ed.shot('3_arch')

    # 6. save and reopen
    before = south()
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = south()
    check(after['openings'] == before['openings'] and after['brushes'] == before['brushes'], f'after reopening: {after["openings"]} openings')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
