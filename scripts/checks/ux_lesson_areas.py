"""«Обучение» → «Области сборки: собирать только часть» by real input: Alt+7 to «Оптимизация», «Области» (it turns
drawing on), then a drag on the ground round the left block and another round the right one. Asserts the result: two
areas, «Область 1» holding the left block and not the right, «Область 2» the other way round, each reaching under
the ground and over the blocks, one undo step each; «Назад» on the first takes it away and «Показать» draws it
again.

usage: ux_lesson_areas.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('areas')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -1100, Z + 1300], [52, 90])


def areas():
    return ((e.ui() or {}).get('cordon') or {}).get('list') or []


def holds(a, x):
    b = a['boxes'][0]
    return b['lo'][0] < x < b['hi'][0] and b['lo'][1] < 0 < b['hi'][1]


e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
if not L.rects().get('tool:Области'):
    L.click('group:opt', frames=6)
L.click('tool:Области')
L.done(0, '«Области» in hand')
e.check(((e.ui() or {}).get('cordon') or {}).get('edit'), 'the tool itself turns drawing areas on')
L.drag(L.px([-576, -160, L.ground(-576, -160)]), L.px([-256, 160, L.ground(-256, 160)]), frames=20)
L.done(1, 'an area round the left block')
a = areas()
e.check(len(a) == 1 and holds(a[0], -416) and not holds(a[0], 416), f'«{a and a[0]["name"]}» holds the left block only ({a and a[0]["boxes"]})')
if a:
    b = a[0]['boxes'][0]
    e.check(b['lo'][2] < Z and b['hi'][2] > Z + 128, f'the area reaches under the ground and over the block ({b["lo"][2]:.0f} .. {b["hi"][2]:.0f})')
e.shot('areas_one')
L.back_show(1, 'Новая область сборки*', test=lambda: len(areas()) == 1, what='the first area')
L.drag(L.px([256, -160, L.ground(256, -160)]), L.px([576, 160, L.ground(576, 160)]), frames=20)
L.done(2, 'an area round the right block')
a = areas()
e.check(len(a) == 2 and holds(a[1], 416) and not holds(a[1], -416), f'the second area holds the right block only ({[x["name"] for x in a]})')
e.check(L.labels('Новая область сборки*') == 2, 'one undo step per area')
e.shot('areas_two')
e.inp({'key': 'Escape'}, frames=4)
L.end_card(nxt='history', guide=['opt.cordon'])
sys.exit(L.finish())
