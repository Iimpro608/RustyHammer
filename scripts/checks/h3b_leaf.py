"""Build tool, opening leaves («Со створкой»), through real input on the sbhouse test map: a room; a door
and a window with leaves cut to the model's size, the leaf props standing in them; a door dragged along
the wall carries its leaf; Delete fills the opening in and takes the leaf; a plain door has none;
undo brings a leaf back; save and reopen keep the leaves.
usage: h3b_leaf.py [scale]; leaves maps/h3b_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h3b_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def south():
    return next(p for p in info()['parts'] if p['kind'] == 'wall' and p['a'][1] == -256 and p['b'][1] == -256)


def leaves():
    return info()['leaves']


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
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Комната')
    a, b = px((-256, -256, 0), (128, 64, 0))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 2}, {'release': 'left'}, frames=8)
    ed.click('seg:Проём')
    ed.click('build:op:door')
    check(not info().get('op_leaf'), 'leaf is off by default')
    ed.click('build:op_leaf')

    # 1. a door with its leaf: the opening takes the model's size
    ed.inp({'move': px((-128, -262, 40))[0]}, {'wait': 4}, frames=4)
    click(px((-128, -262, 40))[0])
    w = south()
    o = w['ops'][0] if w['ops'] else {}
    lv = leaves()
    check(len(lv) == 1 and 'door01_left' in (lv[0]['model'] or ''), f'working door leaf: {lv}')
    check(o.get('w', 0) >= 32 and o.get('h', 0) >= 72 and not o.get('arch'), f'opening cut to the leaf: {o}')
    if lv:
        x, y, z = (float(v) for v in lv[0]['origin'].split())
        check(abs(y - (-256)) < w['t'] and abs(x - (-256 + o['at'])) < o['w'], f'leaf stands in the opening: {lv[0]["origin"]}')
    cam([-128, -520, 70], [2, 90])
    ed.shot('1_door_leaf')
    cam([-128, -40, 70], [2, -90])
    ed.shot('1b_door_leaf_in')
    cam([-64, -900, 200], [8, 90])

    # 2. a window with its leaf
    ed.click('build:op:window')
    click(px((48, -262, 70))[0])
    lv = leaves()
    check(len(lv) == 2 and any('du_window' in (l['model'] or '') for l in lv), f'window leaf: {[l["model"] for l in lv]}')

    # 3. the door dragged along the wall: its leaf goes along, in one undo step
    ed.click('build:op:door')
    door_tag = next(l for l in leaves() if 'door01' in l['model'])['tag']
    at0 = south()['ops'][0]['at']
    d = px((-256 + at0, -262, 40))[0]
    ed.inp({'move': d}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': px((-256 + at0 + 48, -262, 40))[0], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
    at1 = south()['ops'][0]['at']
    lv = leaves()
    dl = [l for l in lv if 'door01' in l['model']]
    check(at1 != at0 and len(dl) == 1 and dl[0]['tag'] != door_tag and float(dl[0]['tag'].split(';')[2]) == at1,
          f'leaf moved with the door: {at0} -> {at1}, {[l["tag"] for l in dl]}')
    check(len(lv) == 2, f'window leaf untouched: {len(lv)}')
    ctrl('z')
    check(south()['ops'][0]['at'] == at0 and [l['tag'] for l in leaves() if 'door01' in l['model']] == [door_tag], 'one undo puts door and leaf back')

    # 4. Delete fills the window in and takes its leaf
    wat = next(o['at'] for o in south()['ops'] if o['kind'] == 'window')
    ed.inp({'move': px((-256 + wat, -262, 70))[0]}, {'wait': 4}, frames=4)
    ed.key('Delete')
    lv = leaves()
    check(len(lv) == 1 and 'door01' in lv[0]['model'], f'filled window took its leaf: {[l["model"] for l in lv]}')

    # 5. a door without a leaf
    ed.click('build:op_leaf')
    click(px((60, -262, 40))[0])
    check(len(south()['ops']) == 2 and len(leaves()) == 1, f'plain door has no leaf: {len(south()["ops"])} openings, {len(leaves())} leaves')

    before = (sorted(l['tag'] for l in leaves()), [o for o in south()['ops']])
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = (sorted(l['tag'] for l in leaves()), [o for o in south()['ops']])
    check(after == before, f'after reopening: {after}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
