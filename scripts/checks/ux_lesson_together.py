"""«Обучение» → «Править вместе: где что и что пока нельзя» by real input: the «Править вместе» menu, «Начать общую
правку…» and «Отмена», the menu again with «Подключиться…» and «Отмена», then «Понятно». Asserts the result: each
window opens and closes, no room is started and no server runs (nothing listens, the editor is not «together»),
the map is untouched.

usage: ux_lesson_together.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('together')
e = L.e
L.start()
undo0 = len(e.call(cmd='history')['undo'])

L.click('menu:Править вместе', frames=8)
L.done(0, 'the menu open')
L.click('together:start', frames=10)
L.done(1, 'the start window')
e.check(L.rects().get('together:start:save') is not None or L.rects().get('together:start:go') is not None, 'the window has its button to go on')
e.shot('together_start')
L.click('together:start:cancel', frames=8)
L.done(2, 'the start window closed')
L.click('menu:Править вместе', frames=8)
L.click('together:join', frames=10)
L.done(3, 'the join window')
e.check(L.rects().get('together:join:addr') is not None and L.rects().get('together:join:code') is not None, 'address and code fields are there')
e.shot('together_join')
L.click('together:join:cancel', frames=8)
L.done(4, 'the join window closed')
L.click('lesson:ack', frames=8)
L.done(5, 'what does not work yet, read')
st = e.call(cmd='collab', op='status') or {}
e.check(st.get('phase') == 'off', f'no room started, no link ({st.get("phase")})')
e.check(len(e.call(cmd='history')['undo']) == undo0, 'the map is untouched')
L.end_card()
e.check(L.rects().get('lesson:next') is None, 'the last lesson of the list has no «Дальше»')
sys.exit(L.finish())
