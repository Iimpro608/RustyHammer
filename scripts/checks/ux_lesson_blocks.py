"""«Обучение» → «Блоки с нуля» end to end through input; every step must count itself, then a draft build.
usage: ux_lesson_blocks.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('blocks')
e = L.e
L.start([0, -1300, 1100], [45, 90])
L.click('group:build')
L.done(0, '«Строить» open')
if not L.rects().get('tool:Блок'):
    L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.done(1, '«Блок» in hand')
L.drag(L.px([-256, -192, 0]), L.px([256, 192, 0]))
L.done(2, 'a big block')
e.shot('lesson_block')
L.click('brush:hollow', frames=10)
L.done(3, 'hollow')
e.shot('lesson_hollow')
if not L.rects().get('block:shape:wedge'):
    if not L.rects().get('tool:Блок'):
        L.click('group:more:build', frames=6)
    L.click('tool:Блок')
L.click('block:shape:wedge', frames=4)
L.drag(L.px([-128, -448, 0]), L.px([128, -224, 0]))
L.done(4, 'a wedge')
L.click('block:shape:cylinder', frames=4)
L.drag(L.px([288, 224, 0]), L.px([400, 336, 0]))
L.done(5, 'a cylinder')
e.shot('lesson_shapes')
L.save_and_build(6)
sys.exit(L.finish())
