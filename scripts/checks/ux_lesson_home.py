"""«Обучение» → «Дом: стены, проёмы, крыша и лестницы» by real input, part by part, the result read back from the
house info:
1 «Стена и комната» — a wall and a room drawn on the ground;
2 «Дверь и окно» — a door and a window in the room's walls;
3 «Крыша, лестница и ограда» — the roof on the wall tops, a stair whose top step is at the door sill, a fence;
  everything stands on the ground;
4 «Окна в крыше, сарай и цвет стены» — on the ready house of the part: a roof window and a hatch at their rings
  («Назад»/«Показать» on the hatch), a shed without a plinth standing on the ground, only the outer side of one
  wall repainted;
5 «Приставная лестница и наклейка» — work mode «Блоки», a ladder up the platform, a decal on its side.

usage: ux_lesson_home.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('home')
e = L.e
L.start()


def parts():
    return (e.call(cmd='house', op='info') or {}).get('parts') or []


# ---------------------------------------------------------------- 1-3 the first house
L.part(0, 1, 5, 'Стена и комната')
Z = L.ground(-176, -160)
L.aim([-50, -1250, Z + 1250], [55, 90])
L.click('group:build')
L.done(0, '«Строить» open')
L.click('tool:Стена')
L.drag_w([-320, -520, Z], [320, -520, Z])
L.done(1, 'a wall')
e.inp({'key': 'Escape'}, frames=4)
L.click('tool:Комната')
L.drag_w([-320, -160, Z], [-32, 128, Z])
L.done(2, 'a room')
zs = [p['z'][0] for p in parts() if p.get('kind') == 'wall' and isinstance(p.get('z'), list) and p['z']]
if zs:
    Z = min(zs)
e.check(len([p for p in parts() if p.get('kind') == 'wall' and max(p['a'][0], p['b'][0]) < 500]) == 5, 'a wall and a room: five walls where the steps show')
e.shot('home_room')

L.part(3, 2, 5, 'Дверь и окно')
L.aim([-50, -1250, L.ground(-176, -160) + 1250], [55, 90])
L.click('tool:Проём')
L.click('build:op:door')
L.tap_w([-176, -160, Z + 60])
L.done(3, 'a door')
L.click('build:op:window')
L.tap_w([-80, -160, Z + 80])
L.done(4, 'a window')
e.shot('home_openings')

L.part(5, 3, 5, 'Крыша, лестница и ограда')
L.aim([-50, -1250, L.ground(-176, -160) + 1250], [55, 90])
L.click('tool:Крыша')
L.tap_w([-176, -16, Z + 140])
L.done(5, 'a roof')
L.take('tool:Лестница')
L.drag_w([-176, -300, Z], [-176, -175, Z])
end = time.time() + 6
while L.lesson().get('step') == 6 and time.time() < end:
    time.sleep(0.2)
if L.lesson().get('step') == 6:
    e.check(L.wait_mark('lesson:why', tries=10) is not None, 'a stair past the door: the card says why')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    L.click('lesson:show', frames=20)
    L.notes.append('the stair by hand did not reach the door sill: «Показать» used')
L.done(6, 'a stair to the door')
if not L.wait_mark('tool:Ограда', tries=5) and L.rects().get('group:more:build'):
    L.click('group:more:build', frames=6)
L.take('tool:Ограда')
L.drag_w([-420, -420, Z], [320, -420, Z])
L.done(7, 'a fence')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('home_first_house')

ps = parts()
walls = [p for p in ps if p.get('kind') == 'wall']
for p in ps:
    k = p.get('kind')
    if k in ('wall', 'fence', 'stair') and max(p['a'][0], p['b'][0]) < 500:
        a, b = p['a'], p['b']
        foot = p['bottom'] if k == 'wall' else p['z'][0]
        pts = [a] if k == 'stair' else [a, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], b]
        low = min(L.ground(*q) for q in pts)
        e.check(low - 128 <= foot <= low + 40, f'{k} {p.get("ent")} stands on the ground (foot {foot:.0f}, ground {low:.0f})')
    elif k == 'roof':
        e.check(any(abs(w['top'] - p['z']) < 2 for w in walls), f'roof {p.get("ent")} sits on wall tops')
mine = [w for w in walls if max(w['a'][0], w['b'][0]) < 500]
for kind in ('door', 'window'):
    c = sum(1 for w in mine for o in w.get('ops', []) if o.get('kind') == kind)
    e.check(c >= 1, f'a {kind} in the walls of the house drawn by hand ({c})')
e.check(any(p.get('kind') == 'fence' for p in ps) and any(p.get('kind') == 'stair' for p in ps), 'a stair and a fence are there')

# ---------------------------------------------------------------- 4 the ready house
OX, OY = 1000, 700
L.part(8, 4, 5, 'Окна в крыше, сарай и цвет стены')
e.shot('home_part4')
Z = L.ground(OX, OY)


def holes(kind):
    return [h for p in parts() if p.get('kind') == 'roof' for h in (p.get('holes') or []) if h.get('kind') == kind]


def roof_z(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 3000], 'dir': [0, 0, -1]}) or {}
    return h['point'][2] if h.get('hit') else Z


def click_roof(x, y):
    L.fit([[x, y, roof_z(x, y) + 1]])
    p = L.px([x, y, roof_z(x, y) + 1])
    L.free(p)
    e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)


def at(h, x, y):
    c = (h.get('placed') or {}).get('c')
    return c is not None and math.hypot(c[0] - x, c[1] - y) < 96


L.aim([OX + 400, OY - 950, Z + 850], [38, 90])
e.check(any(p.get('kind') == 'roof' and p.get('poly') and min(q[0] for q in p['poly']) > 500 for p in parts()), 'part 4 has its ready house with a roof')
if not L.rects().get('tool:Проём'):
    L.click('group:build', frames=6)
L.click('tool:Проём')
L.done(8, '«Проём» in hand')
L.click('build:op:roof_window', frames=6)
click_roof(OX - 72, OY - 48)
L.done(9, 'a window in the roof')
w = holes('window')
e.check(len(w) == 1 and at(w[0], OX - 72, OY - 48), f'one roof window at its ring ({[(h.get("placed") or {}).get("c") for h in w]})')
L.click('build:op:roof_hatch', frames=6)
click_roof(OX + 72, OY - 48)
L.done(10, 'a hatch in the roof')
hs = holes('hatch')
e.check(len(hs) == 1 and at(hs[0], OX + 72, OY - 48), f'one roof hatch at its ring ({[(h.get("placed") or {}).get("c") for h in hs]})')
L.back_show(10, 'Люк в крыше', test=lambda: len(holes('hatch')) == 1, what='the roof hatch')
found0 = [p for p in parts() if p.get('kind') == 'found']
L.click('tool:Комната', frames=6)
L.click('build:plinth', frames=6)
L.drag_w([OX + 288, OY - 96, L.ground(OX + 288, OY - 96)], [OX + 480, OY + 96, L.ground(OX + 480, OY + 96)])
L.done(11, 'a shed without a plinth')
shed = [p for p in parts() if p.get('kind') == 'wall' and min(p['a'][0], p['b'][0]) > OX + 250]
e.check(len(shed) >= 4, f'four walls of the shed ({len(shed)})')
e.check(len([p for p in parts() if p.get('kind') == 'found']) == len(found0), 'no new plinth under the shed')
e.check(all(abs(p.get('bottom', 0) - L.ground(p['a'][0], p['a'][1])) < 24 for p in shed), 'the shed walls stand on the ground')
e.shot('home_shed')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([OX, OY - 700, Z + 300], [12, 90])
mats0 = {str((p['a'], p['b'])): p.get('mats') for p in parts() if p.get('kind') == 'wall'}
L.fit([[OX - 96, OY - 136, Z + 72]])
p = L.px([OX - 96, OY - 136, Z + 72])
L.free(p)
e.inp({'move': p}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
L.click('ctx:Материал: стена снаружи…', frames=10)
L.done(12, 'the material window for the outer side')
e.settle(10)
rs = L.rects()
sr = rs.get('mat:search') or [0, 0, 0, 0]
# a tile of the window's grid (below its search, not a thumbnail of the card behind it), the top row: the
# list draws the row cut by its bottom edge too, and that tile's middle may lie below it
tiles = sorted((k for k in rs if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map') and not k.startswith(('mat:pack', 'mat:own', 'mat:paste'))
                and rs[k][1] > sr[3] and rs[k][0] >= sr[0] - 12), key=lambda k: (rs[k][1], rs[k][0]))
print(f'material tiles: {tiles[:3]} {[rs[k] for k in tiles[:1]]}', flush=True)
if tiles:
    L.click(tiles[0], frames=10)
L.done(13, 'one side repainted')
mats1 = {str((p['a'], p['b'])): p.get('mats') for p in parts() if p.get('kind') == 'wall'}
changed = [(k, mats0[k], mats1[k]) for k in mats0 if k in mats1 and mats0[k] != mats1[k]]
e.check(len(changed) == 1 and changed[0][1][1:] == changed[0][2][1:] and changed[0][1][0] != changed[0][2][0], f'one wall changed, only its outer side ({changed})')
e.shot('home_side')

# ---------------------------------------------------------------- 5 ladder and decal
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(14, 5, 5, 'Приставная лестница и наклейка')
PX, PY = -712, 700
Z = L.ground(PX, PY + 128)
L.aim([PX, PY - 520, Z + 120], [8, 90])
e.shot('home_part5')


def classes():
    return [(t.get('class') or t.get('classname') or '') for t in (e.call(cmd='list', limit=2000) or {}).get('entities', [])]


L.click('top:workmode', frames=8)
L.click('workmode:blocks', frames=10)
L.done(14, 'the work mode «Блоки»')
if not L.wait_mark('tool:Приставная', tries=5) and L.rects().get('group:more:build'):
    L.click('group:more:build', frames=6)
L.click('tool:Приставная')
L.done(15, '«Приставная» in hand')
L.drag_w([PX, PY - 2, Z + 8], [PX, PY - 2, Z + 150], frames=24)
L.done(16, 'a ladder up the platform')
e.check(any('ladder' in c for c in classes()), 'a ladder is on the map')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
if not L.wait_mark('tool:Наклейка', tries=5) and L.rects().get('group:more:build'):
    L.click('group:more:build', frames=6)
L.click('tool:Наклейка')
L.done(17, '«Наклейка» in hand')
e.settle(20)
tiles = [k for k in L.rects() if k.startswith('decal:mat:')]
e.check(bool(tiles), f'the list has pictures ({len(tiles)})')
if tiles:
    L.click(tiles[0], frames=8)
L.tap_w([PX + 80, PY - 2, Z + 90])
L.done(18, 'a decal on the platform side')
e.check(any(c in ('infodecal', 'info_overlay') for c in classes()), 'a decal is on the map')
e.shot('home_decal')
L.end_card(nxt='blockwork', guide=['build.wall', 'build.room', 'build.opening'])
sys.exit(L.finish())
