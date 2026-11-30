"""«Тропа» on a fresh map of every ground in «Новая карта», through input: three points and «Проложить тропу».
The result, not the click:
  - one undo step «Тропа»;
  - in the saved file, vertices well inside the path changed their blend, vertices well outside did not;
  - on a top-down shot the middle of the path differs in colour from the ground beside it;
  - where the ground cannot take a path texture, the card says why instead of laying nothing silently.
usage: tpn.py [ground ...]   env TER_SCALE, TER_EXE"""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
from PIL import Image, ImageStat

scale = float(os.environ.get('TER_SCALE') or 1)
GROUNDS = sys.argv[1:] or ['grass', 'dirt', 'mud', 'sand', 'rock', 'snow']
WIDTH = 160.0
# colour distance (0..441) the eye reads as a different surface
SEEN = 22.0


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


def blends(path):
    """{(square corner, x, y): (x, y, material, alpha)} of every ground vertex; a square taken to a finer power
    keeps its old vertices, so the keys of the file before a path are all there after it."""
    text = open(path, encoding='utf-8').read()
    out = {}
    for m in re.finditer(r'\n(\t+)side\n\1\{\n(.*?)\n\1\}\n', text, re.S):
        s = m.group(2)
        if 'dispinfo' not in s:
            continue
        p = T.Patch(s)
        mat = re.search(r'"material" "([^"]+)"', s).group(1).upper()
        al = [x for r in T._rows(s, 'alphas') for x in r]
        k = 0
        for r in range(p.n):
            for c in range(p.n):
                x, y, _ = p.pos[r][c]
                out[((p.x0, p.y0), round(x, 1), round(y, 1))] = (round(x, 1), round(y, 1), mat, al[k] if k < len(al) else 0.0)
                k += 1
    return out


def seg_dist(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    t = max(0.0, min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)))
    return math.hypot(a[0] + dx * t - p[0], a[1] + dy * t - p[1])


def run(ground):
    tag = f'tpn_{ground}{int(scale * 10)}'
    maps = W + '/maps'
    shutil.rmtree(maps, ignore_errors=True)
    e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
    try:
        e.settle(5)
        e.call(cmd='new_map', name='тропа', size='small', ground=ground, time='day', dir=maps, force=True)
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
        before = blends(vmf)
        v = e.ui()['view_rect']
        zm = e.ui().get('zoom') or 1
        v = [x * zm for x in v]
        cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

        e.inp({'key': '3'}, frames=4)
        click(e, 'tool:Лепить', frames=8)
        click(e, 'terrain:brush:path', frames=4)
        e.call(cmd='camera', pos=[0, 0, z0 + 2200], ang=[89.9, 90])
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

        pts = [(-600.0, -200.0), (0.0, 60.0), (600.0, 180.0)]
        e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
        e.settle(12)
        shot0 = e.shot('top_before')
        n0 = e.call(cmd='status').get('undo', 0)
        for p in pts:
            e.inp({'move': scr(p)}, {'sleep': 150}, {'click': 'left'}, {'sleep': 120}, frames=6)
        click(e, 'path:apply', frames=8)
        t0 = time.time()
        while time.time() - t0 < 8 and e.call(cmd='status').get('undo', 0) == n0:
            e.settle(3)
        hist = e.call(cmd='history').get('undo') or []
        rep0 = e.call(cmd='disp', op='path') or {}
        changed = (rep0.get('moved') or 0) + (rep0.get('painted') or 0) > 0
        check(e.call(cmd='status').get('undo', 0) == n0 + int(changed) and (not changed or (hist and hist[-1].get('label') == 'Тропа')),
              f'{ground}: one undo step «Тропа» when it changed something, none otherwise')
        rep = e.call(cmd='disp', op='path') or {}
        note = rep.get('note') or tt(e).get('note')
        print(f'   {ground}: moved {rep.get("moved")}, painted {rep.get("painted")}, squares made finer {rep.get("refined")}')
        e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
        e.settle(12)
        shot = e.shot('top')
        print('  ', shot, 'note:', note)
        save(e)
        after = blends(vmf)

        # the laid curve passes through the points; distances to the polyline are close enough well inside/outside
        def d(x, y):
            return min(seg_dist((x, y), pts[i], pts[i + 1]) for i in range(len(pts) - 1))
        both = [(b, after[k]) for k, b in before.items() if k in after]
        check(len(both) == len(before), f'{ground}: every vertex of the file before is still there ({len(both)} of {len(before)})')
        inner = [(b, a) for b, a in both if d(b[0], b[1]) < WIDTH / 2 - 40 and -500 < b[0] < 500]
        outer = [(b, a) for b, a in both if d(b[0], b[1]) > WIDTH / 2 + 120]
        pairs = {m.upper(): (x, y) for m, x, y in e.call(cmd='disp', op='palette')['pairs']}

        def look(mat, al):
            # how much of each texture shows at a vertex; a material the palette does not know is itself
            q = pairs.get(mat)
            if not q:
                return {mat: 1.0}
            w = {}
            w[q[0]] = w.get(q[0], 0.0) + 1 - al / 255
            w[q[1]] = w.get(q[1], 0.0) + al / 255
            return w

        def moved(b, a):
            lb, la = look(*b[2:]), look(*a[2:])
            return max(abs(lb.get(k, 0.0) - la.get(k, 0.0)) for k in set(lb) | set(la))
        painted = sum(1 for b, a in inner if moved(b, a) > 0.25)
        stray = [(b[:2], b[2:], a[2:]) for b, a in outer if moved(b, a) > 0.01]
        can_paint = painted > 0
        if can_paint:
            check(painted >= len(inner) * 0.9, f'{ground}: vertices inside the path took its texture ({painted} of {len(inner)})')
            check(not stray, f'{ground}: ground away from the path looks as it did ({len(stray)} changed: {stray[:2]})')
        else:
            check(bool(note), f'{ground}: nothing painted, and the card says why ({note!r})')

        # what the eye sees: the path's middle against the ground 280 units to each side, on the top-down shot
        img = Image.open(shot).convert('RGB')

        def mean(sp):
            # input points are logical pixels, the shot is physical
            k = img.size[0] / e.window()[0]
            px = [img.getpixel((int(sp[0] * k) + i, int(sp[1] * k) + j)) for i in range(-4, 5) for j in range(-4, 5)]
            return [sum(c[k] for c in px) / len(px) for k in range(3)]
        diffs = []
        for t in (0.3, 0.5, 0.7):
            a, b = (pts[0], pts[1]) if t < 0.5 else (pts[1], pts[2])
            u = (t if t < 0.5 else t - 0.5) * 2
            c = (a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u)
            nx, ny = -(b[1] - a[1]), b[0] - a[0]
            ln = math.hypot(nx, ny)
            nx, ny = nx / ln, ny / ln
            on = mean(scr(c))
            for s in (1, -1):
                off = mean(scr((c[0] + nx * 280 * s, c[1] + ny * 280 * s)))
                diffs.append(math.dist(on, off))
        seen = min(diffs)

        # beside the path, inside the very squares it crossed: the ground must look as before, in colour and in grain
        img0 = Image.open(shot0).convert('RGB')

        def patch(im, sp):
            k = im.size[0] / e.window()[0]
            x, y, r = int(sp[0] * k), int(sp[1] * k), int(14 * k)
            st = ImageStat.Stat(im.crop((x - r, y - r, x + r, y + r)))
            return st.mean, st.stddev
        worst = (0.0, 0.0)
        for t in (0.3, 0.5, 0.7):
            a, b = (pts[0], pts[1]) if t < 0.5 else (pts[1], pts[2])
            u = (t if t < 0.5 else t - 0.5) * 2
            c = (a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u)
            nx, ny = -(b[1] - a[1]), b[0] - a[0]
            ln = math.hypot(nx, ny)
            for s in (1, -1):
                q = scr((c[0] + nx / ln * 240 * s, c[1] + ny / ln * 240 * s))
                (m0, s0), (m1, s1) = patch(img0, q), patch(img, q)
                worst = (max(worst[0], math.dist(m0, m1)), max(worst[1], max(abs(x - y) for x, y in zip(s0, s1))))
        check(worst[0] < 10 and worst[1] < 6, f'{ground}: beside the path the squares it crossed look as before (colour {worst[0]:.1f}, grain {worst[1]:.1f})')
        if can_paint:
            check(seen > SEEN, f'{ground}: the path shows on the ground (colour difference {seen:.0f}, need {SEEN:.0f})')
        else:
            print(f'   {ground}: colour difference {seen:.0f}')
    finally:
        e.stop()


for g in GROUNDS:
    run(g)
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
