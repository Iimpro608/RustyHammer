"""Dragging a thing by its body over a real slope, and dragging it in the 2D view from above.

On a slope a resting barrel follows the ground (its base on the terrain under the new spot) and a raised
one keeps its height above the ground; in the 2D view from above a drag moves it sideways and leaves its
height alone. Ground heights come from the VMF text (terrain_h), not from the editor.

usage: ux_slope.py   (env WF_PORT, WF_SHOTS, WF_TAG; WF_VMF — the map file, by default the one the editor has open)
"""
import math, os, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre
import terrain_h as T

e = Ed()
e.wait_loaded()
# the map as opened (a sandbox copy), read from its text
tr = T.Terrain(os.environ.get('WF_VMF') or e.call(cmd='status')['file'])


def ent(i):
    return e.ent(i)


def hd():
    return e.ui().get('handles') or {}


def ground_under(b):
    """Terrain at the middle of a box footprint, and the highest point under its middle part."""
    cx, cy = (b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2
    rx, ry = min((b[1][0] - b[0][0]) / 2 * 0.6, 48), min((b[1][1] - b[0][1]) / 2 * 0.6, 48)
    hs = [tr.height(cx + sx * rx, cy + sy * ry) for sx, sy in ((0, 0), (1, 1), (-1, 1), (1, -1), (-1, -1))]
    hs = [h for h in hs if h is not None]
    return tr.height(cx, cy), (max(hs) if hs else None)


def find_slope():
    """An open slope: steep, with no things standing within reach."""
    pick = e.call(cmd='list', limit=20000)['entities']
    near = [(p['origin'][0], p['origin'][1]) for p in pick]
    for x in range(-12000, 12001, 400):
        for y in range(-12000, 12001, 400):
            s = tr.slope(x, y, 32)
            if not s or s < 0.3 or s > 0.7:
                continue
            if any((nx - x) ** 2 + (ny - y) ** 2 < 260 ** 2 for nx, ny in near):
                continue
            # the slope goes on for a while along x
            hs = [tr.height(x + d, y) for d in (-160, -80, 0, 80, 160)]
            if None in hs:
                continue
            return x, y, s
    return None


e.call(cmd='settings', set={'simple': False, 'handle_size': 1.0})
e.call(cmd='tool', name='select')
barrel = e.call(cmd='list', query='barrel', limit=1)['entities'][0]['model']
spot = find_slope()
e.check(spot is not None, f'an open slope on the map {spot}')
if spot:
    x, y, s = spot
    print(f'slope {s:.2f} at {x},{y}')
    i = e.call(cmd='place', model=barrel, pos=[x, y, tr.height(x, y) + 200], ground=False)['id']
    e.call(cmd='select', ids=[i])
    e.inp({'key': 'End'}, frames=6)
    e.settle(4)

    def look():
        o = ent(i)['origin']
        e.call(cmd='camera', pos=[o[0], o[1] - 420, o[2] + 300], ang=[34, 90])
        e.settle(6)

    def body_drag(dx, dy, tag):
        look()
        c = hd().get('centre')
        b0 = ent(i)['box']
        e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + dx, c[1] + dy], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
        e.settle(6)
        b1 = ent(i)['box']
        moved = math.hypot((b1[0][0] + b1[1][0] - b0[0][0] - b0[1][0]) / 2, (b1[0][1] + b1[1][1] - b0[0][1] - b0[1][1]) / 2)
        return moved, b1

    # resting: follows the ground up and down the slope
    for dx, name in ((90, 'right'), (-180, 'left')):
        moved, b = body_drag(dx, 0, name)
        gc, gmax = ground_under(b)
        rose = b[0][2]
        e.check(moved > 20 and gc is not None and gc - 3 <= rose <= gmax + 6,
                f'resting barrel dragged {name} {moved:.0f} along a {s:.2f} slope: base {rose:.1f}, ground {gc:.1f}..{gmax:.1f}')
    e.shot('slope_resting')

    # raised by 150: keeps 150 over the ground wherever it is dragged
    o = ent(i)['origin']
    e.call(cmd='move', ids=[i], delta=[0, 0, 150])
    e.settle(4)
    a0 = hd().get('above')
    for dx, name in ((120, 'right'), (-200, 'left')):
        moved, b = body_drag(dx, 0, name)
        gc, gmax = ground_under(b)
        a1 = hd().get('above')
        e.check(moved > 20 and a0 is not None and a1 is not None and abs(a1 - a0) < 12 and gc is not None and abs(b[0][2] - gmax - a0) < 20,
                f'raised barrel dragged {name} {moved:.0f}: above {a0} -> {a1}, base {b[0][2]:.1f} over ground {gmax:.1f}')
    e.shot('slope_raised')

    # 2D from above: a drag moves it sideways and keeps its height
    o0 = ent(i)['origin']
    # the 2D view's middle follows the 3D camera: put the camera over the barrel
    e.call(cmd='camera', pos=[o0[0], o0[1], o0[2] + 500], ang=[89, 90])
    e.call(cmd='ui', views=['top'])
    e.settle(8)
    r = e.mark('ortho:top')
    e.check(r is not None, 'the 2D view from above is open')
    if r:
        e.call(cmd='select', ids=[i])
        f = e.mark('ortho:fit:top')
        if f:
            e.click(centre(f))
            e.settle(4)
        r = e.mark('ortho:top')
        c = centre(r)
        e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 60, c[1] + 30], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=8)
        e.settle(6)
        o1 = ent(i)['origin']
        e.check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 8 and abs(o1[2] - o0[2]) < 0.01,
                f'2D drag from above moves it ({o0[0]:.0f},{o0[1]:.0f} -> {o1[0]:.0f},{o1[1]:.0f}) and keeps Z ({o0[2]:.1f} -> {o1[2]:.1f})')
        e.shot('slope_2d')
    e.call(cmd='ui', views=[])

sys.exit(1 if e.done() else 0)
