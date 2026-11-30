"""New water shows the moment it is made. On a fresh map, «Создать воду» by input: on flat ground (the pond digs
itself) and across a dug trench. Each is shot from bank height right after it is made, then the map is saved and
reopened and shot again from the same camera: the two must look alike, and unlike the dry ground before.
usage: twl.py [grass|rock|...]   env TER_SCALE, TER_EXE"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
from PIL import Image, ImageChops, ImageStat

scale = float(os.environ.get('TER_SCALE') or 1)
GROUND = sys.argv[1] if len(sys.argv) > 1 else 'grass'
tag = f'twl_{GROUND}{int(scale * 10)}'
# mean colour difference over the middle of the view, 0..255 per channel
SAME = 6.0
SEEN = 10.0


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


def middle(path):
    im = Image.open(path).convert('RGB')
    w, h = im.size
    # the 3D view's middle, clear of the side panels
    return im.crop((int(w * 0.33), int(h * 0.47), int(w * 0.62), int(h * 0.58)))


def diff(a, b):
    return sum(ImageStat.Stat(ImageChops.difference(middle(a), middle(b))).mean) / 3


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='вода', size='small', ground=GROUND, time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    z0 = T.Terrain(vmf).height(0.0, 0.0) or 0.0
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.inp({'key': '3'}, frames=4)
    click(e, 'tool:Лепить', frames=8)

    def top(c):
        e.call(cmd='camera', pos=[c[0], c[1], z0 + 2200], ang=[89.9, 90])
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
        return lambda p: [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                          cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def bank(name, c):
        e.call(cmd='camera', pos=[c[0] - 640, c[1], z0 + 90], ang=[8, 0])
        e.settle(20)
        e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
        return e.shot(name)

    def steps():
        return e.call(cmd='status').get('undo', 0)

    def water(a, b):
        click(e, 'terrain:water', frames=6)
        n0 = steps()
        e.inp({'move': a}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': b, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)
        return steps() == n0 + 1

    cases = []
    # 1: a pond on flat ground
    P = (0.0, 0.0)
    dry1 = bank('pond_dry', P)
    s = top(P)
    check(water(s((P[0] - 300, P[1] - 300)), s((P[0] + 300, P[1] + 300))), 'pond on flat ground: one undo step')
    cases.append(('pond on flat ground', P, dry1, bank('pond_live', P)))
    # 2: across a trench dug with «Опустить»
    Q = (1400.0, 0.0)
    s = top(Q)
    click(e, 'terrain:brush:lower', frames=4)
    e.inp({'move': s((Q[0], Q[1] - 500))}, {'sleep': 120}, {'press': 'left'},
          *[x for k in range(1, 25) for x in ({'move': s((Q[0], Q[1] - 500 + 1000 * k / 24))}, {'sleep': 120})],
          {'release': 'left'}, {'sleep': 200}, frames=4)
    e.settle(6)
    dry2 = bank('trench_dry', Q)
    s = top(Q)
    check(water(s((Q[0] - 260, Q[1] - 400)), s((Q[0] + 260, Q[1] + 400))), 'water across the trench: one undo step')
    cases.append(('water across a trench', Q, dry2, bank('trench_live', Q)))

    save(e)
    e.call(cmd='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(30)
    for name, c, dry, live in cases:
        again = bank(name.split()[0] + '_reopened', c)
        d_live, d_dry = diff(live, again), diff(dry, again)
        print(f'   {name}: live vs reopened {d_live:.1f}, dry vs reopened {d_dry:.1f}')
        check(d_dry > SEEN, f'{name}: the reopened map shows water where the ground was dry ({d_dry:.1f})')
        check(d_live < SAME, f'{name}: shown right away as it is after reopening ({d_live:.1f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
