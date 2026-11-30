"""Build tool, «Дом целиком» and a street, through real input on the sbhouse test map: a medium house of
two rooms from the picture tiles, turned with R, put down in one step and taken back with one undo; the
same house again; «Копия дома» from «Править», turned by 90° and put down beside it; the copy has rooms of
its own, so «Править» on it leaves the original alone; save and reopen.
usage: h8_house.py [scale]; leaves maps/h8h_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h8h_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def of(kind, parts=None):
    return [p for p in (parts or info()['parts']) if p['kind'] == kind]


def click(p, frames=10):
    ed.inp({'move': px(p)[0]}, {'wait': 4}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def front(walls):
    """The wall along x nearest the camera, which looks along +y."""
    return min((w for w in walls if abs(w['a'][1] - w['b'][1]) < 0.5), key=lambda w: w['a'][1])


def summary(parts):
    walls = of('wall', parts)
    ops = [o for w in walls for o in w['ops']]
    return {
        'walls': len(walls), 'groups': len({w['group'] for w in walls if w['group']}),
        'doors': sum(o['kind'] == 'door' for o in ops), 'windows': sum(o['kind'] == 'window' for o in ops),
        'roofs': len(of('roof', parts)), 'floors': len(of('floor', parts)),
    }


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([0, -1700, 1300], [42, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')

    # 1. «Дом целиком»: medium, two rooms, from the picture tiles
    ed.click('seg:Дом целиком')
    check(info()['kind'] == 'House', 'card on «Дом целиком»')
    ed.click('build:house_size:m')
    ed.click('build:house_rooms:2')
    c = info()['card']
    check(c['house_size'] == 1 and c['house_rooms'] == 2, f'medium, two rooms picked: {c}')
    ed.shot('0_card')
    ed.inp({'move': px((0, 0, 0))[0]}, {'wait': 6}, frames=6)
    i = info()
    check(i['error'] is None, f'the ghost fits: {i["error"]}')
    ed.shot('1_ghost')
    ed.key('r')
    ed.inp({'wait': 4}, frames=4)
    check(info()['card']['house_turn'] == 1, 'R turns the house')
    ed.key('r'); ed.key('r'); ed.key('r')
    ed.inp({'wait': 4}, frames=4)
    check(info()['card']['house_turn'] == 0, 'four turns come round')
    n0 = len(info()['parts'])
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    parts = info()['parts']
    s = summary(parts)
    check(s['groups'] == 2 and s['walls'] >= 7 and s['roofs'] == 2 and s['floors'] == 2, f'two rooms with floors and roofs: {s}')
    check(s['doors'] >= 2 and s['windows'] >= 2, f'a door between the rooms, a front door, windows: {s}')
    ctrl('z')
    check(len(info()['parts']) == n0, 'one undo takes the whole house')
    ctrl('y')
    check(summary(info()['parts']) == s, 'redo brings it back')

    # 2. a street: «Копия дома» from «Править», turned 90° and put down beside it
    ed.click('seg:Править')
    w0 = front(of('wall'))
    mid = ((w0['a'][0] + w0['b'][0]) / 2 + 40, w0['a'][1] - w0['t'] / 2, w0['base'] + 40)
    click(mid)
    check(info()['sel'] and info()['sel']['view'] == 'wall', f'a wall of the house picked: {info()["sel"]}')
    ed.click('build:copy_house')
    c = info()['card']['copy']
    check(c and c['parts'] == len(parts) - n0, f'the whole house goes with the cursor: {c}, house of {len(parts) - n0}')
    ed.inp({'move': px((640, 0, 0))[0]}, {'wait': 6}, frames=6)
    ed.key('r')
    ed.inp({'wait': 6}, frames=6)
    check(info()['card']['copy']['turn'] == 1 and info()['error'] is None, f'copy turned, fits: {info()["error"]}')
    ed.shot('2_copy_ghost')
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    p2 = info()['parts']
    s2 = summary(p2)
    check(s2['walls'] == 2 * s['walls'] and s2['groups'] == 4 and s2['roofs'] == 4, f'the street has two houses, four rooms of their own: {s2}')
    far = [w for w in of('wall', p2) if w['a'][0] > 400]
    xs = [p for w in far for p in (w['a'], w['b'])]
    span = (max(p[0] for p in xs) - min(p[0] for p in xs), max(p[1] for p in xs) - min(p[1] for p in xs)) if xs else (0, 0)
    near = [w for w in of('wall', p2) if w['a'][0] < 400]
    ys = [p for w in near for p in (w['a'], w['b'])]
    span0 = (max(p[0] for p in ys) - min(p[0] for p in ys), max(p[1] for p in ys) - min(p[1] for p in ys)) if ys else (0, 0)
    check(abs(span[0] - span0[1]) < 1 and abs(span[1] - span0[0]) < 1, f'the copy stands turned by 90°: {span} against {span0}')
    ctrl('z')
    check(summary(info()['parts']) == s, 'one undo takes the copy')
    ctrl('y')

    # 3. the copy is a house of its own: a taller room there leaves the original as it was
    cw = front([w for w in of('wall') if w['a'][0] > 400])
    mid = ((cw['a'][0] + cw['b'][0]) / 2 + 40, cw['a'][1] - cw['t'] / 2, cw['base'] + 40)
    cam([640, -1300, 900], [38, 90])
    ed.click('seg:Править')
    click(mid)
    check(info()['sel'] and info()['sel']['view'] == 'wall', f'a wall of the copy picked: {info()["sel"]}')
    ed.click('build:edit_room')
    time.sleep(0.5)
    ed.click('build:height:176')
    time.sleep(0.5)
    p3 = info()['parts']
    orig = [w for w in of('wall', p3) if w['a'][0] < 400]
    check(all(abs(w['top'] - w['base'] - 144) < 0.5 for w in orig), f'the original keeps its height: {sorted({w["top"] - w["base"] for w in orig})}')
    tall = [w for w in of('wall', p3) if w['group'] == cw['group']]
    check(tall and all(abs(w['top'] - w['base'] - 176) < 0.5 for w in tall), f'the copied room is taller: {sorted({w["top"] - w["base"] for w in tall})}')
    ed.key('Escape')

    cam([300, -1100, 600], [26, 90])
    ed.shot('3_street')
    cam([-420, -420, 300], [20, 45])
    ed.shot('4_house_corner')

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
