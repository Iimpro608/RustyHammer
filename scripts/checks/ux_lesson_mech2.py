"""«Обучение» → «По счёту, двустворчатая дверь и верёвка» by real input on the door, button, wide block and two
poles the lesson puts down: a click on the door, «После нескольких нажатий…» and a click on the button; a click
on the wide block and «Двустворчатая дверь»; «Игровые», «верёвка» typed into the search, its tile, then a click
on each pole top. Asserts the result: a counter that the button adds to and that opens the door at 3, two leaves
that open together, a rope hanging from pole top to pole top; «Назад» on the count takes the counter away and
«Показать» makes it again.

usage: ux_lesson_mech2.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('mech2')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -560, Z + 220], [12, 90])


def of(cls):
    return (e.call(cmd='list', **{'class': cls}) or {}).get('entities') or []


def kv(i):
    return dict((e.call(cmd='io', op='get', ent=i) or {}).get('kv') or [])


def counted():
    cs = of('math_counter')
    return len(cs) == 1 and str(kv(cs[0]['id']).get('max')) in ('3', '3.0')


L.tap(L.px([192, -8, Z + 48]))
L.done(0, 'the door picked')
L.click('mech:count:times', frames=10)
L.tap(L.px([96, -8, Z + 48]))
L.done(1, 'the door counts the presses')
e.check(counted(), f'one counter, opening at 3 ({[kv(c["id"]).get("max") for c in of("math_counter")]})')
e.shot('mech2_count')
L.back_show(1, 'По счёту', test=counted, what='the counter')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.tap(L.px([-160, -8, Z + 56]))
L.done(2, 'the wide block picked')
L.click('mech:make:double', frames=10)
L.done(3, 'a double door')
owners = [e.call(cmd='mech', op='owner', brush=b) or {} for b in (e.call(cmd='brush', op='info') or {}).get('ids') or []]
leaves = {o['id']: o for o in owners if o.get('id') and o.get('class') == 'func_door_rotating'}
names = {kv(i).get('targetname') for i in leaves}
e.check(len(leaves) == 2 and len(names) == 1 and None not in names, f'two leaves under one name ({len(leaves)}, {names})')
e.shot('mech2_double')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
if not L.rects().get('tool:Игровые'):
    L.click('group:things', frames=6)
    if not L.rects().get('tool:Игровые'):
        L.click('group:more:things', frames=6)
L.click('tool:Игровые')
L.click('thing:find', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'верёвка'}, frames=8)
L.click('thing:kind:rope', frames=8)
L.done(4, 'the rope in hand')
L.aim([96, -360, Z + 300], [18, 90])
for x in (-32, 224):
    L.tap(L.px([x, 208, Z + 160]))
    e.settle(6)
L.done(5, 'a rope between the poles')
ropes = (e.call(cmd='mech', op='ropes') or {}).get('ropes') or []
ends = ropes[0].get('points') if ropes else []
ok = bool(ends) and math.hypot(ends[0][0] + 32, ends[0][1] - 208) < 24 and math.hypot(ends[-1][0] - 224, ends[-1][1] - 208) < 24 and all(abs(p[2] - Z - 160) < 24 for p in (ends[0], ends[-1]))
e.check(ok, f'the rope runs from pole top to pole top ({ends})')
e.shot('mech2_rope')
L.end_card(nxt='areas')
sys.exit(L.finish())
