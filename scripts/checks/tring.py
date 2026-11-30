"""The «Рельеф» brush ring can be seen on any ground: a fresh map of grass, rock and snow, the brush held still over
the middle, a top-down and a low shot with the ring and without it (cursor off the view). Measured on the image:
along rays from the brush centre, how far the brightest change the ring makes stands out from the ground there
(0..255 in luminance). The outer ring must stand out at nearly every angle, the dashed inner one on its dashes.
usage: tring.py [ground ...]   env TER_SCALE for the UI scale, TER_EXE for another build, TER_TAG for the shot names"""
import math, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
from PIL import Image
import numpy as np

scale = float(os.environ.get('TER_SCALE') or 1)
GROUNDS = sys.argv[1:] or ['grass', 'rock', 'snow']
# a line that changes the ground by this much in luminance is plain to see on a still picture
OUTER_MIN = 70.0
INNER_MIN = 45.0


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


def lum(px):
    return 0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]


def run(ground):
    tag = f'tring_{ground}{int(scale * 100)}' + os.environ.get('TER_TAG', '')
    maps = W + '/maps'
    shutil.rmtree(maps, ignore_errors=True)
    e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
    out = {}
    try:
        e.settle(5)
        e.call(cmd='new_map', name='кольцо', size='small', ground=ground, time='day', dir=maps, force=True)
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
        click(e, 'terrain:brush:raise', frames=4)

        for view, cam in (('top', ([0, 0, z0 + 1500], [89.9, 90])), ('low', ([0, -1300, z0 + 520], [20, 90]))):
            e.call(cmd='camera', pos=cam[0], ang=cam[1])
            e.settle(12)

            def at(sx, sy):
                for _ in range(5):
                    e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                    p = tt(e).get('at')
                    if p is not None:
                        return p
                    e.settle(4)
                raise RuntimeError('no ground under the cursor')
            c = at(cx, cy)
            r = tt(e)['radius']
            # ground -> screen: a homography fitted to four more hovers (the new map's ground is flat), so the low
            # view's perspective is taken into account
            scr_pts = [(cx - 150, cy - 90), (cx + 150, cy - 90), (cx + 150, cy + 90), (cx - 150, cy + 90)]
            gnd = [at(*q) for q in scr_pts]
            Am, bv = [], []
            for (X, Y, _), (u, w) in zip(gnd, scr_pts):
                Am.append([X, Y, 1, 0, 0, 0, -u * X, -u * Y])
                bv.append(u)
                Am.append([0, 0, 0, X, Y, 1, -w * X, -w * Y])
                bv.append(w)
            hm = list(np.linalg.solve(np.array(Am), np.array(bv))) + [1.0]

            def scr(p):
                d = hm[6] * p[0] + hm[7] * p[1] + 1.0
                return ((hm[0] * p[0] + hm[1] * p[1] + hm[2]) / d, (hm[3] * p[0] + hm[4] * p[1] + hm[5]) / d)
            q = scr(c)
            check(math.hypot(q[0] - cx, q[1] - cy) < 6, f'{ground} {view}: the fitted view puts the brush centre where the cursor is ({q[0] - cx:.1f}, {q[1] - cy:.1f})')
            e.inp({'move': [cx, cy]}, {'sleep': 150}, frames=6)
            e.settle(10)
            ring = e.shot(f'{view}_ring')
            e.inp({'move': [v[0] + 4, v[1] + 4]}, {'sleep': 150}, frames=6)
            e.settle(10)
            bare = e.shot(f'{view}_bare')
            print('  ', ring)
            A, B = Image.open(bare).convert('RGB'), Image.open(ring).convert('RGB')
            k = A.size[0] / e.window()[0]
            W_, H_ = A.size

            def signal(p, lo, hi):
                """Largest luminance change the ring makes along the ray from the centre through ground point
                directions, between `lo` and `hi` of the radius."""
                best = 0.0
                n = 40
                for j in range(n + 1):
                    f = lo + (hi - lo) * j / n
                    s = scr((c[0] + (p[0] - c[0]) * f, c[1] + (p[1] - c[1]) * f))
                    x, y = int(s[0] * k), int(s[1] * k)
                    if not (0 <= x < W_ and 0 <= y < H_):
                        continue
                    best = max(best, abs(lum(B.getpixel((x, y))) - lum(A.getpixel((x, y)))))
                return best
            outer, inner = [], []
            for deg in range(0, 360, 5):
                p = (c[0] + r * math.cos(math.radians(deg)), c[1] + r * math.sin(math.radians(deg)))
                s = scr(p)
                if not (v[0] + 10 < s[0] < v[2] - 10 and v[1] + 10 < s[1] < v[3] - 10):
                    continue
                outer.append(signal(p, 0.9, 1.1))
                # the inner ring is dashed, 5° on and 5° off: each ray looks to both sides for its dash
                inner.append(max(signal((c[0] + r * math.cos(math.radians(deg + o)), c[1] + r * math.sin(math.radians(deg + o))), 0.3, 0.8) for o in (-2.5, 0.0, 2.5)))
            outer.sort()
            inner.sort()
            o10 = outer[len(outer) // 10] if outer else 0
            i60 = inner[len(inner) // 10] if inner else 0
            ground_l = sum(lum(A.getpixel((int(x * k), int(y * k)))) for x, y in [scr((c[0] + r * 0.6, c[1])), scr((c[0], c[1] + r * 0.6)), scr((c[0] - r * 0.6, c[1]))]) / 3
            print(f'   {ground} {view}: ground luminance {ground_l:.0f}; outer ring stands out by {o10:.0f} (worst tenth), inner by {i60:.0f} (worst tenth); {len(outer)} rays')
            out[view] = (o10, i60, ground_l)
            check(o10 >= OUTER_MIN, f'{ground} {view}: the ring stands out from the ground by {o10:.0f} (need {OUTER_MIN:.0f})')
            check(i60 >= INNER_MIN, f'{ground} {view}: the inner ring by {i60:.0f} (need {INNER_MIN:.0f})')
    finally:
        e.stop()
    return out


res = {g: run(g) for g in GROUNDS}
print('summary', res)
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
