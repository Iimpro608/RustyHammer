"""Build tool, item 2 (room, floor, ceiling, storey), through real input on the sbhouse test map:
a room by dragging is four walls, a floor and a ceiling in one undo step; its wall arrows move a wall
with the neighbours and the slabs; a room beside it reuses the shared wall; the floor and ceiling
tools fill a closed loop of walls, an L-shaped one in convex pieces; «Этаж выше» puts a room on top.
usage: h2_room.py [scale]   (WF_SCALE, 1.0 or 1.5); leaves maps/h2_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h2_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def drag(a, b, frames=16):
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=8)


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 2}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-300, -1100, 640], [38, 80])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Комната')
    # these checks are about walls in the ground; the plinth has h_plinth.py. The card keeps it per kind,
    # so it goes off once the room is chosen
    ed.house(op='settings', plinth=False)
    check(info()['kind'] == 'Room', 'the card switches to «Комната»')

    # 1. a room by dragging: 4 walls, a floor, a ceiling, one group, one undo step
    a, b = px((-256, -256, 0), (128, 64, 0))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, frames=4)
    i = info()
    check(i['readout'] and '384 × 320' in i['readout'], f'size readout while dragging: {i["readout"]}')
    ed.shot('1_drag')
    ed.inp({'release': 'left'}, frames=8)
    p = parts()
    walls = [x for x in p if x['kind'] == 'wall']
    slabs = [x for x in p if x['kind'] in ('floor', 'ceiling')]
    groups = {x['group'] for x in p}
    check(len(walls) == 4 and len(slabs) == 2 and len(groups) == 1 and None not in groups, f'room = 4 walls + floor + ceiling in one group: {len(walls)} {len(slabs)} {groups}')
    fl = [x for x in slabs if x['kind'] == 'floor']
    if fl:
        xs = [q[0] for q in fl[0]['poly']]
        check(min(xs) == -250 and max(xs) == 122 and fl[0]['z'] == [-12, 4], f'floor inside the walls\' faces, 4 above the ground: x {min(xs)}..{max(xs)} z {fl[0]["z"]}')
    ctrl('z')
    check(len(parts()) == 0, f'Ctrl+Z takes the whole room away: {len(parts())}')
    ctrl('y')
    check(len(parts()) == 6, f'Ctrl+Y brings it back: {len(parts())}')
    cam([-560, -620, 330], [22, 48])
    ed.shot('2_room_out')
    cam([-200, -200, 70], [8, 30])
    ed.shot('2b_room_in')

    # 2. the east wall's arrow drags the wall 64 east: neighbours and slabs follow
    cam([-300, -1100, 640], [38, 80])
    ed.inp({'move': px((-64, -96, 0))[0]}, {'wait': 4}, frames=4)
    h = info()['handles']
    east = next((x for x in parts('wall') if x['a'][0] == 128 and x['b'][0] == 128), None)
    hp = next((x['px'] for x in h if east and x['ent'] == east['ent']), None)
    check(len(h) == 4 and hp is not None, f'four wall arrows, the east one on screen: {len(h)} {hp}')
    if hp:
        tgt = px((192, -96, 154))[0]
        ed.inp({'move': hp}, {'wait': 3}, frames=3)
        check('сдвинуть' in info()['hint'], f'hint over the arrow: {info()["hint"]}')
        ed.inp({'press': 'left'}, {'drag': {'to': tgt, 'frames': 16}}, frames=4)
        i = info()
        check(i['grab'] and abs(i['grab']['by']) == 64, f'dragging the arrow: by {i["grab"]}, readout {i["readout"]}')
        ed.shot('3_move')
        ed.inp({'release': 'left'}, frames=8)
        p = parts()
        xs = sorted({q for x in p if x['kind'] == 'wall' for q in (x['a'][0], x['b'][0])})
        fl = [x for x in p if x['kind'] == 'floor']
        check(xs == [-256, 192], f'walls now span x -256..192: {xs}')
        check(fl and max(q[0] for q in fl[0]['poly']) == 186, f'floor followed: {fl and max(q[0] for q in fl[0]["poly"])}')
        check(len(p) == 6, f'still six parts: {len(p)}')
        ctrl('z')
        xs = sorted({q for x in parts('wall') for q in (x['a'][0], x['b'][0])})
        check(xs == [-256, 128], f'one undo puts the wall back: {xs}')
        ctrl('y')

    # 3. a room against it shares the wall at x 192
    cam([100, -1000, 760], [42, 90])
    a, b = px((192, -256, 0), (448, 64, 0))
    drag(a, b)
    p = parts()
    if len(p) != 11:
        i = info()
        print('   debug:', i['error'], i['drawing'], i['grab'], i['hint'], [(x['kind'], x.get('a'), x.get('b')) for x in p])
    check(len(p) == 6 + 3 + 2, f'second room adds 3 walls (the shared one stays) + 2 slabs: {len(p)}')
    cam([150, -900, 700], [45, 90])
    ed.shot('4_two_rooms')

    # 4. right click during a room drag drops it
    n0 = len(parts())
    a, b = px((-700, -700, 0), (-400, -500, 0))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 10}}, {'click': 'right'}, {'wait': 2}, {'release': 'left'}, frames=6)
    check(len(parts()) == n0 and info()['drawing'] is None, 'right click during the drag: nothing built')

    # 5. walls drawn by hand, then «Пол» and «Потолок» fill them; an L in convex pieces
    ed.click('seg:Стена')
    ed.house(op='settings', plinth=False)
    cam([-560, -1300, 700], [40, 85])
    L = [(-832, -832), (-448, -832), (-448, -640), (-640, -640), (-640, -448), (-832, -448), (-832, -832)]
    pts = px(*[(x, y, 0) for x, y in L])
    for q in pts:
        click(q)
    check(len(parts('wall')) == 7 + 6, f'six hand-drawn walls of an L: {len(parts("wall")) - 7}')
    ed.click('seg:Пол')
    inside = px((-736, -736, 0))[0]
    ed.inp({'move': inside}, {'wait': 4}, frames=4)
    i = info()
    check(i['fill'] is not None and 'на всю комнату' in i['hint'], f'floor tool offers the whole room: {i["hint"]}')
    ed.shot('5_fill_ghost')
    click(inside)
    fl = [x for x in parts('floor') if x['poly'][0][0] < -400]
    check(len(fl) == 2, f'L floor = two convex pieces: {len(fl)}')
    ed.inp({'move': [inside[0] + 4, inside[1]]}, {'wait': 4}, frames=4)
    check('уже есть пол' in (info()['error'] or ''), f'a second floor there is refused: {info()["error"]}')
    ed.click('seg:Потолок')
    ed.inp({'move': inside}, {'wait': 4}, frames=4)
    click(inside)
    cl = [x for x in parts('ceiling') if x['poly'][0][0] < -400]
    check(len(cl) == 2 and all(x['z'] == [135, 143] for x in cl), f'L ceiling 1 under the wall tops: {[x["z"] for x in cl]}')
    cam([-790, -500, 80], [12, -50])
    ed.shot('5b_L_inside')

    # 6. «Этаж выше»: a room on top of the first stands on its walls, no foot into the ground
    ed.click('seg:Комната')
    cam([-300, -1100, 760], [38, 80])
    ed.click('build:level_up')
    lvl = info()['level']
    check(lvl == 144, f'working level = top of the last room: {lvl}')
    a, b = px((-256, -256, 144), (128, 64, 144))
    drag(a, b)
    up = [x for x in parts('wall') if x['base'] == 144]
    check(len(up) >= 3 and all(x['bottom'] == 144 for x in up), f'upper walls stand on the storey: {[(x["bottom"], x["base"]) for x in up]}')
    cam([-700, -800, 520], [25, 45])
    ed.shot('6_storey')

    # 7. save and reopen: all parts known again
    before = sorted((x['kind'], str(x.get('a', x.get('poly')))) for x in parts())
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((x['kind'], str(x.get('a', x.get('poly')))) for x in parts())
    check(after == before, f'after reopening the same {len(after)} parts')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
