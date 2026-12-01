"""Build tool, item 4 (roofs), through real input on the sbhouse test map: four rooms, then a gable, a hip,
a single-pitch and a flat roof put on them by clicking; R turns the ridge; a roof on a room that has one
is refused; a room wall moved by its arrow carries the roof; undo; save, reopen, vbsp++-ready file.
usage: h4_roof.py [scale]; leaves maps/h4_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h4_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def roofs():
    return [p for p in info()['parts'] if p['kind'] == 'roof']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 4}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


# four rooms: (corner a, corner b) on the flat part of the map
ROOMS = [((-640, -256), (-320, -64)), ((-192, -256), (128, -64)), ((-640, 128), (-384, 384)), ((-192, 128), (128, 320))]
SHAPES = ['gable', 'hip', 'shed', 'flat']

try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-260, -1300, 900], [40, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Комната')
    # these checks are about walls in the ground; the plinth has h_plinth.py. The card keeps it per kind,
    # so it goes off once the room is chosen
    ed.house(op='settings', plinth=False)
    ed.click('build:room_ceiling')
    for a, b in ROOMS:
        pa, pb = px((a[0], a[1], 0), (b[0], b[1], 0))
        # off any room first: an arrow of a room under the cursor would take the press
        ed.inp({'move': px((-260, 900, 0))[0]}, {'wait': 3}, frames=3)
        ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=8)
    nw = len([p for p in info()['parts'] if p['kind'] == 'wall'])
    check(nw == 16, f'four rooms of four walls: {nw}')
    if nw != 16:
        print('   walls:', [(p['a'], p['b']) for p in info()['parts'] if p['kind'] == 'wall'])
    ed.click('seg:Крыша')
    check(info()['kind'] == 'Roof', 'card on «Крыша»')
    ed.click('build:pitch:40')
    for k, ((a, b), shape) in enumerate(zip(ROOMS, SHAPES)):
        ed.click(f'build:roof:{k}')
        c = ((a[0] + b[0]) / 2, (a[1] + b[1]) / 2 + (40 if shape == 'shed' else 0), 0)
        p = px(c)[0]
        ed.inp({'move': p}, {'wait': 5}, frames=5)
        i = info()
        check(i['fill'] is not None and 'крыша на эту комнату' in i['hint'], f'{shape}: ghost over the room ({i["hint"]}, {i["error"]})')
        if k == 0:
            ed.shot('1_ghost')
            s0 = None
            click(p)
            r = roofs()[-1]
            check(r['shape'] == 'gable' and r['z'] == 144 and r['brushes'] >= 6, f'gable on the walls\' top: {r["shape"]} z {r["z"]}, {r["brushes"]} brushes')
            s0 = r['side']
            ctrl('z')
            ed.inp({'move': p}, {'wait': 3}, frames=3)
            ed.key('r')
            ed.settle(4)
            click(p)
            r = roofs()[-1]
            check(r['side'] % 2 != s0 % 2, f'R turns the ridge: side {s0} -> {r["side"]}')
        else:
            click(p)
            r = roofs()[-1]
            check(r['shape'] == shape, f'{shape} roof built: {r["shape"]}, {r["brushes"]} brushes')
    check(len(roofs()) == 4, f'four roofs: {len(roofs())}')
    # a second roof on the same room is refused
    a, b = ROOMS[1]
    ed.click('build:roof:0')
    ed.inp({'move': px(((a[0] + b[0]) / 2 + 9, (a[1] + b[1]) / 2, 0))[0]}, {'wait': 5}, frames=5)
    check('уже есть крыша' in (info()['error'] or ''), f'a second roof is refused: {info()["error"]}')
    cam([-900, -1100, 520], [22, 40])
    ed.shot('2_roofs')
    cam([400, 700, 420], [22, 220])
    ed.shot('2b_roofs_back')
    cam([-480, -160, 70], [6, 0])
    ed.shot('2c_gable_inside')

    # the hip room's east wall moved 64 east by its arrow: the roof follows
    ed.click('seg:Комната')
    cam([-260, -1300, 900], [40, 90])
    east = next(p for p in info()['parts'] if p['kind'] == 'wall' and p['a'][0] == 128 and p['a'][1] == -256)
    ed.inp({'move': px((-32, -160, 0))[0]}, {'wait': 4}, frames=4)
    hp = next(h['px'] for h in info()['handles'] if h['ent'] == east['ent'])
    tgt = px((192, -160, 154))[0]
    ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': tgt, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
    hip = next(r for r in roofs() if r['shape'] == 'hip')
    check(max(q[0] for q in hip['poly']) == 192, f'hip roof followed the wall: x up to {max(q[0] for q in hip["poly"])}')
    ctrl('z')
    hip = next(r for r in roofs() if r['shape'] == 'hip')
    check(max(q[0] for q in hip['poly']) == 128, 'one undo puts wall and roof back')

    # two rooms one behind the other, seen low from the south: pointing at the near room's front wall
    # roofs the near room, not the one behind it
    ed.house(op='room', a=[400, -256], b=[656, -64])
    ed.house(op='room', a=[400, 0], b=[656, 256])
    ed.click('seg:Крыша')
    ed.click('build:roof:0')
    cam([528, -900, 140], [6, 90])
    wall = px((528, -262, 60))[0]
    ed.inp({'move': wall}, {'wait': 5}, frames=5)
    check(info()['fill'] is not None, f'the front wall offers a roof: {info()["hint"]} / {info()["error"]}')
    n0 = len(roofs())
    click(wall)
    new = roofs()[n0:] if len(roofs()) > n0 else []
    ys = [q[1] for q in new[0]['poly']] if new else []
    check(new and max(ys) <= -64 + 40 and min(ys) >= -256 - 40, f'the roof went on the near room: y {min(ys, default=None)}..{max(ys, default=None)}')
    ed.inp({'move': wall}, {'wait': 5}, frames=5)
    check('уже есть крыша' in (info()['error'] or ''), f'the near room is now taken, not the one behind: {info()["error"]}')

    before = sorted((r['shape'], str(r['poly'])) for r in roofs())
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((r['shape'], str(r['poly'])) for r in roofs())
    check(after == before, f'after reopening the same {len(after)} roofs')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
