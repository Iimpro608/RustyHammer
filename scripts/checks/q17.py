"""QA #17: «Своё имя» starts from the selected structure's own name; a named structure is found by Ctrl+K. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q17')


def bsel():
    return e.call(cmd='brush', op='info')


def field():
    return e.ui().get('brush_name')


def pick(x, y):
    e.call(cmd='select', ids=[])
    e.call(cmd='brush', op='clear')
    e.inp({'move': [x, y]}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    return bsel()


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    o = p['origin']
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.call(cmd='tool', name='move')
    e.settle(10)
    a = pick(250, 150)
    print('A', {k: a.get(k) for k in ('selected', 'name')})
    check(a.get('selected', 0) > 0, f'structure A selected by Ctrl+click: {a.get("count")}')
    print(e.shot('a'))
    r = e.rect('brush:name')
    check(r is not None, 'name field on the card')
    e.click('brush:name', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in 'Стена'], {'key': 'Enter'}, frames=8)
    check(bsel().get('name') == 'Стена', f'A named: {bsel().get("name")}')
    b = pick(1180, 420)
    print('B', {k: b.get(k) for k in ('selected', 'name')})
    check(b.get('selected', 0) > 0 and b.get('ids') != a.get('ids'), 'structure B is another one')
    print(e.shot('b'))
    check(b.get('name') in (None, ''), f'B has no name of its own: {b.get("name")}')
    a2 = pick(250, 150)
    check(a2.get('name') == 'Стена', f'A clicked again shows its name: {a2.get("name")}')
    print(e.shot('a_again'))
    # Ctrl+K «Стена» selects A
    e.call(cmd='select', ids=[])
    e.call(cmd='brush', op='clear')
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in 'стена':
        e.inp({'text': c}, frames=2)
    print(e.shot('palette'))
    e.key('Enter', frames=10)
    f = bsel()
    check(f.get('selected') == a.get('selected') and f.get('name') == 'Стена', f'Ctrl+K «стена» selects A: count {f.get("count")} name {f.get("name")}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
