"""«Обучение» → «Дом подробнее: окна в крыше, цоколь, крыльцо» by real input on the roofed room with a door the
lesson builds: «Проём» → «Окно в крыше» and a click on the ringed slope, «Люк» and a click right of it; «Комната»
with «Цоколь» unticked and a drag beside the house; «Лестница» dragged from the ground up to the door; a right
click on the outer side of a wall → «Материал: стена снаружи…» and a tile. Asserts the result: a window and a
hatch in the roof where the rings are, the house on its stone plinth and the shed without one, a stair whose top
step is at the sill, and only the outer side of that wall repainted; «Назад» on the hatch takes it back and
«Показать» cuts it again.

usage: ux_lesson_house2.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('house2')
e = L.e
L.start()
Z = L.ground(0, 0)


def parts():
    return (e.call(cmd='house', op='info') or {}).get('parts') or []


def holes(kind):
    return [h for p in parts() if p.get('kind') == 'roof' for h in (p.get('holes') or []) if h.get('kind') == kind]


def roof_z(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 3000], 'dir': [0, 0, -1]}) or {}
    return h['point'][2] if h.get('hit') else Z


def click_roof(x, y):
    p = L.px([x, y, roof_z(x, y) + 1])
    e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)


def at(h, x, y):
    c = (h.get('placed') or {}).get('c')
    return c is not None and math.hypot(c[0] - x, c[1] - y) < 96


L.aim([0, -700, Z + 600], [35, 90])
e.check(any(p.get('kind') == 'roof' for p in parts()) and any(p.get('kind') == 'found' for p in parts()), 'the lesson house has a roof and a stone plinth')
if not L.rects().get('tool:Проём'):
    L.click('group:build', frames=6)
L.click('tool:Проём')
L.done(0, '«Проём» in hand')
L.click('build:op:roof_window', frames=6)
click_roof(-72, -48)
L.done(1, 'a window in the roof')
w = holes('window')
e.check(len(w) == 1 and at(w[0], -72, -48), f'one roof window at its ring ({[(h.get("placed") or {}).get("c") for h in w]})')
L.click('build:op:roof_hatch', frames=6)
click_roof(72, -48)
L.done(2, 'a hatch in the roof')
hs = holes('hatch')
e.check(len(hs) == 1 and at(hs[0], 72, -48), f'one roof hatch at its ring ({[(h.get("placed") or {}).get("c") for h in hs]})')
e.shot('house2_roof')
L.back_show(2, 'Люк в крыше', test=lambda: len(holes('hatch')) == 1, what='the roof hatch')

found0 = [p for p in parts() if p.get('kind') == 'found']
L.click('tool:Комната', frames=6)
L.click('build:plinth', frames=6)
L.drag(L.px([288, -96, L.ground(288, -96)]), L.px([480, 96, L.ground(480, 96)]))
L.done(3, 'a shed without a plinth')
shed = [p for p in parts() if p.get('kind') == 'wall' and min(p['a'][0], p['b'][0]) > 250]
e.check(len(shed) >= 4, f'four walls of the shed ({len(shed)})')
e.check(len([p for p in parts() if p.get('kind') == 'found']) == len(found0), 'no new plinth under the shed')
e.check(all(abs(p.get('bottom', 0) - L.ground(p['a'][0], p['a'][1])) < 24 for p in shed), f'the shed walls stand on the ground ({[round(p.get("bottom", 0) - Z) for p in shed]})')
e.shot('house2_shed')

door = None
for p in parts():
    for o in (p.get('ops') or []):
        if p.get('kind') == 'wall' and o.get('kind') == 'door':
            a, b = p['a'], p['b']
            ln = math.hypot(b[0] - a[0], b[1] - a[1])
            door = ([a[0] + (b[0] - a[0]) * o['at'] / ln, a[1] + (b[1] - a[1]) * o['at'] / ln], p['base'] + o.get('z0', 0))
print('walls', [(p['a'], p['b'], p.get('ops')) for p in parts() if p.get('kind') == 'wall'], flush=True)
L.click('tool:Лестница', frames=6)
if door:
    (dx, dy), sill = door
    L.drag(L.px([dx, dy - 120, L.ground(dx, dy - 120)]), L.px([dx, dy - 8, sill]))
L.done(4, 'a stair up to the door')
st = [p for p in parts() if p.get('kind') == 'stair']
e.check(bool(st and door) and abs(st[-1]['z'][2] - door[1]) <= 16, f'the top step is at the sill ({st and st[-1]["z"]}, sill {door and door[1]})')
e.shot('house2_stair')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, -700, Z + 300], [12, 90])
mats0 = {str((p['a'], p['b'])): p.get('mats') for p in parts() if p.get('kind') == 'wall'}
p = L.px([-96, -136, Z + 72])
e.inp({'move': p}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
L.click('ctx:Материал: стена снаружи…', frames=10)
L.done(5, 'the material window for the outer side')
e.settle(10)
tiles = [k for k in L.rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map') and not k.startswith(('mat:pack', 'mat:own', 'mat:paste'))]
if tiles:
    L.click(tiles[0], frames=10)
L.done(6, 'one side repainted')
mats1 = {str((p['a'], p['b'])): p.get('mats') for p in parts() if p.get('kind') == 'wall'}
changed = [(k, mats0[k], mats1[k]) for k in mats0 if k in mats1 and mats0[k] != mats1[k]]
e.check(len(changed) == 1 and changed[0][1][1:] == changed[0][2][1:] and changed[0][1][0] != changed[0][2][0], f'one wall changed, only its outer side ({changed})')
e.shot('house2_side')
L.end_card(nxt='new', guide=['build.opening'])
sys.exit(L.finish())
