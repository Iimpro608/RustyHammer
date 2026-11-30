"""Stage 6c, a block drawn on a slope through real input stands on the ground at every point of its footprint:
the card's ground probe (bottom minus ground under 9 points) is never above zero, and it is not sunk deeper
than the slope asks. A low shot from the side shows it. The block survives a save and a restart where it was.
usage: s6c12.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c12_' + scale.replace('.', '')
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
# a hillside south-east of the camp: the ground falls some 12 units across this patch
A, B = (-7990, 11352, 640), (-7866, 11480, 640)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


e = Ed(tag, {'WF_SCALE': scale})
box = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(8)
    e.call(cmd='tool', name='block')
    e.settle(4)
    a, b = px(e, A, B)
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    print('dragging', (e.ui().get('block') or {}).get('box'))
    e.inp({'release': 'left'}, frames=12)
    e.settle(8)
    i = e.call(cmd='brush', op='info')
    h = i.get('height') or {}
    box = i.get('bounds')
    print('block', box, h)
    check(h and h.get('max') is not None and h['max'] <= 1.0, f'no point of the bottom is above the ground: {h}')
    check(h and h['max'] - h['min'] > 4, f'the ground under it does slope, so the probe means something: {h}')
    check(h and h['min'] > -64, f'not sunk deep into the hill: {h}')
    lo, hi = box
    # low, from the downhill side, a little above the ground
    e.call(cmd='camera', pos=[(lo[0] + hi[0]) / 2, lo[1] - 300, lo[2] + 30], ang=[3, 90])
    e.settle(10)
    print(e.shot('low_side'))
    e.call(cmd='camera', pos=[hi[0] + 300, (lo[1] + hi[1]) / 2, lo[2] + 30], ang=[3, 180])
    e.settle(10)
    print(e.shot('low_side_east'))

    e.call(cmd='tool', name='select')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(90):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    st = e.call(cmd='status')
    check(not st.get('unsaved') and not st.get('unrecorded'), f'saved and recorded: {st.get("unsaved")} {st.get("unrecorded")}')
    sid = (i.get('ids') or [None])[0]
finally:
    e.stop()

e = Ed(tag + 'b', {'WF_SCALE': scale})
try:
    e.wait_loaded()
    e.settle(20)
    ok, _ = e.try_call(cmd='brush', op='select', brush=sid)
    i = e.call(cmd='brush', op='info') if ok else {}
    check(ok and i.get('bounds') == box and (i.get('height') or {}).get('max', 99) <= 1.0, f'back after a restart, still on the ground: {i.get("bounds")} {i.get("height")}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
