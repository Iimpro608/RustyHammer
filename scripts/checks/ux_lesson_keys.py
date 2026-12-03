"""«Обучение» → «Клавиши: шпаргалка и свои сочетания» by real input: Shift+F1 for the sheet and again to close it,
Ctrl+, and «Клавиши», «копия рядом» typed into the search, a click on its key, Ctrl+J, then «Как было». Asserts the
result: the sheet window opens and closes, «Копия рядом» is on Ctrl+J and the settings file says so, and after «Как
было» it is back on Ctrl+D with no own key left. «Показать» of every step is ux_lesson_show.py@keys.

usage: ux_lesson_keys.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('keys')
e = L.e
L.start()


def keys(cmd):
    return (((e.ui() or {}).get('bind') or {}).get('keys') or {}).get(cmd)


def chord(m, k):
    e.inp({'key_down': m}, {'key': k}, {'key_up': m}, frames=6)
    e.settle(4)


vr = e.ui()['view_rect']
e.inp({'move': [(vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2]}, frames=4)
e.check(keys('sel.duplicate') == 'Ctrl+D', f'«Копия рядом» starts on Ctrl+D ({keys("sel.duplicate")})')
chord('Shift', 'F1')
L.done(0, 'the key sheet')
e.check(((e.ui() or {}).get('windows') or {}).get('keys'), 'the sheet window is open')
e.shot('keys_sheet')
chord('Shift', 'F1')
e.check(not ((e.ui() or {}).get('windows') or {}).get('keys'), 'Shift+F1 again closes it')
chord('Control', ',')
L.click('settings:section:keys', frames=8)
L.done(1, 'the key page')
L.click('settings:keys_find', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': 'копия рядом'}, frames=8)
L.click('keybind:key:sel.duplicate', frames=6)
L.done(2, 'the key waits')
chord('Control', 'J')
L.done(3, 'Ctrl+J taken')
e.check(keys('sel.duplicate') == 'Ctrl+J', f'«Копия рядом» on Ctrl+J ({keys("sel.duplicate")})')
e.shot('keys_bound')
L.click('keybind:reset:sel.duplicate', frames=6)
L.done(4, 'back as it was')
e.check(keys('sel.duplicate') == 'Ctrl+D', f'«Как было» puts it back on Ctrl+D ({keys("sel.duplicate")})')
e.check(not (((e.ui() or {}).get('bind') or {}).get('changed')), 'no own key left')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.end_card(nxt='together')
sys.exit(L.finish())
