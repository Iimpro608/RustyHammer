"""One ground, not a grid of squares: every «Земля» shape tool applied over a corner where four ground squares meet,
through input. After each tool:
  - in the saved file, every point that neighbouring squares share has one height;
  - as drawn (port `disp op:seams`), the shared points have one height and are lit with one normal, so the light
    does not break along the square borders;
  - a tool that only shapes leaves every square's material and alphas as they were;
  - a low side shot of the corner.
usage: tsn.py new|wf     env TER_SCALE for the UI scale, TER_EXE for another build"""
import collections, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
import seams as S

WHERE = sys.argv[1] if len(sys.argv) > 1 else 'new'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tsn_{WHERE}{int(scale * 10)}' + os.environ.get('TER_TAG', '')
# the drawn normals across a border may differ by rounding only
MAX_DEG = 1.0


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


def undo_n(e):
    return e.call(cmd='status').get('undo', 0)


def last_label(e):
    h = e.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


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


def faces(path):
    """{(x0, y0, x1, y1): (material, alphas)} of every flat-based ground square."""
    text = open(path, encoding='utf-8').read()
    out = {}
    for m in re.finditer(r'\n(\t+)side\n\1\{\n(.*?)\n\1\}\n', text, re.S):
        s = m.group(2)
        if 'dispinfo' not in s:
            continue
        p = T.Patch(s)
        if not p.flat:
            continue
        al = tuple(round(x, 2) for r in T._rows(s, 'alphas') for x in r)
        out[(p.x0, p.y0, p.x1, p.y1)] = (re.search(r'"material" "([^"]+)"', s).group(1).upper(), al)
    return out


def file_gap(path, box):
    """Largest height difference between squares at a point they share, inside box; and how many such points."""
    t = T.Terrain(path)
    at = collections.defaultdict(list)
    for i, p in enumerate(t.patches):
        if p.x1 < box[0] or p.x0 > box[2] or p.y1 < box[1] or p.y0 > box[3]:
            continue
        last = p.n - 1
        for r in range(p.n):
            for c in range(p.n):
                if r in (0, last) or c in (0, last):
                    x, y, z = p.pos[r][c]
                    if box[0] <= x <= box[2] and box[1] <= y <= box[3]:
                        at[(round(x * 2), round(y * 2))].append((i, z))
    worst, n = 0.0, 0
    for v in at.values():
        lo = min(z for _, z in v)
        v = [x for x in v if x[1] - lo < 32]
        if len({i for i, _ in v}) < 2:
            continue
        n += 1
        worst = max(worst, max(z for _, z in v) - min(z for _, z in v))
    return worst, n


if WHERE == 'new':
    MAPS = W + '/maps'
    shutil.rmtree(MAPS, ignore_errors=True)
    e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS}, args=('--start',))
else:
    PRI = W + '/pristine'
    for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
        shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
    if os.path.exists(f'{W}/owner_edits.json'):
        os.remove(f'{W}/owner_edits.json')
    e = Ed(tag)
try:
    if WHERE == 'new':
        e.settle(5)
        e.call(cmd='new_map', name='швы', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    VMF = e.call(cmd='app', op='state').get('map')
    tr = T.Terrain(VMF)
    # a corner where four flat-based squares meet, nearest the place to test
    want = (0.0, 0.0) if WHERE == 'new' else (7968.0, -4950.0)
    corners = collections.Counter()
    for p in tr.patches:
        for c in ((p.x0, p.y0), (p.x1, p.y0), (p.x0, p.y1), (p.x1, p.y1)):
            corners[c] += 1
    K = min((c for c, n in corners.items() if n == 4), key=lambda c: math.hypot(c[0] - want[0], c[1] - want[1]))
    BOX = (K[0] - 700, K[1] - 700, K[0] + 700, K[1] + 700)
    z0 = tr.height(*K)
    print('corner', K, 'ground', z0, 'map', VMF)

    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def tool(code):
        if e.ui().get('tool') != 'Terrain':
            e.inp({'key': '3'}, frames=4)
            click(e, 'tool:Лепить', frames=8)
        click(e, f'terrain:brush:{code}', frames=4)

    def map_screen():
        e.call(cmd='camera', pos=[K[0], K[1], z0 + 2600], ang=[89.9, 90])
        e.settle(12)

        def at(sx, sy):
            for _ in range(5):
                e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = tt(e).get('at')
                if p is not None:
                    return p
                e.settle(4)
            raise RuntimeError(f'no ground under {sx:.0f},{sy:.0f}')
        a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
        m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
        det = m[0][0] * m[1][1] - m[0][1] * m[1][0]
        return lambda p: [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                          cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def off(dx, dy):
        return (K[0] + dx, K[1] + dy)

    def stroke(a, b, ms=2000, n=24):
        steps = [{'move': a}, {'sleep': 120}, {'press': 'left'}]
        for k in range(1, n + 1):
            steps += [{'move': [a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n]}, {'sleep': ms // n}]
        steps += [{'release': 'left'}, {'sleep': 150}]
        e.inp(*steps, frames=4)

    def click_at(p):
        e.inp({'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 120}, frames=6)

    before = faces(VMF)

    def measure(name, paints=False):
        save(e)
        gap, n = file_gap(VMF, BOX)
        drawn = e.call(cmd='disp', op='seams', rect=list(BOX))
        check(n > 0 and gap < 0.01, f'{name}: file, one height at each shared point ({n} points, worst {gap:.3f})')
        tj = [g for k, g in S.pairs(VMF, BOX).items() if k[0] == 'tjoint' and g < S.NEAR]
        check(max(tj, default=0.0) < 0.01, f'{name}: file, a finer square\'s points lie on the coarser edge ({len(tj)} points, worst {max(tj, default=0.0):.3f})')
        check(drawn['shared'] > 0 and drawn['max_dz'] < 0.05, f'{name}: drawn, one height at each shared point ({drawn["shared"]}, worst {drawn["max_dz"]:.3f})')
        check(drawn['max_deg'] < MAX_DEG, f'{name}: drawn, one normal across the borders (worst {drawn["max_deg"]:.2f}°, {drawn.get("worst")}; finer against coarser {drawn.get("tjoins")})')
        if not paints:
            now = faces(VMF)
            moved = [k for k in before if k in now and now[k] != before[k]]
            check(not moved, f'{name}: no square changed its texture ({len(moved)} did: {moved[:3]})')
        hz = T.Terrain(VMF).height(*K) or z0
        e.call(cmd='camera', pos=[K[0] - 620, K[1] - 260, hz + 260], ang=[20, 22])
        e.settle(14)
        e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
        e.call(cmd='layers', hide=['trees', 'plants'])
        e.settle(8)
        print(e.shot(f'side_{name}'))
        e.call(cmd='layers', show=['trees', 'plants'])

    def one_step(name, n0):
        t0 = time.time()
        while time.time() - t0 < 8 and undo_n(e) == n0:
            e.settle(3)
        check(undo_n(e) == n0 + 1, f'{name}: one undo step ({last_label(e)})')

    scr = None
    tool('raise')
    scr = map_screen()
    seq = [
        ('Лепить', 'raise', lambda: stroke(scr(off(-350, -250)), scr(off(350, 250)), ms=3600)),
        ('Склон', 'ramp', lambda: (click_at(scr(off(0, 0))), click_at(scr(off(600, -450))))),
        ('Шум', 'noise', lambda: stroke(scr(off(-300, 300)), scr(off(300, -300)))),
        ('Сгладить', 'smooth', lambda: stroke(scr(off(-300, 0)), scr(off(300, 0)))),
        ('Размыть', 'blur', lambda: stroke(scr(off(0, -300)), scr(off(0, 300)), ms=4800)),
        ('Выровнять', 'flatten', lambda: stroke(scr(off(-250, 250)), scr(off(250, -250)))),
        ('Площадка', 'plateau', lambda: stroke(scr(off(150, 150)), scr(off(-150, -150)))),
        ('Штамп', 'stamp', lambda: (click(e, 'terrain:stamp:hill', frames=4), click_at(scr(off(0, 0))))),
    ]
    for name, code, act in seq:
        tool(code)
        e.inp({'move': scr(off(0, 0))}, {'sleep': 100}, frames=3)
        n0 = undo_n(e)
        act()
        one_step(name, n0)
        measure(name)
        scr = map_screen()

    # «Тропа»: paints too, so only the shape and the shading are this check's business
    tool('path')
    n0 = undo_n(e)
    route = (off(-500, -120), off(0, 40), off(500, 140))
    # only power-3 squares go finer; Widows Field is already power 4 here
    coarse = [p for p in T.Terrain(VMF).patches if p.power == 3 and p.x0 <= route[-1][0] + 200 and p.x1 >= route[0][0] - 200
              and p.y0 <= route[-1][1] + 200 and p.y1 >= route[0][1] - 200]
    for p in route:
        click_at(scr(p))
    click(e, 'path:apply', frames=8)
    one_step('Тропа', n0)
    rep = e.call(cmd='disp', op='path') or {}
    if coarse:
        check((rep.get('refined') or 0) > 0 and 'точнее' in (rep.get('note') or ''), f'Тропа: the squares under it went finer, and the card says so ({rep.get("refined")}, {rep.get("note")!r})')
    else:
        check(not rep.get('refined') and 'точнее' not in (rep.get('note') or ''), f'Тропа: the squares under it are fine already and stay so, the card says nothing of it ({rep.get("refined")}, {rep.get("note")!r})')
    measure('Тропа', paints=True)
    before = faces(VMF)
    scr = map_screen()

    tool('erode')
    n0 = undo_n(e)
    click_at(scr(off(0, 0)))
    t0 = time.time()
    while time.time() - t0 < 20 and (tt(e).get('erode_busy') is not None or not tt(e).get('erode_said')):
        e.settle(3)
    print('   erosion:', tt(e).get('erode_said'))
    if undo_n(e) > n0:
        one_step('Обветрить', n0)
        measure('Обветрить')
    else:
        check('нечему' in (tt(e).get('erode_said') or ''), f'«Обветрить» changed nothing and says why: {tt(e).get("erode_said")}')
    scr = map_screen()

    # «Заменить землю»: new ground drawn over the corner, the answer «заменить»
    tool('raise')
    click(e, 'terrain:new', frames=6)
    a, b = scr(off(-380, -380)), scr(off(380, 380))
    n0 = undo_n(e)
    e.inp({'move': a}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': b, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    if click(e, 'terrain_new:replace', frames=10):
        one_step('Заменить землю', n0)
        measure('Заменить землю')
    e.key('Escape', frames=4)

    # B6-05: a wide «Склон» up a hill stamped three times; a square moved earlier used to hide its neighbour's
    # border from the ramp, leaving a straight trench along it (trp.py drives the same recipe through input)
    if WHERE == 'new':
        hill, foot = off(-1100, 1100), off(-1700, 500)
        for _ in range(3):
            e.call(cmd='disp', op='stamp_apply', pos=list(hill), kind='hill', size=389, strength=100)
        save(e)
        # the ramp runs between the ground under its two clicks
        tr1 = T.Terrain(VMF)
        za, zb = tr1.height(*foot) or 0.0, tr1.height(*hill) or 0.0
        rp = e.call(cmd='disp', op='ramp_apply', points=[list(foot), list(hill)], width=832)
        save(e)
        tr2 = T.Terrain(VMF)
        worst, n = 0.0, 0
        ln = math.dist(foot, hill)
        ux, uy = (hill[0] - foot[0]) / ln, (hill[1] - foot[1]) / ln
        for x in range(int(min(foot[0], hill[0])) - 500, int(max(foot[0], hill[0])) + 500, 16):
            for y in range(int(min(foot[1], hill[1])) - 500, int(max(foot[1], hill[1])) + 500, 16):
                px, py = x - foot[0], y - foot[1]
                along, side = px * ux + py * uy, abs(px * uy - py * ux)
                if side > 416 - 96 or along < 96 or along > ln - 96:
                    continue
                h = tr2.height(float(x), float(y))
                if h is None:
                    continue

                n += 1
                worst = max(worst, abs(h - (za + (zb - za) * along / ln)))
        check(rp.get('steps') == 1 and n > 200 and worst < 3.0, f'B6-05: a wide ramp up a tall hill lies on its line ({n} points, worst {worst:.1f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
