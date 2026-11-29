"""Review #9: with only a brush selected, the brush verbs work from every route: the toolbar tile, the key and the
command palette (where they used to be listed as unavailable). Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx9')


def palette(words, enter=True):
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in words:
        e.inp({'text': c}, frames=2)
    e.settle(4)
    if enter:
        e.key('Enter', frames=10)


def brushes():
    return (e.call(cmd='brush', op='info').get('selected') or 0)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='select', brush=7387)
    e.settle(6)
    info = e.call(cmd='brush', op='info')
    print('brush info:', {k: info.get(k) for k in ('selected', 'hidden', 'structure')})
    check(brushes() > 0 and not e.call(cmd='status').get('selected'), f'only a brush selected: {info.get("selected")}')

    # palette: «Копия рядом» on a brush
    revs = e.call(cmd='status').get('revision')
    palette('копия рядом', enter=False)
    print(e.shot('palette'))
    e.key('Enter', frames=12)
    e.settle(8)
    last = (e.call(cmd='history').get('undo') or [{}])[-1]
    msg = str(e.ui().get('status_msg') or '')
    print('after palette copy:', last, msg)
    check(last.get('brushes', 0) > 0 and 'выберите' not in msg, f'palette «Копия рядом» copied the brush: {last} / {msg}')
    e.key('Escape', frames=4)

    # palette: «Скрыть выбранное», then show all back
    e.call(cmd='brush', op='select', brush=7387)
    e.settle(4)
    palette('скрыть выбранное')
    e.settle(6)
    left = brushes()
    msg = str(e.ui().get('status_msg') or '')
    shown = e.call(cmd='show')
    print('after palette hide:', left, msg, shown)
    check(left == 0 and (shown.get('brushes_shown') or 0) > 0 and 'выберите' not in msg, f'palette «Скрыть выбранное» hid the brush: selected {left}, show all brought back {shown} / {msg}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
