"""«Авто-краска» next to a painted patch (B6-08), through input on a fresh Grass map: a green patch painted, raised into
a mound, then one «Авто-краска» click near its edge. Outside the brush circle every vertex shows what it showed
before, in its textures and their mix: no change runs on to a square's border. Heights and paint from the saved file.
usage: tap.py   env TER_SCALE, TER_EXE"""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T


def blends(path):
    """{(square corner, x, y): (x, y, material, alpha)} of every ground vertex."""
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

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tap_{int(scale * 10)}'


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
    e.call(cmd='new_map', name='краска', size='small', ground='grass', time='day', dir=maps, force=True)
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
    click(e, 'tool:Красить', frames=8)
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

    # a green patch: three strokes of «земля зелёная»
    names = tt(e).get('swatches') or []
    green = next((i for i, (_, n) in enumerate(names) if 'зелён' in n.lower()), 0)
    click(e, f'paint:swatch:{green}', frames=6)
    for y in (-150.0, 0.0, 150.0):
        stroke((-350.0, y), (350.0, y), 2.0)
    # raised into a mound
    click(e, 'tool:Лепить', frames=8)
    click(e, 'terrain:brush:raise', frames=4)
    for y in (-100.0, 0.0, 100.0, 0.0):
        stroke((-300.0, y), (300.0, y), 2.0)
    save(e)
    before = blends(vmf)
    pal = {p[0].upper(): (p[1], p[2]) for p in (e.call(cmd='disp', op='palette').get('pairs') or [])}
    e.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    e.settle(10)
    shot0 = e.shot(f'{tag}_before')
    rects0 = rects(e)

    # one «Авто-краска» click near the patch's edge
    click(e, 'terrain:brush:auto', frames=6)
    C = (330.0, 120.0)
    e.inp({'move': scr(C)}, {'sleep': 300}, {'move': [scr(C)[0] + 1, scr(C)[1]]}, {'sleep': 300}, frames=6)
    r = tt(e).get('radius') or 256.0
    n0 = steps()
    e.inp({'click': 'left'}, {'sleep': 200}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 8 and steps() == n0:
        e.settle(3)
    check(steps() == n0 + 1, f'the click paints, one undo step ({tt(e).get("auto_said")})')
    save(e)
    after = blends(vmf)
    e.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    e.settle(10)
    shot1 = e.shot(f'{tag}_auto')
    # panels over the view (the tool row shows the other tool) are not the ground
    area = (v[2] - v[0]) * (v[3] - v[1])
    over = [[x * zm for x in q] for q in list(rects(e).values()) + list(rects0.values()) if (q[2] - q[0]) * (q[3] - q[1]) * zm * zm < area / 2]
    row = [q for k, q in rects0.items() if k.startswith('tool:')]
    if row:
        over.append([min(q[0] for q in row) * zm - 16, min(q[1] for q in row) * zm - 16, max(q[2] for q in row) * zm + 16, max(q[3] for q in row) * zm + 16])
    print(shot0, shot1, sep='\n')

    def look(mat, a):
        ta, tb = pal.get(mat, (mat + ':a', mat + ':b'))
        w = {ta: 1 - a / 255, tb: a / 255}
        return {k: x for k, x in w.items() if x > 1e-3}

    worst, where, inside_changed = 0.0, None, 0
    for k, (x, y, mat, a) in before.items():
        if k not in after:
            continue
        _, _, mat2, a2 = after[k]
        l1, l2 = look(mat, a), look(mat2, a2)
        d = max(abs(l1.get(t, 0) - l2.get(t, 0)) for t in set(l1) | set(l2)) * 255
        if math.hypot(x - C[0], y - C[1]) > r + 1:
            if d > worst:
                worst, where = d, (x, y, mat, round(a), mat2, round(a2))
        elif d > 3:
            inside_changed += 1
    swapped = {k[0] for k in before if k in after and after[k][2] != before[k][2]}
    mixed = sum(1 for k, (x, y, mat, a) in before.items() if k[0] in swapped and 8 < a < 247 and math.hypot(x - C[0], y - C[1]) > r + 1)
    print(f'   squares that took another blend: {len(swapped)}; their vertices outside the circle showing both textures: {mixed}')
    print(f'   brush radius {r:.0f}; inside changed {inside_changed} vertices; outside worst {worst:.1f}/255 at {where}')
    check(inside_changed > 0, f'inside the circle the paint changed ({inside_changed} vertices)')
    check(worst < 3, f'outside the circle every vertex shows what it did (worst {worst:.1f}/255 at {where})')

    # and on screen: away from the circle the picture is the same. The view rect and shots are in the window's
    # pixels, input and the circle in its points
    from PIL import Image
    i0, i1 = Image.open(shot0).convert('RGB'), Image.open(shot1).convert('RGB')
    cs = [x * zm for x in scr(C)]
    rs = math.dist(scr((C[0] + r, C[1])), scr(C)) * zm
    bad = []
    for gx in range(int(v[0]) + 20, int(v[2]) - 44, 24):
        for gy in range(int(v[1]) + 20, int(v[3]) - 44, 24):
            if math.dist((gx + 12, gy + 12), cs) < rs * 1.15 + 24:
                continue
            box = (gx, gy, gx + 24, gy + 24)
            if any(q[0] < box[2] and box[0] < q[2] and q[1] < box[3] and box[1] < q[3] for q in over):
                continue
            pa, pb = list(i0.crop(box).getdata()), list(i1.crop(box).getdata())
            d = sum(abs(p[c] - q[c]) for p, q in zip(pa, pb) for c in range(3)) / (3 * len(pa))
            # the tester's squares differed by 20 and more; a square that took the other blend shows its own grass,
            # a shade apart along its border
            if d > 8:
                bad.append((gx, gy, round(d, 1)))
    print(f'   on screen outside the circle: {len(bad)} cells changed {bad[:6]}')
    check(not bad, f'on screen, outside the circle nothing changed ({len(bad)} cells)')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
