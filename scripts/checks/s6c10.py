"""Stage 6c, a selected brush edited in the flat views, through real input: «К выбранному» frames the brush in
the top view; dragging the square on its right edge moves that side by whole grid steps (one undo step, Ctrl+Z
takes it back); dragging inside the brush moves it; in the front view the top edge raises its top. The result
survives a save and a restart.
usage: s6c10.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c10_' + scale.replace('.', '')
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
LO, HI = [-8400, 11440, 656], [-8272, 11568, 784]
GRID = 16


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def bounds(e):
    lo, hi = e.call(cmd='brush', op='info').get('bounds')
    return lo, hi


def view_scale(e, code):
    for v in e.ui().get('views') or []:
        if v.get('view') == code:
            return v.get('scale')
    return None


def drag(e, a, b):
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(6)


def undo_len(e):
    return len(e.call(cmd='history').get('undo') or [])


e = Ed(tag, {'WF_SCALE': scale})
sid = None
want = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(6)
    sid = e.call(cmd='brush', op='box', lo=LO, hi=HI)['created']
    e.call(cmd='brush', op='select', brush=sid)
    e.call(cmd='ui', views=['top'])
    e.settle(10)
    check(e.rect('ortho:fit:top') is not None, 'the top view is open')
    e.click('ortho:fit:top', frames=10)
    e.settle(6)
    s = view_scale(e, 'top')
    g = e.rect('ortho:side:top:r')
    print('scale', s, 'grip', g)
    check(g is not None and s, 'the selected brush has a square on its right edge in the top view')
    print(e.shot('top_framed'))

    # the right side, about 2.4 grid steps to the right: lands on a whole step
    lo0, hi0 = bounds(e)
    n0 = undo_len(e)
    c = centre(g)
    drag(e, c, [c[0] + 2.4 * GRID * s, c[1]])
    lo1, hi1 = bounds(e)
    grow = hi1[0] - hi0[0]
    print('side drag', hi0, '->', hi1, e.call(cmd='history').get('undo')[-1:])
    check(grow > 0 and abs(grow / GRID - round(grow / GRID)) < 1e-6 and abs(grow - 2 * GRID) <= GRID and lo1[0] == lo0[0], f'the right side moved by whole grid steps: {grow}')
    check(undo_len(e) == n0 + 1, 'one undo step')
    print(e.shot('top_side'))
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(4)
    check(bounds(e)[1][0] == hi0[0], f'Ctrl+Z takes it back: {bounds(e)[1][0]}')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(6)

    # inside the brush: the whole brush moves along the view's plane
    lo1, hi1 = bounds(e)
    r = e.rect('ortho:side:top:l')
    rr = e.rect('ortho:side:top:r')
    inside = [(centre(r)[0] * 2 + centre(rr)[0]) / 3, centre(r)[1]]
    drag(e, inside, [inside[0], inside[1] - 3 * GRID * s])
    lo2, hi2 = bounds(e)
    print('move', lo1, '->', lo2)
    check(abs((lo2[1] - lo1[1]) - 3 * GRID) <= GRID and lo2[1] > lo1[1] and lo2[0] == lo1[0] and hi2[0] - lo2[0] == hi1[0] - lo1[0], f'dragging inside moved the brush north by grid steps: {lo2[1] - lo1[1]}')

    # the front view: the top edge raises the top
    e.call(cmd='ui', views=['front'])
    e.settle(8)
    e.click('ortho:fit:front', frames=10)
    e.settle(6)
    sf = view_scale(e, 'front')
    t = e.rect('ortho:side:front:t')
    check(t is not None, 'the front view has a square on the top edge')
    if t:
        c = centre(t)
        drag(e, c, [c[0], c[1] - 2 * GRID * sf])
    lo3, hi3 = bounds(e)
    print('front top', hi2, '->', hi3)
    check(abs((hi3[2] - hi2[2]) - 2 * GRID) <= GRID and hi3[2] > hi2[2] and lo3[2] == lo2[2], f'the top went up by grid steps: {hi3[2] - hi2[2]}')
    print(e.shot('front_top'))
    want = (lo3, hi3)

    e.call(cmd='ui', views=[])
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(90):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    st = e.call(cmd='status')
    check(not st.get('unsaved') and not st.get('unrecorded'), f'saved and recorded: {st.get("unsaved")} {st.get("unrecorded")}')
finally:
    e.stop()

e = Ed(tag + 'b', {'WF_SCALE': scale})
try:
    e.wait_loaded()
    e.settle(20)
    ok, _ = e.try_call(cmd='brush', op='select', brush=sid)
    got = bounds(e) if ok else None
    check(ok and want and got == want, f'the brush is back after a restart as it was left: {got} (want {want})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
