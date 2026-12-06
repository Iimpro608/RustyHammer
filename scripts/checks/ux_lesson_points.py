"""«Обучение» → «Блок по точкам и отверстие» by real input: «Блок» from behind «…», «По точкам» on its card and a
click at each of the four corners the step rings, Enter; then «Отверстие», «Насквозь», a drag from the middle of
the ring on the wall the lesson put down and «Вырезать отверстие». Asserts the result: a new block whose corners
are the clicked ones (a ray down hits it inside the outline and misses it outside), a ray through the ring passes
the wall; «Назад» on the outline step takes the block away and «Показать» lays it again.

usage: ux_lesson_points.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('points')
e = L.e
L.start()
Z = L.ground(0, 0)
CORNERS = [(-192, -320), (128, -352), (224, -96), (-96, -64)]


def block_at(x, y):
    """A ray from high above at (x, y) stops on a block top well above the ground."""
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 2000], 'dir': [0, 0, -1]}) or {}
    return bool(h.get('hit')) and h['point'][2] > Z + 8


def wall_open():
    # from between the new block and the wall, past the player start at the middle
    h = e.call(cmd='raycast', **{'from': [0, 40, Z + 80], 'dir': [0, 1, 0]}) or {}
    return not h.get('hit') or h['point'][1] > 200


L.aim([0, -900, Z + 700], [40, 90])
if not L.rects().get('tool:Блок'):
    if not L.rects().get('group:more:build'):
        L.click('group:build', frames=6)
    # «Полный» shows the whole group: the «…» row is there only in «Простой»
    if not L.wait_mark('tool:Блок', tries=10):
        L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.done(0, '«Блок» in hand')
L.click('block:shape:outline', frames=6)
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the outline step rings the four corners')
e.shot('points_ghost')
for c in CORNERS:
    p = L.px([c[0], c[1], Z])
    e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 2}, {'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 300}, frames=4)
e.inp({'key': 'Enter'}, frames=10)
L.done(1, 'a block by the four corners')
inside = block_at(16, -200)
e.check(inside, 'a ray down inside the outline lands on the new block')
e.check(not block_at(-180, -90), 'outside the outline (by the slanted side) there is no block')
e.shot('points_block')
L.back_show(1, 'Новый блок: по точкам', test=lambda: block_at(16, -200), what='the outline block')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
if not L.rects().get('tool:Отверстие'):
    if not L.rects().get('group:more:build'):
        L.click('group:build', frames=6)
    # «Полный» shows the whole group: the «…» row is there only in «Простой»
    if not L.wait_mark('tool:Отверстие', tries=10):
        L.click('group:more:build', frames=6)
L.click('tool:Отверстие')
L.done(2, '«Отверстие» in hand')
# from between the new block and the wall: the block would hide the ring from further back
L.aim([0, 0, Z + 140], [20, 90])
L.click('hole:through', frames=6)
a, b = L.px([0, 160, Z + 80]), L.px([40, 160, Z + 80])
e.inp({'move': [a[0] + 5, a[1] + 3]}, {'wait': 3}, {'move': a}, {'sleep': 300}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=10)
L.done(3, 'the hole drawn on the wall')
e.check(not wall_open(), 'nothing is cut before «Вырезать отверстие»')
L.click('hole:go', frames=10)
L.done(4, 'the hole cut')
e.check(wall_open(), f'a ray through the ring passes the wall ({e.call(cmd="raycast", **{"from": [0, 40, Z + 80], "dir": [0, 1, 0]})}, Z {Z})')
e.shot('points_hole')
L.end_card(nxt='figures', guide=['tool.block', 'tool.hole'])
sys.exit(L.finish())
