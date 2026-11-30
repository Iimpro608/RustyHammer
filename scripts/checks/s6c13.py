"""Stage 6c, brushes picked in the flat views and the «Грани» card for whole brushes, through real input: a
click on a brush in the top view picks it, Shift+click adds a second; the «Грани» card with no face picked
names the one material both share, or «разные материалы» when they differ.
usage: s6c13.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c13_' + scale.replace('.', '')
A = ([-8400, 11440, 649], [-8304, 11536, 713])
B = ([-8240, 11440, 649], [-8144, 11536, 713])
# clear of the rocks north of the camp: a thing under the pointer is picked before a brush
C = ([-8080, 11440, 649], [-7984, 11536, 713])
DEV = 'DEV/DEV_MEASUREGENERIC01B'


def to_px(e, x, y):
    v = next(v for v in e.ui().get('views') or [] if v.get('view') == 'top')
    r = e.rect('ortho:top')
    cx, cy = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    return [cx + (x - v['center'][0]) * v['scale'], cy - (y - v['center'][1]) * v['scale']]


def mid(b):
    return ((b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2)


def ids(e):
    return sorted(e.call(cmd='brush', op='info').get('ids') or [])


e = Ed(tag, {'WF_SCALE': scale})
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', pos=[-8190, 11490, 1400], ang=[89, 90])
    e.settle(6)
    a = e.call(cmd='brush', op='box', lo=A[0], hi=A[1])['created']
    b = e.call(cmd='brush', op='box', lo=B[0], hi=B[1], material=DEV)['created']
    c = e.call(cmd='brush', op='box', lo=C[0], hi=C[1])['created']
    e.call(cmd='brush', op='clear')
    e.call(cmd='ui', views=['top'])
    e.settle(10)
    # frame the three blocks: pick them for «К выбранному», then drop the pick
    e.call(cmd='brush', op='select', ids=[a, b, c])
    e.settle(4)
    e.click('ortho:fit:top', frames=10)
    e.call(cmd='brush', op='clear')
    e.settle(8)

    e.inp({'move': to_px(e, *mid(A))}, {'wait': 3}, {'click': 'left'}, frames=10)
    e.settle(4)
    check(ids(e) == [a], f'a click in the top view picks the brush under it: {ids(e)}')
    e.inp({'move': to_px(e, *mid(C))}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=10)
    e.settle(4)
    check(ids(e) == sorted([a, c]), f'Shift+click adds another: {ids(e)}')
    print(e.shot('top_picked'))

    e.call(cmd='tool', name='faces')
    e.call(cmd='face', op='clear')
    e.settle(6)
    m = e.call(cmd='face', op='info')
    check((m.get('material') or '').lower() == 'stone/stonewall006a', f'«Грани» names the material both share: {m.get("material")}')
    print(e.shot('faces_same'))

    e.call(cmd='tool', name='select')
    e.settle(4)
    e.inp({'move': to_px(e, *mid(B))}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=10)
    e.settle(4)
    check(ids(e) == sorted([a, b, c]), f'and a third: {ids(e)}')
    e.call(cmd='tool', name='faces')
    e.call(cmd='face', op='clear')
    e.settle(6)
    m = e.call(cmd='face', op='info')
    check(m.get('material') is None, f'with another material among them the card says they differ: {m.get("material")}')
    print(e.shot('faces_mixed'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
