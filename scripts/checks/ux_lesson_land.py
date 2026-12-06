"""«Обучение» → «Земля: вся земля, холмы, краска, вода и дороги» by real input, part by part, each result read
back from the map:
1 «Вся земля» — a click on the ground picks all of it; «Удалить землю…» asks first, «Удалить землю» takes it off
  the map (a ray down meets no ground); the command search lays it again («Положить землю», the ray meets it);
  a click and «Трава» puts one new material on the whole ground; the step about «Новый рельеф» is read;
2 «Холм, яма и склон» — the hill rises ≥ 72, the pit sinks ≥ 48, the slope smoothed;
3 «Краска» — the slope painted;
4 «Вода, река и растения» — a pond over the pit, a river by points with water over a dug bed («Назад»/«Показать»), trees by the hill;
  the steps for tools this build does not have are left out;
5 «Дорога и площадка» — a road through the three points, only its shoulder takes its own material, the ground
  inside the area round the hill is level.

usage: ux_lesson_land.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('land')
e = L.e
L.start()


def gsel(**kw):
    return e.call(cmd='ground_sel', **kw) or {}


def has_ground(x, y):
    h = e.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
    return bool(h.get('hit'))


def ground_tool(label):
    if not L.rects().get(f'tool:{label}'):
        if not L.rects().get('group:more:ground'):
            L.click('group:ground', frames=6)
        if not L.rects().get(f'tool:{label}'):
            L.click('group:more:ground', frames=6)
    L.click(f'tool:{label}')


# ---------------------------------------------------------------- 1 the whole ground
L.part(0, 1, 5, 'Вся земля')
Z = L.ground(0, 0)
e.check(has_ground(0, 0) and has_ground(1500, -1500), 'the lesson map has ground')
L.aim([0, -1700, Z + 1500], [45, 90])
e.shot('land_part1')
L.tap_w([300, -300, Z])
L.done(0, 'the whole ground picked')
g = gsel(op='info')
e.check(g.get('count', 0) >= 1 and g.get('all'), f'all the ground is selected ({g.get("count")}, all {g.get("all")})')
L.click('ground:delete', frames=10)
L.done(1, '«Удалить землю…» asks first')
e.check(has_ground(0, 0), 'nothing is deleted before the answer')
e.shot('land_ask')
L.click('ground:ask:yes', frames=10)
L.done(2, 'the ground deleted')
e.check(not has_ground(0, 0) and not has_ground(1500, -1500), 'a ray down meets no ground after «Удалить землю»')
e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=10)
e.settle(10)
e.inp({'text': 'положить землю'}, frames=10)
e.settle(10)
e.inp({'key': 'Enter'}, frames=10)
L.done(3, 'the command search opens «Положить землю»')
e.shot('land_lay')
L.click('ground:lay:dirt', frames=6)
L.click('ground:lay:yes', frames=10)
L.done(4, 'the ground laid again')
e.check(has_ground(0, 0) and has_ground(1500, -1500), 'a ray down meets ground again over the map')
Z = L.ground(0, 0)
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.tap_w([300, -300, Z])
e.check(L.wait_mark('ground:look:grass', tries=20) is not None, 'a click on the laid ground opens its card')
laid = str(gsel(op='info').get('base') or '').lower()
e.check('blenddirtdirt' in laid, f'«Земля» laid bare earth over the whole map ({laid})')
L.click('ground:look:grass', frames=10)
L.done(5, 'grass on the whole ground')
g = gsel(op='info')
e.check('blenddirtgrass' in str(g.get('base')).lower() and g.get('all'), f'the whole ground is grass now ({laid} -> {g.get("base")}, all {g.get("all")})')
e.shot('land_grass')
e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the step about more ground has «Понятно»')
for m in ('ground:addland', 'ground:sky'):
    e.check(L.wait_mark(m, tries=10) is not None, f'«{m}» the step points at is on screen')
e.shot('land_more_ground')
L.click('lesson:ack', frames=10)
L.done(6, '«Понятно»')

# ---------------------------------------------------------------- 2 hill, pit, slope
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(7, 2, 5, 'Холм, яма и склон')
Z = L.ground(0, 0)
L.aim([0, -1700, Z + 1500], [45, 90])
L.click('group:ground')
L.click('tool:Лепить')
L.done(7, '«Лепить» in hand')
L.click('terrain:brush:raise', frames=4)
hill = [[100, 250, Z], [300, 250, Z]] * 3 + [[200, 250, Z]]
for _ in range(3):
    if (L.lesson().get('step') or 0) > 8:
        break
    L.stroke(hill, hold=400)
g_hill = L.ground(200, 250)
e.check(g_hill - Z >= 72, f'the hill rose ({g_hill - Z:.0f} units)')
L.done(8, 'a hill')
L.click('terrain:brush:lower', frames=4)
pit = [[-500, -100, Z], [-300, -100, Z]] * 3 + [[-400, -100, Z]]
for _ in range(3):
    if (L.lesson().get('step') or 0) > 9:
        break
    L.stroke(pit, hold=400)
g_pit = L.ground(-400, -100)
e.check(Z - g_pit >= 48, f'the pit sank ({Z - g_pit:.0f} units)')
L.done(9, 'a pit')
L.click('terrain:brush:smooth', frames=4)
L.stroke([[0, 100, Z], [200, 400, Z], [400, 250, Z]])
L.done(10, 'the slope smoothed')
e.shot('land_hill_pit')

# ---------------------------------------------------------------- 3 paint
e.inp({'key': 'Escape'}, frames=4)
L.part(11, 3, 5, 'Краска')
L.aim([0, -1700, Z + 1500], [45, 90])
if not L.rects().get('tool:Красить'):
    L.click('group:ground', frames=6)
L.click('tool:Красить', frames=6)
for sw in ('paint:swatch:0', 'paint:swatch:1'):
    L.click(sw, frames=4)
    for _ in range(3):
        L.stroke([[0, 200, Z], [300, 350, Z], [100, 450, Z]], hold=300)
    if L.lesson().get('step') != 11:
        break
L.done(11, 'the slope painted')
e.shot('land_paint')

# ---------------------------------------------------------------- 4 water, river, trees
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.part(12, 4, 5, 'Вода, река и растения')
L.aim([0, -1700, Z + 1500], [45, 90])
if not L.rects().get('tool:Вода'):
    L.click('group:ground', frames=6)
L.click('tool:Вода', frames=6)
L.drag_w([-650, -300, Z], [-150, 100, Z])
L.done(12, 'a pond over the pit')
w = ((e.call(cmd='shape', op='probe', at=[[-400, -100]]) or {}).get('at') or [{}])[0]
e.check(w.get('water') is not None and w.get('ground') is not None and w['water'] > w['ground'] + 8, f'water stands in the pit ({w})')
e.check(L.lesson().get('step') == 15, f'the steps for «Река» and «Область» of other builds are left out ({L.lesson().get("step")})')
e.shot('land_pond')


def shape_info():
    return e.call(cmd='shape', op='info') or {}


def probe(pts):
    return (e.call(cmd='shape', op='probe', at=[list(p) for p in pts]) or {}).get('at') or []


def taps(pts):
    L.fit([[x, y, L.ground(x, y)] for x, y in pts])
    for x, y in pts:
        p = L.px([x, y, L.ground(x, y)])
        L.free(p)
        e.inp({'move': [p[0] + 4, p[1] + 3]}, {'wait': 2}, {'move': p}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 500}, frames=3)
    e.inp({'key': 'Enter'}, frames=10)


e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([-700, -250, Z + 1000], [50, 90])
ground_tool('Река по точкам')
taps([(-1000, 500), (-700, 700), (-400, 900)])
L.done(15, 'a river')


def river_ok():
    lv = (shape_info().get('report') or {}).get('level')
    along = probe([(-850, 600), (-700, 700), (-550, 800)])
    return all(a.get('water') is not None and lv is not None and a.get('ground') < lv for a in along)


e.check(river_ok(), f'water over a dug bed along the river ({probe([(-850, 600), (-700, 700), (-550, 800)])})')
e.shot('land_river')
L.back_show(15, 'Река', test=river_ok, what='the river')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, -1700, Z + 1500], [45, 90])
L.click('group:things')
L.click('tool:Растения')
e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'tree'}, frames=20)
e.settle(20)
if L.wait_mark('model:0', tries=6):
    m, v = L.rects().get('model:0'), L.rects().get('cat:view')
    # on a short window (a large interface) the row of tiles is cut by the bottom of the panel: a person sees the
    # top of the pictures and presses there
    seen = (min(m[3], v[3]) - max(m[1], v[1])) / (m[3] - m[1]) if m and v else 0
    e.check(seen >= 0.4, f'the first tree of the catalogue is in sight under the plants card ({m} in {v})')
    if m and v:
        e.inp({'move': [(m[0] + m[2]) / 2, (max(m[1], v[1]) + min(m[3], v[3])) / 2]}, {'wait': 2}, {'click': 'left'}, frames=8)
    else:
        L.click('model:0')
else:
    L.notes.append('the catalogue has no stock tree: the trees step cannot be done on a new map')
n0 = len(L.things(near=(500, -200), r=400))
L.stroke([[300, -300, Z], [500, -100, Z], [700, -300, Z]], per=10)
L.done(16, 'trees along the arrow')
e.check(len(L.things(near=(500, -200), r=400)) > n0, 'new things stand where the brush went')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('land_trees')

# ---------------------------------------------------------------- 5 road and level area
L.part(17, 5, 5, 'Дорога и площадка')
Z = L.ground(0, 0)
INNER = [(128, 178), (200, 250), (272, 322), (128, 322), (272, 178)]


def level():
    gs = [a.get('ground') for a in probe(INNER)]
    return None not in gs and len(gs) == len(INNER) and max(gs) - min(gs) < 3


e.check(not level(), f'the hill of part 2 is still there ({[a.get("ground") for a in probe(INNER)]})')
ground_tool('Дорога')
L.click('shape:edge:2', frames=6)
L.done(17, '«Дорога» in hand, «обочина» chosen')
# at a large interface the road's card takes most of the view and the lesson has stepped back to fit the three
# points beside it: they are clicked in that view, as a person would
if not L.rects().get('lesson:ghost_at'):
    L.aim([-64, -1450, Z + 800], [42, 90])
taps([(-480, -670), (-96, -606), (256, -734)])
L.done(18, 'a road through the three points')
sel = shape_info().get('sel') or {}
e.check(sel.get('what') == 'road' and len(sel.get('pts') or []) == 3, f'the road is made of the three points ({sel.get("what")}, {len(sel.get("pts") or [])})')
mats0 = set((shape_info().get('report') or {}).get('mats') or [])
L.reach('road:edge_mat:0', area='card:view')
L.click('road:edge_mat:0', frames=10)
L.done(19, 'the shoulder has its own material')
sel = shape_info().get('sel') or {}
mats1 = set((shape_info().get('report') or {}).get('mats') or [])
e.check('edge' in (sel.get('mats') or {}) and 'road' not in (sel.get('mats') or {}), f'only the shoulder got an own material ({sel.get("mats")})')
e.check(len(mats1 - mats0) == 1 and len(mats0 - mats1) == 1, f'one material swapped for another on the map ({mats0} -> {mats1})')
e.shot('land_road')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([200, -500, Z + 900], [50, 90])
ground_tool('Площадка')
taps([(64, 114), (336, 114), (336, 386), (64, 386)])
L.done(20, 'a level area on the hill')
e.check(level(), f'the ground inside the area is level ({[a.get("ground") for a in probe(INNER)]})')
e.shot('land_flat')

L.end_card(nxt='objects', guide=['tool.terrain', 'ground.road_points'])
sys.exit(L.finish())
