"""«Обучение» → «Блоки руками и резка» by real input: a block dragged on the ground, «Резать» across it, «Проём…»
on one piece and a frame dragged on its side, then a wedge. Asserts the result: two pieces after the cut, a hole
in the piece, a wedge on the ground. The step about the points tool from another build is left out when that
tool is not in this one, and the card's count says so.

usage: ux_lesson_blocks.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def undo_labels(e):
    return [g.get('label') for g in (e.call(cmd='history') or {}).get('undo', [])]


def take(L, name):
    if not L.rects().get(name):
        if not L.rects().get('group:more:build'):
            L.click('group:build', frames=6)
        # «Полный» shows the whole group: the «…» row is there only in «Простой»
        if not L.wait_mark(name, tries=10):
            L.click('group:more:build', frames=6)
    L.click(name)


L = Lesson('blocks')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -700, Z + 900], [55, 90])

L.click('group:build')
L.done(0, '«Строить» open')
take(L, 'tool:Блок')
L.done(1, '«Блок» in hand')
L.drag(L.px([-256, -32, Z]), L.px([256, 32, Z]))
L.done(2, 'a block')
info = e.call(cmd='brush', op='info') or {}
b = info.get('bounds')
# bounds come as [min, max] or {'min', 'max'}
hi = b[1] if isinstance(b, list) and len(b) == 2 else (b or {}).get('max') if isinstance(b, dict) else None
top = (hi or [0, 0, Z + 128])[2]
print('  block bounds', b)
e.shot('blocks_block')

take(L, 'tool:Резать')
L.done(3, '«Резать» in hand')
# the block is still selected; a line across its top, through x = 64, then Enter keeps both parts
lo = b[0] if isinstance(b, list) and len(b) == 2 else (b or {}).get('min') if isinstance(b, dict) else None
y0, y1 = ((lo or [0, -64])[1] + 16, (hi or [0, 64])[1] - 16)
a, c = L.px([64, y0, top]), L.px([64, y1, top])
L.drag(a, c, frames=14)
e.inp({'key': 'Enter'}, frames=8)
L.done(4, 'the block cut in two')
e.check(undo_labels(e).count('Разрезать блок') == 1, 'one step «Разрезать блок» in the history')
e.shot('blocks_cut')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.tap(L.px([-120, 0, top]))
e.settle(10)
if L.wait_mark('brush:cut', tries=10):
    L.click('brush:cut', frames=8)
else:
    L.click('bar:cut', frames=8)
L.done(5, '«Проём…» open on the piece')
# look at the piece's long side and drag a frame on it
L.aim([-120, -600, Z + 90], [5, 90])
L.drag(L.px([-200, -32, Z + 40]), L.px([-80, -32, Z + 140]), frames=16)
# the frame let go waits on the wall: «Вырезать» beside it cuts it
L.click('cut:bar:go', frames=10)
L.done(6, 'a hole through the piece')
e.check('Проём' in undo_labels(e), 'one step «Проём» in the history')
e.shot('blocks_hole')
ls = L.lesson()
e.check(ls.get('step') != 7, f'the points-tool step is left out in this build ({ls})')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, -700, Z + 900], [55, 90])
take(L, 'tool:Блок')
L.click('block:shape:wedge', frames=6)
# the near left corner of the box sits under the lesson card at 1.25: the other diagonal, both ends in sight
L.drag(L.px([-128, -128, Z]), L.px([128, -384, Z]))
# steps 9 and 10 wait for «Вырезать форму…» and the selection frame from other builds
L.done(10, 'a wedge')
e.check('Новый блок: клин' in undo_labels(e), 'a step «Новый блок: клин» in the history')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
e.shot('blocks_done')
L.end_card(nxt='opening', guide=['tool.block', 'tool.clip'])
sys.exit(L.finish())
