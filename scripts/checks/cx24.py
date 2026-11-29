"""Review #24: the X arrow dragged and let go with the last move in the release frame lands where the cursor was let
go, as when the move and the release come in separate frames. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

PROP = 38672
e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx24')


def x():
    return e.call(cmd='list', query=str(PROP), limit=5)['entities'][0]['origin'][0]


def setup():
    e.inp({'key_up': 'Shift'}, {'key_up': 'Control'}, {'release': 'left'}, frames=2)
    e.call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])
    e.call(cmd='select', ids=[PROP])
    e.call(cmd='tool', name='move')
    e.inp({'move': [300, 700]}, frames=4)
    h = e.ui()['handles']
    c, tip = h['centre'], h['tips'][0]
    return [c[0] + (tip[0] - c[0]) * 0.7, c[1] + (tip[1] - c[1]) * 0.7], [tip[0] - c[0], tip[1] - c[1]]


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    x0 = x()
    p, d = setup()
    a = [p[0] + d[0] * 0.6, p[1] + d[1] * 0.6]
    b = [p[0] + d[0] * 1.6, p[1] + d[1] * 1.6]
    e.inp({'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=8)
    sep = x() - x0
    e.call(cmd='undo')
    e.settle(6)
    check(abs(x() - x0) < 0.01, f'undone: {x()} vs {x0}')
    p, d = setup()
    e.inp({'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': a, 'frames': 12}}, {'wait': 2}, {'release_at': b}, frames=8)
    same = x() - x0
    print(e.shot('released'))
    check(abs(sep) > 8, f'the drag moved it: {sep:.1f}')
    check(abs(same - sep) <= max(2.0, abs(sep) * 0.05), f'move and release in one frame lands at the release point: {same:.1f} vs {sep:.1f}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
