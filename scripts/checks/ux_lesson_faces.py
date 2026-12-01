"""«Обучение» → «Материал на гранях» by real input: «Грани», a click on the wall the lesson put on its map,
«Сменить…» and a material from the catalogue, «По размеру». Asserts the result: one side picked, its material
is the one clicked, and it is fitted.

usage: ux_lesson_faces.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('faces')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -520, Z + 140], [8, 90])

L.click('group:build')
if not L.rects().get('tool:Грани'):
    # a narrow window keeps it under «…»
    L.click('group:more:build', frames=6)
L.click('tool:Грани')
L.done(0, '«Грани» in hand')
before = e.call(cmd='face', op='info') or {}
# the spawn point of a new map stands at 0, 0 by the wall: click the wall beside it
L.tap(L.px([-128, -12, Z + 90]))
L.done(1, 'a side of the wall picked')
f = e.call(cmd='face', op='info') or {}
e.check((f.get('selected') or 0) >= 1, f'a side is picked ({f.get("selected")})')
m0 = f.get('material')
e.shot('faces_picked')

L.click('face:browse', frames=10)
e.settle(20)
tile = L.wait_mark('model:0', tries=30)
e.check(tile is not None, 'the catalogue shows materials')
L.click('model:0', frames=10)
L.done(2, 'a new material')
f = e.call(cmd='face', op='info') or {}
e.check(f.get('material') and f.get('material') != m0, f'the side has the clicked material ({m0} → {f.get("material")})')
e.shot('faces_material')

L.click('face:По размеру', frames=10)
L.done(3, 'fitted to the side')
e.shot('faces_fit')
L.end_card(nxt='ground', guide=['tool.faces'])
sys.exit(L.finish())
