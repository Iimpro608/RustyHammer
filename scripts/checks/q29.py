"""review #29: «delete many» removes exactly the things it asked about, even if the selection changes under it. Real input."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q29')


def alive(ids):
    return [i for i in ids if e.call(cmd='list', expr=f'id={i}')['entities']]


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    props = [p['id'] for p in e.call(cmd='list', expr='class=prop_static', limit=70)['entities']]
    many, other = props[:60], props[60:63]
    e.call(cmd='select', ids=many)
    e.settle(6)
    e.inp({'move': [600, 500]}, {'key': 'Delete'}, frames=8)
    print(e.shot('asked'))
    check(e.rect('delete_many:yes') is not None, 'the question is on screen')
    # the selection changes while the question is open (a script, a port client)
    e.call(cmd='select', ids=other)
    e.settle(6)
    e.click('delete_many:yes', frames=10)
    gone = 60 - len(alive(many))
    kept = len(alive(other))
    check(gone == 60 and kept == 3, f'the 60 asked about are gone ({gone}), the 3 selected later stay ({kept})')
    print(e.shot('done'))
    e.call(cmd='undo')
    check(len(alive(many)) == 60, 'one undo brings all 60 back')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
