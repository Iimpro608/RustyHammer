"""«Цоколь» on the sandbox test map: a room on bare ground stands on a stone block a ledge wider than it,
over the highest ground under it; the next room sharing a wall makes the block one bigger block at the
same top; one undo takes the room and gives the old block back; a free-standing wall gets a strip;
with the plinth off the walls go into the ground and the card names the cost.
usage: h_plinth.py [scale]"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'hpl_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def of(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(10)


try:
    ed.wait_loaded()
    time.sleep(1)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Комната')
    check(info().get('plinth') is True, 'the plinth is on by default')
    ed.house(op='room', a=[-256, -256], b=[128, 64])
    pl = of('found')
    walls = of('wall')
    check(len(pl) == 1, f'one plinth under the room: {len(pl)}')
    if pl:
        xs = sorted({p[0] for p in pl[0]['poly']})
        top = pl[0]['z'][1]
        check(xs == [-256 - 10, 128 + 10], f'a ledge of 4 past the walls (t 12): x {xs}')
        check(all(w['base'] == top and w['bottom'] == top for w in walls), f'walls stand on its top {top}: {[(w["bottom"], w["base"]) for w in walls]}')
        check(info()['level'] is None, f'the working level stays on the ground: {info()["level"]}')
    cam([-64, -900, 200], [10, 90])
    ed.shot('1_room')

    # the next room sharing the east wall: one block, same top
    ed.house(op='room', a=[128, -256], b=[384, 64])
    pl2 = of('found')
    check(len(pl2) == 1 and sorted({p[0] for p in pl2[0]['poly']}) == [-266, 394] and pl and pl2[0]['z'][1] == pl[0]['z'][1],
          f'the neighbour widens the block: {[(sorted({p[0] for p in x["poly"]}), x["z"]) for x in pl2]}')
    cam([64, -900, 200], [10, 90])
    ed.shot('2_two_rooms')
    ctrl('z')
    check(len(of('found')) == 1 and of('found')[0]['poly'] == (pl[0]['poly'] if pl else None) and len(of('wall')) == 4, 'one undo gives the old block back')

    # a free-standing wall gets a strip
    ed.click('seg:Стена')
    ed.house(op='wall', a=[-256, 300], b=[128, 300])
    fw = [w for w in of('wall') if w['a'][1] == 300]
    strips = [p for p in of('found') if max(q[1] for q in p['poly']) > 280]
    check(len(fw) == 1 and len(strips) == 1 and fw[0]['base'] == strips[0]['z'][1], f'a free wall on its strip: {fw and fw[0]["base"]} {[s["z"] for s in strips]}')

    # plinth off: walls in the ground, the card says what that costs
    ed.click('build:plinth')
    check(info().get('plinth') is False, 'the plinth turns off')
    line = info().get('seams_line') or ''
    check('без цоколя: около 36 швов' in line.lower(), f'the wall card names the cost without a plinth: {line}')
    ed.click('seg:Комната')
    # the card keeps the plinth per kind: the room's is still on
    if info().get('plinth'):
        ed.click('build:plinth')
    line = info().get('seams_line') or ''
    check('без цоколя: около 156 швов' in line.lower(), f'so does the room card: {line}')
    ed.click('seg:Стена')
    ed.house(op='wall', a=[-256, 500], b=[128, 500])
    w = next(w for w in of('wall') if w['a'][1] == 500)
    check(w['bottom'] < w['base'] and not [p for p in of('found') if max(q[1] for q in p['poly']) > 480], f'without it the wall goes into the ground: {w["bottom"]} < {w["base"]}')
    cam([-64, -300, 260], [25, 90])
    ed.shot('3_walls')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
