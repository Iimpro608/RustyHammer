"""«Обучение» → «Новое: режимы, лестница, наклейка» by real input: the work mode «Блоки» from the menu at the top,
«Приставная» dragged up the side of the platform the lesson put down, «Наклейка» with a picture from the list
clicked onto that side. Asserts the result: the mode is «Блоки», a usable ladder and a decal are on the map,
and the last lesson's end card has no «Дальше».

usage: ux_lesson_new.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def classes(e):
    st = e.call(cmd='list', limit=500) or {}
    return [(t.get('class') or t.get('classname') or '') for t in st.get('entities', st.get('items', []))]


L = Lesson('new')
e = L.e
L.start()
Z = L.ground(0, 0)
# the platform stands beside the new map's spawn point at 0, 0
L.aim([288, -520, Z + 120], [8, 90])

L.click('top:workmode', frames=8)
L.click('workmode:blocks', frames=10)
L.done(0, 'the work mode «Блоки»')
e.shot('new_mode')
if not L.rects().get('tool:Приставная'):
    L.click('group:more:build', frames=6)
L.click('tool:Приставная')
L.done(1, '«Приставная» in hand')
L.drag(L.px([288, -2, Z + 8]), L.px([288, -2, Z + 150]), frames=24)
L.done(2, 'a ladder up the platform')
cs = classes(e)
e.check(any('ladder' in c for c in cs), f'a ladder is on the map ({[c for c in cs if "ladder" in c]})')
e.shot('new_ladder')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
if not L.rects().get('tool:Наклейка'):
    L.click('group:more:build', frames=6)
L.click('tool:Наклейка')
L.done(3, '«Наклейка» in hand')
e.settle(20)
tiles = [k for k in L.rects() if k.startswith('decal:mat:')]
e.check(bool(tiles), f'the list has pictures ({len(tiles)})')
if tiles:
    L.click(tiles[0], frames=8)
L.tap(L.px([368, -2, Z + 90]))
L.done(4, 'a decal on the platform side')
cs = classes(e)
e.check(any(c in ('infodecal', 'info_overlay') for c in cs), f'a decal is on the map ({[c for c in cs if "decal" in c or "overlay" in c]})')
e.shot('new_decal')
L.end_card()
e.check(L.rects().get('lesson:next') is None, 'the last lesson has no «Дальше»')
sys.exit(L.finish())
