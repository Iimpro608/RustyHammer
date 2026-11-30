"""«Обучение» → «Мини-замок» end to end through input; every step must count itself, then a draft build.
usage: ux_lesson_castle.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('castle')
e = L.e
# a small map's sky shell is about 1500 high: the view stays under it
L.start([0, -1700, 1100], [40, 90])


def ground_z(x, y):
    h = e.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
    p = h.get('point')
    return p[2] if isinstance(p, list) and len(p) == 3 else 0.0


L.click('group:ground')
L.click('tool:Лепить')
L.done(0, '«Лепить» in hand')
L.click('terrain:brush:raise', frames=4)
for _ in range(1):
    L.stroke([[-450, -450, 0], [450, -450, 0], [450, 450, 0], [-450, 450, 0], [-450, -450, 0], [0, 0, 0]])
L.done(1, 'a hill')
z = ground_z(0, 0)
print('  hill top', z)
# a tall hill hides everything from the start view: look at it from above its top
e.call(cmd='camera', pos=[0, -1700, min(z + 1100, 1350)], ang=[40, 90])
e.settle(10)
L.cam = e.call(cmd='camera')
L.click('terrain:brush:plateau', frames=4)
L.stroke([[0, 0, z], [300, 0, z], [300, 300, z], [-300, 300, z], [-300, -300, z], [300, -300, z]])
L.done(2, 'a plateau')
e.shot('lesson_plateau')
L.click('terrain:brush:stamp', frames=4)
L.click('terrain:stamp:ditch', frames=4)
L.tap(L.px([0, -850, ground_z(0, -850)]))
L.tap(L.px([850, 0, ground_z(850, 0)]))
L.done(3, 'two ditches')
L.click('tool:Вода', frames=6)
# the «Вода» tool arms the drawing itself: a drag on the ground makes the water
L.drag(L.px([-300, -950, ground_z(-300, -950)]), L.px([300, -750, ground_z(300, -750)]))
L.done(4, 'the moat filled')
e.shot('lesson_moat')
L.click('tool:Лепить', frames=6)
L.click('terrain:brush:ramp', frames=4)
L.tap(L.px([-700, -650, ground_z(-700, -650)]))
zt = ground_z(-380, -380)
L.tap(L.px([-380, -380, zt]))
L.done(5, 'a ramp up')
e.shot('lesson_ramp')
z = ground_z(0, 0)
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('group:build')
L.click('tool:Стена')
for q in ([-240, -240], [240, -240], [240, 240], [-240, 240], [-240, -240]):
    L.tap(L.px([q[0], q[1], ground_z(q[0], q[1])]))
e.inp({'key': 'Escape'}, frames=6)
L.done(6, 'four walls')
e.shot('lesson_walls')
if not L.rects().get('tool:Проём'):
    L.click('group:build')
L.click('tool:Проём')
L.click('build:op:gate', frames=4)
L.tap(L.px([0, -240, ground_z(0, -260) + 60]))
L.done(7, 'a gate')
if not L.rects().get('tool:Блок'):
    if not L.rects().get('group:more:build'):
        L.click('group:build')
    L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.click('block:shape:cylinder', frames=4)
L.drag(L.px([-300, -300, ground_z(-240, -240)]), L.px([-180, -180, ground_z(-240, -240)]))
L.drag(L.px([180, -300, ground_z(240, -240)]), L.px([300, -180, ground_z(240, -240)]))
L.done(8, 'two towers')
e.shot('lesson_towers')
L.save_and_build(9)
sys.exit(L.finish())
