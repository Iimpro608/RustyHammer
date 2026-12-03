"""«Обучение» → «Дорога, ровная площадка и река» by real input: «Земля» → «Дорога», «Обочина» on the panel and
three clicks on the ringed points, Enter; «Бетон» in the «Обочина» row of the road card; «Площадка» with four clicks round the hill the lesson raised, Enter; «Река по точкам»
with three clicks, Enter. Asserts the result: a road through the three points with its own shoulder material and
the surface left as it was, the ground inside the area level, water in a dug bed along the river; «Назад» on the
area takes it back (the hill is there again) and «Показать» levels it again.

usage: ux_lesson_road.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('road')
e = L.e
L.start()
Z = L.ground(0, 0)


def info():
    return e.call(cmd='shape', op='info') or {}


def probe(pts):
    return (e.call(cmd='shape', op='probe', at=[list(p) for p in pts]) or {}).get('at') or []


def taps(pts):
    for x, y in pts:
        p = L.px([x, y, L.ground(x, y)])
        e.inp({'move': [p[0] + 4, p[1] + 3]}, {'wait': 2}, {'move': p}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 500}, frames=3)
    e.inp({'key': 'Enter'}, frames=10)


AREA = [(256, 64), (512, 64), (512, 320), (256, 320)]
INNER = [(320, 128), (384, 192), (448, 256), (320, 256), (448, 128)]


def ground_tool(label):
    if not L.rects().get(f'tool:{label}'):
        if not L.rects().get('group:more:ground'):
            L.click('group:ground', frames=6)
        if not L.rects().get(f'tool:{label}'):
            L.click('group:more:ground', frames=6)
    L.click(f'tool:{label}')


def level():
    gs = [a.get('ground') for a in probe(INNER)]
    return None not in gs and len(gs) == len(INNER) and max(gs) - min(gs) < 3


e.check(not level(), f'the hill the lesson raised is there ({[a.get("ground") for a in probe(INNER)]})')
ground_tool('Дорога')
L.click('shape:edge:2', frames=6)
L.done(0, '«Дорога» in hand, «обочина» chosen')

L.aim([-64, -1100, Z + 800], [42, 90])
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the road step draws its way and points')
e.shot('road_ghost')
taps([(-480, -320), (-96, -256), (256, -384)])
L.done(1, 'a road through the three points')
sel = info().get('sel') or {}
e.check(sel.get('what') == 'road' and len(sel.get('pts') or []) == 3, f'the road is made of the three points ({sel.get("what")}, {len(sel.get("pts") or [])})')
mats0 = set((info().get('report') or {}).get('mats') or [])
e.shot('road_made')

e.reach('road:edge_mat:0', area='card:view')
L.click('road:edge_mat:0', frames=10)
L.done(2, 'the shoulder has its own material')
sel = info().get('sel') or {}
mats1 = set((info().get('report') or {}).get('mats') or [])
e.check('edge' in (sel.get('mats') or {}) and 'road' not in (sel.get('mats') or {}), f'only the shoulder got an own material ({sel.get("mats")})')
e.check(len(mats1 - mats0) == 1 and len(mats0 - mats1) == 1, f'one material swapped for another on the map ({mats0} -> {mats1})')
e.shot('road_shoulder')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([384, -700, Z + 900], [50, 90])
ground_tool('Площадка')
taps(AREA)
L.done(3, 'a level area on the hill')
e.check(level(), f'the ground inside the area is level ({[a.get("ground") for a in probe(INNER)]})')
e.shot('road_flat')
L.back_show(3, 'Ровная площадка', test=level, what='the level area')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([-320, -500, Z + 900], [50, 90])
ground_tool('Река по точкам')
taps([(-576, 160), (-320, 256), (-96, 448)])
L.done(4, 'a river')
lv = (info().get('report') or {}).get('level')
along = probe([(-448, 208), (-320, 256), (-208, 352)])
e.check(all(a.get('water') is not None and lv is not None and a.get('ground') < lv for a in along), f'water over a dug bed along the river (level {lv}, {along})')
e.shot('road_river')
L.end_card(nxt='light', guide=['ground.road_points'])
sys.exit(L.finish())
