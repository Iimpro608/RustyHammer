"""«Обучение» → «Готовые фигуры и надпись на стене» by real input: «Блок» from behind «…», «Фигуры» → «Звезда» and a
drag over the ground box the step draws; «Надпись» with the red letter colour and the grey plate, a click on the
wall the lesson put down; «Вырезанный» and a click further right. Asserts the result: a star block inside the
drawn box (a ray down hits it in the middle, its card names a star), raised red letters on a grey plate standing
out of the wall, cut letters going into it; «Назад» on the raised word takes it away and «Показать» puts it back.

usage: ux_lesson_figures.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('figures')
e = L.e
L.start()
Z = L.ground(0, 0)


def top_at(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 2000], 'dir': [0, 0, -1]}) or {}
    return h['point'][2] - Z if h.get('hit') else None


def front(x, z):
    """Where a level ray from the south first meets something in front of the wall at height z (y; the wall's
    face is at 160)."""
    h = e.call(cmd='raycast', **{'from': [x, -200, Z + z], 'dir': [0, 1, 0]}) or {}
    return h['point'][1] if h.get('hit') else None


def raised():
    ys = [front(x, z) for x in range(-160, -30, 8) for z in range(72, 124, 6)]
    return min([y for y in ys if y is not None] or [999]) < 158




def panel(m, frames=6):
    e.reach(m, area='block:panel')
    L.click(m, frames=frames)


L.aim([-64, -900, Z + 500], [28, 90])
if not L.rects().get('tool:Блок'):
    if not L.rects().get('group:more:build'):
        L.click('group:build', frames=6)
    # «Полный» shows the whole group: the «…» row is there only in «Простой»
    if not L.wait_mark('tool:Блок', tries=10):
        L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.done(0, '«Блок» in hand')
L.click('block:shape:figure', frames=6)
L.click('block:fig:star', frames=6)
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the star step draws its box on the ground')
# the near left corner of the box sits under the lesson card: the other diagonal, both ends in sight
a, b = L.px([-448, -160, Z]), L.px([-192, -416, Z])
e.inp({'move': [a[0] + 5, a[1] + 3]}, {'wait': 3}, {'move': a}, {'sleep': 200}, {'press': 'left'}, {'drag': {'to': [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], 'frames': 8}}, {'drag': {'to': b, 'frames': 8}}, {'sleep': 300}, {'release': 'left'}, frames=10)
L.done(1, 'a star in the box')
e.settle(10)
tops = {(x, y): top_at(x, y) for x in range(-416, -191, 32) for y in range(-384, -159, 32)}
hit = [k for k, t in tops.items() if t is not None and t > 16]
e.check(len(hit) >= 6, f'rays down inside the box land on the star ({len(hit)} of {len(tops)}: {hit[:8]})')
card = (e.ui() or {}).get('brush_card') or {}
e.check((card.get('figure') or {}).get('kind') == 'star' or 'вез' in str(card.get('title', '')).lower(), f'the new block is a star ({card.get("title")}, {(card.get("figure") or {}).get("kind")})')
e.shot('figures_star')

panel('block:shape:text', frames=6)
panel('block:text_mode:raised', frames=4)
panel('block:text_mat:cvet_krasnyi', frames=4)
panel('block:text_back:cvet_seryi', frames=4)
L.done(2, 'red letters on a grey plate chosen')
L.aim([64, -560, Z + 220], [10, 90])
e.check(not raised(), 'the wall is flat before the word')
p = L.px([-96, 160, Z + 96])
e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 500}, {'click': 'left'}, frames=10)
L.done(3, 'the raised word on the wall')
e.check(raised(), 'something stands out of the wall where the word went')
txt = ((e.ui() or {}).get('brush_card') or {}).get('text') or {}
e.check('krasn' in str(txt.get('mat')) and 'sery' in str(txt.get('back')), f'red letters on a grey plate ({txt.get("mat")}, {txt.get("back")})')
e.shot('figures_raised')
L.back_show(3, 'Надпись «*»', test=raised, what='the raised word')

panel('block:text_mode:cut', frames=6)
p = L.px([192, 160, Z + 96])
e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 500}, {'click': 'left'}, frames=10)
L.done(4, 'the cut word in the wall')
deep = [front(x, z) for x in range(120, 270, 6) for z in range(72, 124, 6)]
e.check(max([y for y in deep if y is not None] or [0]) > 161, f'somewhere in the word a ray goes into the wall past its face ({max([y for y in deep if y is not None] or [0])})')
e.shot('figures_cut')
L.end_card(nxt='faces', guide=['tool.block'])
sys.exit(L.finish())
