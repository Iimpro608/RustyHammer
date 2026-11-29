"""QA #9: typing a number into a card field is one undo step, applied on Enter; the thing does not move while typing."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed('q9')


def hist():
    return len(e.call(cmd='history')['undo'])


def org(i):
    return e.call(cmd='list', expr=f'id={i}')['entities'][0]['origin']


try:
    e.wait_loaded()
    e.settle(20)
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    if e.ui().get('tour'):
        e.key('Escape')
    h0 = hist()
    r = e.rect('axis:Место:2')
    check(r is not None, f'Z field on the card: {r}')
    e.click('axis:Место:2', frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=3)
    for ch in '777':
        e.inp({'text': ch}, frames=3)
    mid = org(pid)
    check(abs(mid[2] - o[2]) < 0.01 and hist() == h0, f'while typing: z {mid[2]} (was {o[2]}), undo steps {hist() - h0}')
    print(e.shot('typing'))
    e.key('Enter', frames=8)
    z = org(pid)[2]
    check(abs(z - 777) < 0.01, f'after Enter z = {z}')
    check(hist() == h0 + 1, f'one undo step: {hist() - h0}')
    print(e.shot('entered'))
    e.call(cmd='undo')
    check(abs(org(pid)[2] - o[2]) < 0.01, 'one undo restores the old place')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
