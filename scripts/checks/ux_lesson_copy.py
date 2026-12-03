"""«Обучение» → «Копия и удаление вещи» by real input: a click on the lesson's barrel, Ctrl+D, then Delete.
Asserts the result: one barrel picked, two barrels after the copy, one again after the delete, the end card.

usage: ux_lesson_copy.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def barrels(e):
    st = e.call(cmd='list', limit=500) or {}
    return [t for t in st.get('entities', st.get('items', [])) if 'oildrum' in (t.get('model') or '').lower()]


L = Lesson('copy')
e = L.e
L.start()
g = L.ground(0, 0)
L.aim([192, -500, g + 420], [35, 90])
e.check(len(barrels(e)) == 1, f'the lesson put one barrel on its map ({len(barrels(e))})')
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the first step rings the barrel')
e.shot('copy_start')
L.tap(L.px([192, 96, g + 24]))
L.done(0, 'the barrel picked')
e.inp({'key_down': 'Control'}, {'key': 'd'}, {'key_up': 'Control'}, frames=10)
L.done(1, 'a copy beside it')
e.check(len(barrels(e)) == 2, f'two barrels after Ctrl+D ({len(barrels(e))})')
e.shot('copy_copied')
e.inp({'key': 'Delete'}, frames=10)
L.done(2, 'the copy deleted')
e.check(len(barrels(e)) == 1, f'one barrel after Delete ({len(barrels(e))})')
L.end_card(nxt='build')
sys.exit(L.finish())
