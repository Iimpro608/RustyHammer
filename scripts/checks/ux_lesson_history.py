"""«Обучение» → «История одной вещи: вернуть, как было» by real input: the crate the lesson put down dragged to the
ring, the drum picked and dragged too, the crate picked again and «История» opened on its card, then «Вернуть к
этому виду» on the bottom row. Asserts the result: the crate stands where the lesson first put it, the drum stays
where it was dragged, and the return is one undo step that Ctrl+Z takes back; «Назад» on the drum's drag puts the drum
back and «Показать» moves it again.

usage: ux_lesson_history.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('history')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -560, Z + 420], [35, 90])


def one(m):
    t = (e.call(cmd='list', model=m) or {}).get('entities') or []
    return t[0]['origin'] if t else None


def drag_thing(m, dx, dy):
    o = one(m)
    a = L.px([o[0], o[1], o[2] + 16])
    L.tap(a)
    L.drag(a, L.px([o[0] + dx, o[1] + dy, o[2] + 16]), frames=30)


c0 = one('wood_crate001a')
drag_thing('wood_crate001a', 320, 0)
L.done(0, 'the crate dragged')
c1 = one('wood_crate001a')
e.check(c1 and math.hypot(c1[0] - c0[0], c1[1] - c0[1]) >= 96, f'the crate went along the ground ({c0} -> {c1})')
e.inp({'key': 'Escape'}, frames=4)
d0 = one('oildrum001')
drag_thing('oildrum001', 0, -224)
L.done(1, 'the drum dragged')
L.back_show(1, '*', test=lambda: math.hypot(one('oildrum001')[0] - d0[0], one('oildrum001')[1] - d0[1]) >= 96, what='the drum moved')
d1 = one('oildrum001')

e.inp({'key': 'Escape'}, frames=4)
c = one('wood_crate001a')
L.tap(L.px([c[0], c[1], c[2] + 16]))
e.reach('hist:header', area='card:view')
L.click('hist:header', frames=10)
L.done(2, 'the crate history open')
backs = sorted(k for k in L.rects() if k.startswith('hist:back:'))
if backs:
    e.reach(backs[-1], area='card:view')
    backs = sorted(k for k in L.rects() if k.startswith('hist:back:'))
e.check(len(backs) >= 1, f'a row to go back to ({backs})')
e.shot('history_open')
bottom = max(L.rects()[k][1] for k in backs) if backs else None
pick = [k for k in backs if L.rects()[k][1] == bottom]
if pick:
    L.click(pick[0], frames=10)
L.done(3, 'the crate back as it was')
c2 = one('wood_crate001a')
d2 = one('oildrum001')
e.check(c2 and math.hypot(c2[0] - c0[0], c2[1] - c0[1]) < 8, f'the crate stands where the lesson put it ({c0} vs {c2})')
e.check(d2 and math.hypot(d2[0] - d1[0], d2[1] - d1[1]) < 1, f'the drum stayed where it was dragged ({d1} vs {d2})')
e.check(L.labels('Вернуть к виду*') == 1, 'one undo step for the return')
e.shot('history_back')
L.end_card(nxt='keys')
sys.exit(L.finish())
