"""Review #25: «брать с собой» set through the settings reaches the live brush selection; a refused group leaves
the groups as they were; a bookmark saved through the port shows up in the menu without opening it first.
Real input for the selection, the group and the menu."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx25')

try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')

    # take_along from the settings, onto a structure that is already selected
    e.call(cmd='brush', op='select', brush=7387, structure=True)
    e.settle(4)
    t0 = e.call(cmd='brush', op='info').get('take_along')
    e.call(cmd='settings', set={'take_along': not t0})
    e.settle(4)
    t1 = e.call(cmd='brush', op='info').get('take_along')
    print('take_along', t0, '->', t1)
    check(t1 == (not t0), f'settings take_along reaches the live selection: {t0} -> {t1}')
    e.call(cmd='settings', set={'take_along': True})
    e.settle(4)
    e.call(cmd='brush', op='clear')
    e.key('Escape', frames=4)

    # a group of two made with Ctrl+G, then a refused one-member group
    ps = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=2)['entities']
    ids = [p['id'] for p in ps]
    e.call(cmd='select', ids=ids)
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'g'}, {'key_up': 'Control'}, frames=8)
    g1 = e.call(cmd='status').get('groups')
    check(g1 == 1, f'Ctrl+G made one group: {g1}')
    try:
        e.call(cmd='group', ids=ids[:1])
        refused = False
    except RuntimeError as x:
        refused = True
        print('one-member group:', x)
    g2 = e.call(cmd='status').get('groups')
    check(refused and g2 == 1, f'a one-member group is refused and the group stays: refused={refused}, groups {g1} -> {g2}')

    # a bookmark from the port is in the «Места» menu at once
    e.call(cmd='bookmark', save='cx25 метка')
    e.settle(6)
    bms = e.ui().get('bookmarks') or []
    print('bookmarks:', bms)
    check('cx25 метка' in bms, f'the port bookmark is in the menu list: {bms}')
    e.call(cmd='bookmark', delete='cx25 метка')
    e.settle(6)
    bms = e.ui().get('bookmarks') or []
    check('cx25 метка' not in bms, f'and gone after delete: {bms}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
