"""Thing icons in «Как в игре», by the mouse, on the sbhouse test map: a closed room (no plinth) with a lamp
inside and a lamp outside in front of its east wall, the camera outside looking at that wall.
- the lamp in plain sight is drawn and a click on its icon picks it;
- the lamp inside is not drawn through the wall, and a click on the wall where it would be does not pick it;
- picked another way (here by the port, as from the list) it shows through the wall, to see where it is;
- the camera inside the room: that lamp is in plain sight, drawn and picked by a click.
In «Ровный свет» the hidden one is drawn faint as before.
Frames: sbhouse/shots/markers_game_*.png
usage: markers_game.py"""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'markers_game'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
A, B = (-256, 64), (192, 384)
MID = ((A[0] + B[0]) / 2, (A[1] + B[1]) / 2)
ed = None


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(10)
    time.sleep(1.2)
    ed.settle(6)


def drawn():
    return {int(m[0]): m[1:] for m in (ed.ui().get('markers') or [])}


def picked(i):
    return any(e['id'] == i and e['selected'] for e in ed.call(cmd='list', **{'class': 'light'}, limit=50)['entities'])


def light(game):
    mode = lambda: (ed.call(cmd='status').get('light') or {}).get('mode') or ''
    if game and ed.rect('daylight:offer_yes') is not None:
        ed.click('daylight:offer_yes')
    elif game != mode().startswith('Как в игре'):
        r = ed.rect('daylight:switch')
        ed.inp({'move': [r[0] + (r[2] - r[0]) * (0.75 if game else 0.25), (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=8)
    t0 = time.time()
    while time.time() - t0 < 120 and (game != mode().startswith('Как в игре') or (ed.call(cmd='status').get('light') or {}).get('busy')):
        time.sleep(0.5)
    ed.settle(10)
    time.sleep(1)
    return mode()


def click(p):
    ed.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=8)
    ed.settle(6)


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    base = min(w['base'] for w in ed.house(op='info')['parts'] if w['kind'] == 'wall')
    inside = ed.call(cmd='place', **{'class': 'light'}, pos=[MID[0], MID[1], base + 70], ground=False)['id']
    outside = ed.call(cmd='place', **{'class': 'light'}, pos=[B[0] + 140, MID[1] - 60, base + 70], ground=False)['id']
    ed.call(cmd='tool', name='select')
    ed.call(cmd='select', ids=[])
    ed.key('Escape', frames=4)
    mode = light(True)
    check(mode.startswith('Как в игре'), f'«Как в игре» on: {mode}')
    out_cam = ([B[0] + 520, MID[1], base + 90], [4, 180])
    cam(*out_cam)
    d = drawn()
    check(outside in d, f'the lamp in plain sight is drawn: {sorted(d)}')
    check(inside not in d, f'the lamp behind the wall is not drawn through it: {sorted(d)}')
    ed.shot('1_game_outside')
    if outside in d:
        click(d[outside][:2])
        check(picked(outside), 'a click on its icon picks the lamp in sight')
    ed.call(cmd='select', ids=[])
    ed.settle(4)
    q = px([MID[0], MID[1], base + 70])[0]
    click(q)
    check(not picked(inside), 'a click on the wall where the hidden lamp would be does not pick it')
    ed.call(cmd='select', ids=[])
    ed.key('Escape', frames=4)

    ed.call(cmd='select', ids=[inside])
    ed.settle(6)
    d = drawn()
    check(inside in d, f'picked from the list it shows through the wall: {sorted(d)}')
    ed.shot('2_game_picked')
    ed.call(cmd='select', ids=[])
    ed.key('Escape', frames=4)

    cam([MID[0] + 160, MID[1] - 100, base + 90], [5, 150])
    d = drawn()
    check(inside in d, f'from inside the room the lamp there is drawn: {sorted(d)}')
    if inside in d:
        click(d[inside][:2])
        check(picked(inside), 'and a click on its icon picks it')
    ed.shot('3_game_inside')
    ed.call(cmd='select', ids=[])
    ed.key('Escape', frames=4)

    light(False)
    cam(*out_cam)
    d = drawn()
    check(inside in d and outside in d, f'«Ровный свет»: the hidden lamp is drawn (faint) as before: {sorted(d)}')
    ed.shot('4_even_outside')
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for f in os.listdir(f'{W}/maps'):
        if f.startswith(tag):
            p = f'{W}/maps/{f}'
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
sys.exit(1 if FAILS else 0)
