"""«Поднять» at the card's strength, through input on a fresh flat map: one pass lifts the ground about a person's
height (72 units) whether it is dragged slowly or fast; and the tester's walk (four strokes across a 900 × 900
square) makes a hill, not a mountain. Heights from the saved file.
usage: tup.py   env TER_SCALE, TER_EXE"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tup_{int(scale * 10)}'
PERSON = 72.0


def rects(e):
    return (e.ui() or {}).get('rects', {})


def tt(e):
    return (e.ui() or {}).get('terrain_tool') or {}


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    t0 = time.time()
    while time.time() - t0 < 5:
        r = rects(e).get(name)
        if r:
            e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
            return True
        e.settle(4)
    check(False, f'«{name}» on screen')
    return False


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='холм', size='small', ground='grass', time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    tr0 = T.Terrain(vmf)
    z0 = tr0.height(0.0, 0.0) or 0.0
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.inp({'key': '3'}, frames=4)
    click(e, 'tool:Лепить', frames=8)
    click(e, 'terrain:brush:raise', frames=4)
    e.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
    e.settle(12)

    def at(sx, sy):
        for _ in range(5):
            e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
            p = tt(e).get('at')
            if p is not None:
                return p
            e.settle(4)
        raise RuntimeError('no ground under the cursor')
    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]
    card = tt(e)
    print(f'   card: strength {card.get("strength")}, radius {card.get("radius")}')

    def steps():
        return e.call(cmd='status').get('undo', 0)

    def stroke(a, b, secs):
        n = max(12, int(secs * 30))
        sa, sb = scr(a), scr(b)
        n0 = steps()
        e.inp({'move': sa}, {'sleep': 120}, {'press': 'left'},
              *[x for k in range(1, n + 1) for x in ({'move': [sa[0] + (sb[0] - sa[0]) * k / n, sa[1] + (sb[1] - sa[1]) * k / n]}, {'sleep': int(secs * 1000 / n)})],
              {'release': 'left'}, {'sleep': 200}, frames=4)
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)

    def walk(pts, secs, hold_ms):
        """A stroke through `pts` (map units) over `secs`, then the button held still for `hold_ms`."""
        n = max(12, int(secs * 30))
        segs = list(zip(pts, pts[1:]))
        per = max(1, n // len(segs))
        moves = []
        for a, b in segs:
            sa, sb = scr(a), scr(b)
            for k in range(1, per + 1):
                moves += [{'move': [sa[0] + (sb[0] - sa[0]) * k / per, sa[1] + (sb[1] - sa[1]) * k / per]}, {'sleep': int(secs * 1000 / (per * len(segs)))}]
        n0 = steps()
        e.inp({'move': scr(pts[0])}, {'sleep': 120}, {'press': 'left'}, *moves, {'sleep': hold_ms}, {'release': 'left'}, {'sleep': 200}, frames=4)
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)

    def rise(tr, y, x0=-300.0, x1=300.0):
        hs = [(tr.height(x, y) or z0) - (tr0.height(x, y) or z0) for x in range(int(x0), int(x1) + 1, 32)]
        return max(hs)

    stroke((-700.0, -400.0), (700.0, -400.0), 7.0)
    stroke((-700.0, 400.0), (700.0, 400.0), 1.4)
    save(e)
    tr = T.Terrain(vmf)
    slow, fast = rise(tr, -400.0), rise(tr, 400.0)
    print(f'   one pass: slow (200 units/s) {slow:.1f}, fast (1000 units/s) {fast:.1f}')
    check(PERSON * 0.7 <= slow <= PERSON * 1.3, f'one slow pass lifts about a person\'s height ({slow:.1f}, want {PERSON:.0f})')
    check(PERSON * 0.7 <= fast <= PERSON * 1.3, f'one fast pass lifts about the same ({fast:.1f})')

    # the tester's walk, elsewhere on the map: four strokes across a 900 × 900 square
    for y in (-1550.0, -1325.0, -1100.0, -875.0):
        stroke((-450.0, y), (450.0, y), 3.0)
    save(e)
    tr = T.Terrain(vmf)
    hill = max(rise(tr, y, -450.0, 450.0) for y in range(-1650, -750, 32))
    print(f'   four strokes over 900 × 900: hill {hill:.1f}')
    check(hill < PERSON * 4, f'four slow strokes across 900 × 900 make a hill, not a mountain ({hill:.1f})')

    # the castle lesson's stroke as its check draws it (lessonlib.stroke): press, rest 1.5 s, and after each leg of
    # a loop round the spot rest 1.5 s again
    C = (1400.0, -1200.0)
    q = [scr((C[0] + dx, C[1] + dy)) for dx, dy in ((0, 0), (-150, -150), (150, -150), (150, 150), (-150, 150), (0, 0))]
    ev = [{'move': q[0]}, {'wait': 3}, {'press': 'left'}, {'sleep': 1500}]
    for a, b in zip(q, q[1:]):
        ev += [{'move': [a[0] + (b[0] - a[0]) * k / 6, a[1] + (b[1] - a[1]) * k / 6]} for k in range(1, 7)]
        ev.append({'sleep': 1500})
    n0 = steps()
    e.inp(*ev, {'wait': 3}, {'release': 'left'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 8 and steps() == n0:
        e.settle(3)
    save(e)
    tr = T.Terrain(vmf)
    top = max(rise(tr, y, C[0] - 300, C[0] + 300) for y in range(int(C[1]) - 300, int(C[1]) + 301, 32))
    print(f'   the castle lesson\'s loop, slowly: hill {top:.1f}')
    check(PERSON <= top < PERSON * 5, f'the castle lesson\'s slow loop makes a hill at least a person tall, not a mountain ({top:.1f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
