"""«Обучение» → «Мини-замок» end to end through input; every step must count itself, then a draft build.
usage: ux_lesson_castle.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('castle')
e = L.e
L.start([0, -2300, 1900], [45, 90])


def ground_z(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, 6000], 'dir': [0, 0, -1]}) or {}
    p = h.get('point')
    return p[2] if isinstance(p, list) and len(p) == 3 else 0.0


L.click('group:ground')
L.click('tool:Лепить')
L.done(0, '«Лепить» in hand')
L.click('terrain:brush:raise', frames=4)
for _ in range(4):
    L.stroke([[-450, -450, 0], [450, -450, 0], [450, 450, 0], [-450, 450, 0], [-450, -450, 0], [0, 0, 0]])
L.done(1, 'a hill')
z = ground_z(0, 0)
print('  hill top', z)
L.click('terrain:brush:plateau', frames=4)
L.stroke([[0, 0, z], [300, 0, z], [300, 300, z], [-300, 300, z], [-300, -300, z], [300, -300, z]])
L.done(2, 'a plateau')
e.shot('lesson_plateau')
L.click('terrain:brush:stamp', frames=4)
L.click('terrain:stamp:ditch', frames=4)
L.tap(L.px([0, -850, 0]))
L.tap(L.px([850, 0, 0]))
L.done(3, 'two ditches')
L.click('tool:Вода', frames=6)
L.drag(L.px([-300, -950, 0]), L.px([300, -750, 0]))
if L.wait_mark('water:create', tries=4):
    L.click('water:create', frames=10)
L.done(4, 'the moat filled')
e.shot('lesson_moat')
L.click('tool:Лепить', frames=6)
L.click('terrain:brush:ramp', frames=4)
L.tap(L.px([-700, -650, 0]))
zt = ground_z(-380, -380)
L.tap(L.px([-380, -380, zt]))
L.done(5, 'a ramp up')
e.shot('lesson_ramp')
z = ground_z(0, 0)
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.inp({'key': '2'}, frames=4)
L.click('tool:Стена')
for q in ([-300, -300], [300, -300], [300, 300], [-300, 300], [-300, -300]):
    L.tap(L.px([q[0], q[1], z]))
e.inp({'key': 'Escape'}, frames=6)
L.done(6, 'four walls')
e.shot('lesson_walls')
L.click('tool:Проём')
L.click('build:op:gate', frames=4)
L.tap(L.px([0, -300, z + 60]))
L.done(7, 'a gate')
if not L.rects().get('tool:Блок'):
    L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.click('block:shape:cylinder', frames=4)
L.drag(L.px([-380, -380, z]), L.px([-230, -230, z]))
L.drag(L.px([230, -380, z]), L.px([380, -230, z]))
L.done(8, 'two towers')
e.shot('lesson_towers')
L.save_and_build(9)
sys.exit(L.finish())
