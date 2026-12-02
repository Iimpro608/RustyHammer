"""The map's keys while a hover hint is up, through real input.

A beginner presses a button of the properties card and leaves the mouse on it, its hover hint shows: Ctrl+Z
must still undo what the button did and Ctrl+Y bring it back. A real popup (the «Файл» menu) and a focused text
field (the catalogue search) keep the keys: Ctrl+Z there does not touch the map.

usage: ux_tipkeys.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
# every painted text in the report: what a tooltip says is read from it
e.call(cmd='ui', lines=True)
e.settle(20)
e.call(cmd='settings', set={'simple': False})
e.settle(6)


def nents():
    return e.call(cmd='status')['counts']['point_entities']


def chord(*mods, key):
    e.inp(*[{'key_down': m} for m in mods], {'key': key}, *[{'key_up': m} for m in reversed(mods)], frames=6)
    e.settle(4)


def lines():
    return (e.ui().get('texts') or {}).get('lines') or []


def tip_up(word):
    """The hover hint of the button under the mouse is painted (a tooltip only, no popup)."""
    return any(word in t for t in lines())


ids = [x['id'] for x in e.call(cmd='list', query='prop_static', limit=5)['entities']]
e.call(cmd='select', ids=[ids[0]])
e.call(cmd='ui', panel='props')
e.settle(10)
r = e.mark('card:Копия')
if not e.check(r is not None, 'the card of the selected thing has «Копия»'):
    sys.exit(1 if e.done() else 0)
n0 = nents()
e.click(centre(r), frames=10)
e.check(until(lambda: nents() == n0 + 1, 3), f'the card button copies ({n0} -> {nents()})')
# the mouse stays on the button until its hint shows
e.inp({'move': [centre(r)[0] + 1, centre(r)[1]]}, {'wait': 40}, frames=4)
time.sleep(1.2)
e.settle(6)
e.check(until(lambda: tip_up('Shift при перетаскивании'), 3), f'the hover hint of «Копия» is up ({[t for t in lines() if "копи" in t.lower()][:3]})')
e.check(not e.ui().get('popup_open') and not e.ui().get('typing'), f'a hover hint is not a popup and takes no keys ({e.ui().get("popup_open")}, {e.ui().get("typing")})')
e.shot('tip_up')
chord('Control', key='Z')
e.check(until(lambda: nents() == n0, 3), f'Ctrl+Z with the hint up undoes the copy ({nents()}, want {n0})')
chord('Control', key='Y')
e.check(until(lambda: nents() == n0 + 1, 3), f'Ctrl+Y brings it back ({nents()}, want {n0 + 1})')
chord('Control', key='Z')
until(lambda: nents() == n0, 3)

# a real popup keeps the keys: the «Файл» menu open, Ctrl+Z does not reach the map
e.call(cmd='select', ids=[ids[0]])
e.settle(4)
r = e.mark('card:Копия')
e.click(centre(r), frames=10)
until(lambda: nents() == n0 + 1, 3)
m = e.mark('top:menus')
if e.check(m is not None, 'the top bar has its menus'):
    e.click([m[0] + 16, (m[1] + m[3]) / 2], frames=8)
    e.check(until(lambda: e.ui().get('popup_open'), 3), 'the «Файл» menu is open')
    e.shot('menu_open')
    chord('Control', key='Z')
    e.check(nents() == n0 + 1, f'Ctrl+Z with the menu open leaves the map alone ({nents()})')
    e.key('Escape', frames=6)
    e.check(until(lambda: not e.ui().get('popup_open'), 3), 'Esc closes the menu')

# a focused text field keeps Ctrl+Z for its own text
e.call(cmd='ui', panel='browser')
e.settle(8)
s = e.mark('cat:search')
if e.check(s is not None, 'the catalogue has its search field'):
    e.click(centre(s), frames=6)
    e.inp({'text': 'qzx'}, frames=6)
    e.check(until(lambda: e.ui().get('typing'), 2), 'the search field has the keys')
    e.check(any('qzx' in t for t in lines()), 'the typed text is in the field')
    chord('Control', key='Z')
    e.check(nents() == n0 + 1, f'Ctrl+Z in the field does not undo the map ({nents()}, want {n0 + 1})')
    e.check(not any('qzx' in t for t in lines()), 'it undoes the typing in the field')
    e.shot('field_undo')
    e.key('Escape', frames=6)

sys.exit(1 if e.done() else 0)
