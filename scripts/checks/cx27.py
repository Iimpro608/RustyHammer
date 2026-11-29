"""Review #27: End on a selection where something has no ground below says so instead of «Готово»; «Случайный
размер» leaves the angles as written; the history counts brushes. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx27')


def palette(words):
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in words:
        e.inp({'text': c}, frames=2)
    e.key('Enter', frames=10)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    b = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    o = b['origin']
    # lifted far above the sky: nothing below it to land on... a copy put outside the map
    e.call(cmd='select', ids=[b['id']])
    far = e.call(cmd='duplicate', ids=[b['id']], offset=[0, 0, 0])
    fid = far['changed'][0]
    e.call(cmd='set', ids=[fid], kv={'origin': f'60000 60000 {o[2]:g}'})
    e.call(cmd='select', ids=[b['id'], fid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    e.key('End', frames=12)
    print(e.shot('ground'))
    hint = str(e.ui().get('status_msg') or '')
    print('message:', hint[:200])
    check('нет земли' in hint, f'End with one thing off the map says so: {hint[:120]}')

    # «Случайный размер» alone: angles untouched
    e.call(cmd='set', ids=[b['id']], kv={'angles': '0 120 0'})
    e.call(cmd='select', ids=[b['id']])
    e.settle(4)
    palette('случайный размер')
    for _ in range(10):
        if e.rect('modal:ok') or e.rect('random:ok'):
            break
        e.settle(4)
    print(e.shot('random'))
    ang = e.call(cmd='list', query=str(b['id']), limit=1)['entities'][0].get('angles')
    print('angles after:', ang)
    check(ang in ([0, 120, 0], [0.0, 120.0, 0.0], '0 120 0'), f'«Случайный размер» keeps the angles: {ang}')

    # the history counts a brush step's brushes, not 0 things
    e.key('Escape', frames=4)
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='select', brush=7387, structure=True)
    e.call(cmd='brush', op='move', delta=[0, 0, 32])
    e.settle(6)
    last = (e.call(cmd='history').get('undo') or [{}])[-1]
    print('last step:', last)
    check(last.get('brushes', 0) > 0, f'the history counts the moved brushes: {last}')
    palette('история')
    e.settle(10)
    print(e.shot('history'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
