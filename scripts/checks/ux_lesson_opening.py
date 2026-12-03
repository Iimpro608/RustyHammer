"""«Обучение» → «Дверь, окно и люк в любом блоке» by real input on the plain blocks the lesson puts on its map:
«Строить» → «Проём», «Дверь» and a click on the upright block, «Окно» and a click beside it, then «Дверь» and a
click on top of the flat slab. Asserts the result by rays through the map: a ray through the door and the window
passes the block, a ray down through the hatch reaches the ground under the slab; each step draws its ring.
«Назад» on the window step takes the window back (the ray hits the block again), «Показать» cuts it again.

usage: ux_lesson_opening.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('opening')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([96, -640, Z + 260], [18, 90])


def through(x, z):
    """A level ray from in front of the upright block at height z: no block in its way up to the far side."""
    h = e.call(cmd='raycast', **{'from': [x, -300, Z + z], 'dir': [0, 1, 0]}) or {}
    return not h.get('hit') or h['point'][1] > 20


def down_through(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 300], 'dir': [0, 0, -1]}) or {}
    return h.get('hit') and h['point'][2] < Z + 20


e.check(not through(-96, 56) and not through(96, 72) and not down_through(360, -120), 'the blocks stand whole before the lesson')
if not L.rects().get('tool:Проём'):
    L.click('group:build', frames=6)
L.click('tool:Проём')
L.done(0, '«Проём» in hand')

L.click('build:op:door', frames=6)
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the door step rings the place on the block')
e.shot('opening_door_ghost')
p = L.px([-96, -16, Z + 56])
e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)
e.settle(10)
print('probes round the ring (all, in the block, open):', L.lesson().get('probes'))
L.done(1, 'a door through the block')
e.check(through(-96, 56), 'a ray through the door passes the block')
e.check(L.labels('Дверь в блоке') == 1, 'one «Дверь в блоке» in the history')

L.click('build:op:window', frames=6)
p = L.px([96, -16, Z + 72])
e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)
L.done(2, 'a window through the block')
e.check(through(96, 72), 'a ray through the window passes the block')
e.check(not through(96, 20), 'under the window the block is still whole: it stands at sill height')
e.shot('opening_window')
L.back_show(2, 'Окно в блоке', test=lambda: through(96, 72), what='the window')

L.click('build:op:door', frames=6)
p = L.px([360, -120, Z + 24])
e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)
L.done(3, 'a hatch through the slab')
e.check(down_through(360, -120), 'a ray down through the hatch reaches the ground under the slab')
e.shot('opening_done')
L.end_card(nxt='shapes', guide=['build.opening'])
sys.exit(L.finish())
