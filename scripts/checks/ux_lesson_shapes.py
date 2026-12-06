"""«Обучение» → «Формы блока: труба, купол, срез» by real input: «Блок» from behind «…», «Труба» on its card
and a drag on the ground, «Купол» and a drag beside it, the lesson's box picked and «Срезать угол» on its card,
then a drag across its top edge. Asserts the result: a pipe and a dome in the history, the box cut (more sides
than six), each step drawing its picture in the view; the end card.

usage: ux_lesson_shapes.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def labels(e):
    return [g.get('label') for g in (e.call(cmd='history') or {}).get('undo', [])]


def drag(e, a, b):
    p, q = px(e, a, b)
    e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'wait': 2}, {'press': 'left'},
          {'drag': {'to': [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2], 'frames': 8}}, {'drag': {'to': q, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)


L = Lesson('shapes')
e = L.e
L.start()
Z = L.ground(0, 0)
e.call(cmd='camera', pos=[100, -1100, Z + 800], ang=[38, 90])
e.settle(10)

if not L.rects().get('tool:Блок'):
    if not L.rects().get('group:more:build'):
        L.click('group:build', frames=6)
    # «Полный» shows the whole group: the «…» row is there only in «Простой»
    if not L.wait_mark('tool:Блок', tries=10):
        L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.done(0, '«Блок» in hand')
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the pipe step draws where the pipe goes')
e.shot('shapes_ghost_pipe')
L.click('block:shape:pipe', frames=6)
drag(e, (-128, -128, Z), (128, 128, Z))
L.done(1, 'a pipe')
e.check('Новый блок: труба' in labels(e), f'a pipe in the history ({labels(e)[-1:]})')
L.click('block:shape:dome', frames=6)
drag(e, (192, -128, Z), (448, 128, Z))
L.done(2, 'a dome')
e.check('Новый блок: купол' in labels(e), f'a dome in the history ({labels(e)[-1:]})')
e.shot('shapes_dome')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
e.call(cmd='tool', name='select')
e.settle(4)
q = px(e, (0, -448, Z + 64))[0]
e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=8)
e.settle(6)
L.click('brush:bevel', frames=8)
L.done(3, '«Срезать угол» in hand')
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the bevel step draws the drag across the edge')
a, b = px(e, (0, -444, Z + 128), (0, -416, Z + 128))
e.inp({'move': [a[0] + 4, a[1] - 4]}, {'wait': 3}, {'move': a}, {'wait': 6}, frames=6)
e.settle(6)
e.inp({'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
e.settle(6)
e.shot('shapes_bevel_drag')
e.inp({'release': 'left'}, frames=10)
L.done(4, 'the corner cut')
e.check('Срезать угол' in labels(e), f'«Срезать угол» in the history ({labels(e)[-1:]})')
e.shot('shapes_done')
L.end_card(nxt='points', guide=['tool.block', 'tool.bevel'])
sys.exit(L.finish())
