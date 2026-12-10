"""Floor, ceiling and roof on walls put up by hand from separate blocks: a rectangle pulled with «Блок», an L of
separate blocks overlapping at the corners, and a house with a slanted wing whose walls differ in height.
Real pointer input on the floor and roof tools; the result is checked against the blocks (the roof covers the
room, stands on every wall top, nothing goes into a wall), then Shift+click, undo, save and open again, and
vbsp++ on the saved map.

    WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> WF_SCALE=1.0 python h26_handbuilt_roof.py
    ... python h26_handbuilt_roof.py owner <owner map copy .vmf>     (the pier house of the owner's map)
"""
import math, os, re, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fixlib as F
from fixlib import check

SCALE = os.environ.get('WF_SCALE', '1.0')
TAG = 's' + SCALE.replace('.', '')
VBSP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows/vbsp++.exe'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'
M = 'BRICK/BRICKWALL001A'


# ------------------------------------------------------------------ geometry of what the editor built

def hull2(pts):
    p = sorted(set((round(x, 3), round(y, 3)) for x, y in pts))
    if len(p) < 3:
        return p
    t = lambda o, a, b: (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    lo, up = [], []
    for q in p:
        while len(lo) >= 2 and t(lo[-2], lo[-1], q) <= 1e-9:
            lo.pop()
        lo.append(q)
    for q in reversed(p):
        while len(up) >= 2 and t(up[-2], up[-1], q) <= 1e-9:
            up.pop()
        up.append(q)
    return lo[:-1] + up[:-1]


def area(p):
    return sum(p[i][0] * p[(i + 1) % len(p)][1] - p[(i + 1) % len(p)][0] * p[i][1] for i in range(len(p))) / 2


def inside(poly, q, m=0.0):
    """Point in a simple polygon (any winding); `m` > 0 also takes points within m of its edges."""
    n, c = len(poly), False
    for i in range(n):
        a, b = poly[i], poly[(i + 1) % n]
        if (a[1] > q[1]) != (b[1] > q[1]) and q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0]:
            c = not c
    if c or m <= 0:
        return c
    return any(seg_d(q, poly[i], poly[(i + 1) % n]) <= m for i in range(n))


def seg_d(q, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    l2 = dx * dx + dy * dy
    t = 0 if l2 < 1e-12 else max(0, min(1, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2))
    return math.hypot(q[0] - a[0] - t * dx, q[1] - a[1] - t * dy)


class Prism:
    """An upright brush (the roof's pieces are): its plan and its underside and top, both planes."""

    def __init__(self, sid, corners):
        self.id = sid
        self.plan = hull2([(c[0], c[1]) for c in corners])
        self.lo_pts = {}
        self.hi_pts = {}
        for c in corners:
            k = (round(c[0], 2), round(c[1], 2))
            self.lo_pts[k] = min(self.lo_pts.get(k, 1e9), c[2])
            self.hi_pts[k] = max(self.hi_pts.get(k, -1e9), c[2])
        self.zlo = min(c[2] for c in corners)
        self.zhi = max(c[2] for c in corners)

    def has(self, q):
        return len(self.plan) >= 3 and inside(self.plan, q)

    def z_at(self, q, top=False):
        """The underside (or the top) over q, from three corners of the plan: they are planes."""
        src = self.hi_pts if top else self.lo_pts
        pts = list(src.items())
        best = None
        for i in range(len(pts)):
            for j in range(i + 1, len(pts)):
                for k in range(j + 1, len(pts)):
                    (a, za), (b, zb), (c, zc) = pts[i], pts[j], pts[k]
                    d = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
                    if abs(d) > 1.0 and (best is None or abs(d) > best[0]):
                        best = (abs(d), a, za, b, zb, c, zc, d)
        if best is None:
            return self.zhi if top else self.zlo
        _, a, za, b, zb, c, zc, d = best
        u = ((q[0] - a[0]) * (c[1] - a[1]) - (q[1] - a[1]) * (c[0] - a[0])) / d
        v = ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / d
        return za + u * (zb - za) + v * (zc - za)


def grid_in(poly, step, margin=0.0):
    xs = [p[0] for p in poly]
    ys = [p[1] for p in poly]
    out = []
    y = min(ys) + step / 2
    while y < max(ys):
        x = min(xs) + step / 2
        while x < max(xs):
            if inside(poly, (x, y)) and all(seg_d((x, y), poly[i], poly[(i + 1) % len(poly)]) >= margin for i in range(len(poly))):
                out.append((x, y))
            x += step
        y += step
    return out


# ------------------------------------------------------------------ the editor

def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def info(e):
    return e.call(cmd='house', op='info')


def corners(e, sid):
    return e.call(cmd='brush', op='corners', brush=sid)['corners']


def tool(e, seg):
    e.key('Escape')
    if e.rect('tool:Стена') is None:
        e.click('group:build', frames=6)
    e.click('tool:Стена', frames=6)
    e.click('seg:' + seg, frames=6)
    e.settle(6)


def hover(e, at):
    """The pointer to a point of the map, with a small move first so the tool sees it come."""
    q = px(e, at)[0]
    e.inp({'move': [q[0] + 9, q[1] + 6]}, {'wait': 3}, {'move': q}, {'wait': 4}, frames=6)
    F.until(lambda: info(e).get('fill') is not None or info(e).get('error'), 6.0, 0.25)
    return q


def parts_of(e, kind):
    return [p for p in info(e)['parts'] if p['kind'] == kind]


def click_build(e, kind, at):
    """Hover, click, wait for the part; returns the new part or None."""
    before = {p['ent'] for p in parts_of(e, kind)}
    u0 = e.status()['undo']
    hover(e, at)
    i = info(e)
    print(f'   {kind} over {at}: fill={i["fill"]} note={i.get("note")!r} error={i["error"]!r}', flush=True)
    print(f'   hint: {i["hint"]}', flush=True)
    LAST_FELT.clear()
    LAST_FELT.update(i.get('felt') or {})
    e.inp({'click': 'left'}, frames=8)
    new = F.until(lambda: [p for p in parts_of(e, kind) if p['ent'] not in before], 10.0, 0.25)
    check(bool(new) and e.status()['undo'] == u0 + 1, f'{kind}: one click builds it as one step (undo {u0} -> {e.status()["undo"]})')
    return new[0] if new else None


LAST_FELT = {}


def look(e, c, d=900, h=900):
    e.call(cmd='camera', pos=[c[0], c[1] - d, h], ang=[45, 90])
    e.settle(8)


def assert_roof(e, label, roof, felt, walls):
    """Covers the room, stands on each wall top, goes into no wall."""
    bs = [Prism(s, corners(e, s)) for s in roof['solids']]
    zb = roof['z']
    pitch = roof['pitch'] if roof['shape'] != 'flat' else 0.0
    tan = math.tan(math.radians(pitch))
    inner = [tuple(p) for p in felt['inner']]
    miss = [q for q in grid_in(inner, 24.0, 2.0) if not any(b.has(q) for b in bs)]
    check(not miss, f'{label}: the roof covers the whole room ({len(miss)} points of it open, first {miss[:3]})')
    for w in walls:
        plan = hull2([(c[0], c[1]) for c in w['corners']])
        top = max(c[2] for c in w['corners'])
        pts = grid_in(plan, 4.0, 0.5)
        lows = []
        for q in pts:
            zs = [b.z_at(q) for b in bs if b.has(q)]
            if zs:
                lows.append((min(zs), q))
        into = [(round(z, 1), q) for z, q in lows if z < top - 0.6]
        check(not into, f'{label}: nothing of the roof goes into block {w["id"]} (top {top}) — {into[:3]}')
        gap = [(round(z - top, 1), q) for z, q in lows if z - top > tan * 64 + 1.0]
        check(lows and not gap, f'{label}: the roof stands on block {w["id"]} ({len(lows)} of {len(pts)} points under it, gaps {gap[:3]})')
    return bs


def wall_blocks(e, ids):
    return [{'id': i, 'corners': corners(e, i)} for i in ids]


def box(e, lo, hi, mat=M):
    return e.call(cmd='brush', op='box', lo=list(lo), hi=list(hi), detail=False, material=mat)['created']


def slab_wall(e, a, b, t, z0, z1, mat=M):
    """A wall block of any direction: a box turned onto the line a–b, `t` thick, centred on it."""
    dx, dy = b[0] - a[0], b[1] - a[1]
    l = math.hypot(dx, dy)
    nx, ny = -dy / l * t / 2, dx / l * t / 2
    pts = [[a[0] - nx, a[1] - ny, z0], [b[0] - nx, b[1] - ny, z0], [b[0] + nx, b[1] + ny, z0], [a[0] + nx, a[1] + ny, z0]]
    r = e.call(cmd='brush', op='outline', **{'from': pts}, dist=z1 - z0, material=mat)
    return r['created']


def drag_block(e, a, b, z):
    """A block pulled with «Блок» from corner a to corner b on the ground."""
    pa, pb = px(e, (a[0], a[1], z), (b[0], b[1], z))
    ids0 = set(e.call(cmd='brush', op='info').get('ids') or [])
    e.call(cmd='brush', op='clear')
    mid = [(pa[0] + pb[0]) / 2, (pa[1] + pb[1]) / 2]
    e.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': mid, 'frames': 6}}, {'move': pb}, {'wait': 4}, {'release': 'left'}, {'wait': 6}, frames=8)
    e.settle(6)
    ids = e.call(cmd='brush', op='info').get('ids') or []
    return [i for i in ids if i not in ids0]


def undo(e):
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def vbsp(vmf, out):
    os.makedirs(out, exist_ok=True)
    dst = os.path.join(out, 'hbroof.vmf')
    shutil.copy2(vmf, dst)
    p = subprocess.run([VBSP, '-game', GAME, '-nodisp4virtualmesh', dst[:-4]], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900, creationflags=0x4000)
    txt = p.stdout.decode('utf-8', 'replace')
    open(os.path.join(out, 'hbroof.vbsp.log'), 'w', encoding='utf-8').write(txt)
    bad = [ln for ln in txt.splitlines() if re.search(r'invalid|bad brush|leak|error|mixed face|\*\*\*', ln, re.I) and 'leaktest' not in ln.lower()]
    leaked = 'LEAKED' in txt.upper() or os.path.exists(dst[:-4] + '.lin')
    return p.returncode, bad, leaked, os.path.exists(dst[:-4] + '.bsp')


# ------------------------------------------------------------------ fresh map

def fresh():
    exe = F.setup({'ui_scale': float(SCALE)})
    e = F.Ed(exe, f'h26_{TAG}', extra_env={'WF_SCALE': SCALE})
    try:
        d = e.new_map('hbroof', size='small')
        e.key('Escape')
        Z = 0.0
        # -------------------------------------------------- a rectangle: four blocks pulled by hand
        look(e, (0, 0), 1100, 1300)
        e.key('Escape')
        if not e.rect('tool:Блок'):
            e.click('group:build', frames=6)
        if not e.rect('tool:Блок') and e.rect('group:more:build'):
            e.click('group:more:build', frames=6)
        e.click('tool:Блок', frames=6)
        e.settle(6)
        look(e, (0, 0), 1100, 1300)
        rect_ids = []
        # the side walls first, then the front and back ones a little short of them, as one lays them by eye
        for a, b in [((-256, -208), (-240, 208)), ((240, -208), (256, 208)), ((-224, -208), (224, -192)), ((-224, 192), (224, 208))]:
            new = drag_block(e, a, b, Z)
            check(len(new) == 1, f'rect: a block pulled {a}..{b}: {new}')
            rect_ids += new
        e.key('Escape')
        e.key('Escape')
        rw = wall_blocks(e, rect_ids)
        for w in rw:
            lo = [min(c[k] for c in w['corners']) for k in range(3)]
            hi = [max(c[k] for c in w['corners']) for k in range(3)]
            print(f'   block {w["id"]}: {lo} .. {hi}')
        look(e, (0, 0), 900, 900)
        print(e.shot('rect_walls'))
        tool(e, 'Пол')
        fl = click_build(e, 'floor', (0, 0, Z))
        felt = dict(LAST_FELT)
        check(felt.get('taken') and sorted(felt['taken']) == sorted(rect_ids) and not felt.get('open'), f'rect: the four pulled blocks are the walls, closed ({felt.get("taken")}, open {felt.get("open")})')
        if fl:
            a = sum(abs(area(p['poly'])) for p in parts_of(e, 'floor'))
            inner = felt.get('inner') or []
            check(abs(a - abs(area(inner))) < 0.02 * abs(area(inner)) + 8, f'rect: the floor fills the room ({a:.0f} of {abs(area(inner)):.0f})')
            check(abs(fl['z'][1] - (Z + 4)) < 0.6, f'rect: the floor stands on the ground ({fl["z"]})')
        print(e.shot('rect_floor'))
        tool(e, 'Крыша')
        e.click('build:roof:1', frames=6)
        roof = click_build(e, 'roof', (0, 0, Z))
        if roof:
            assert_roof(e, 'rect hip', roof, LAST_FELT, rw)
        look(e, (0, 0), 900, 700)
        print(e.shot('rect_roof'))
        # undo takes the roof back in one step, the floor stays
        n_roof = len(parts_of(e, 'roof'))
        undo(e)
        check(len(parts_of(e, 'roof')) == n_roof - 1 and len(parts_of(e, 'floor')) == 1, f'rect: Ctrl+Z takes the roof away, the floor stays')
        tool(e, 'Крыша')
        e.click('build:roof:0', frames=6)
        roof = click_build(e, 'roof', (0, 0, Z))
        if roof:
            check(roof['shape'] == 'gable', f'rect: a gable on four separate blocks ({roof["shape"]})')
            assert_roof(e, 'rect gable', roof, LAST_FELT, rw)
        print(e.shot('rect_gable'))

        # -------------------------------------------------- an L of separate blocks, the corners overlapping
        O = (1400, 0)
        L = [(0, 0), (640, 0), (640, 256), (256, 256), (256, 576), (0, 576)]
        L = [(x + O[0] - 320, y + O[1] - 288) for x, y in L]
        l_ids = []
        for k in range(6):
            a, b = L[k], L[(k + 1) % 6]
            # each block runs 8 past the corner, as one lays them by hand
            dx, dy = b[0] - a[0], b[1] - a[1]
            ln = math.hypot(dx, dy)
            ux, uy = dx / ln, dy / ln
            l_ids += slab_wall(e, (a[0] - ux * 8, a[1] - uy * 8), (b[0] + ux * 8, b[1] + uy * 8), 16, Z, Z + 160)
        e.call(cmd='brush', op='clear')
        lw = wall_blocks(e, l_ids)
        look(e, (O[0], O[1]), 1100, 1100)
        print(e.shot('l_walls'))
        tool(e, 'Пол')
        click_build(e, 'floor', (O[0] - 200, O[1] - 150, Z))
        tool(e, 'Потолок')
        ce = click_build(e, 'ceiling', (O[0] - 200, O[1] - 150, Z))
        if ce:
            check(abs(ce['z'][1] - (Z + 160 - 1)) < 0.6, f'L: the ceiling lies under the wall tops ({ce["z"]})')
            a = sum(abs(area(p['poly'])) for p in parts_of(e, 'ceiling'))
            inner = (LAST_FELT).get('inner') or []
            check(abs(a - abs(area(inner))) < 0.02 * abs(area(inner)) + 8, f'L: the ceiling covers the room ({a:.0f} of {abs(area(inner)):.0f})')
        tool(e, 'Крыша')
        e.click('build:roof:0', frames=6)
        roof = click_build(e, 'roof', (O[0] - 200, O[1] - 150, Z))
        if roof:
            check(roof['shape'] == 'gable' and len(roof['poly']) == 6, f'L: a gable over the L ({roof["shape"]}, {len(roof["poly"])} corners)')
            assert_roof(e, 'L gable', roof, LAST_FELT, lw)
        look(e, (O[0], O[1]), 1000, 800)
        print(e.shot('l_roof'))

        # -------------------------------------------------- a slanted wing, walls of unequal height
        O2 = (0, 1500)
        P = [(-2433, -532), (-2433, -1354), (-2538, -1459), (-2318, -1680), (-2188, -1549), (-1921, -1549), (-1921, -532)]
        cx = sum(p[0] for p in P) / len(P)
        cy = sum(p[1] for p in P) / len(P)
        P = [(x - cx + O2[0], y - cy + O2[1]) for x, y in P]
        a_ids = []
        tops = [146, 146, 146, 120, 146, 146, 170]
        for k in range(7):
            a, b = P[k], P[(k + 1) % 7]
            a_ids += slab_wall(e, a, b, 12, Z, Z + tops[k])
        e.call(cmd='brush', op='clear')
        aw = wall_blocks(e, a_ids)
        mid = (sum(p[0] for p in P[:2] + P[5:]) / 4, sum(p[1] for p in P[:2] + P[5:]) / 4)
        look(e, mid, 1400, 1400)
        print(e.shot('wing_walls'))
        tool(e, 'Пол')
        click_build(e, 'floor', (mid[0], mid[1], Z))
        tool(e, 'Крыша')
        e.click('build:roof:0', frames=6)
        hover(e, (mid[0], mid[1], Z))
        i = info(e)
        check(bool(i.get('note')) and 'на все стороны' in (i.get('note') or ''), f'wing: a gable is not for this outline, and it is said ({i.get("note")!r})')
        check(i.get('felt_lines', 0) > 0, f'wing: the walls taken and the outline are drawn ({i.get("felt_lines")} lines)')
        print(e.shot('wing_preview'))
        # Shift+click on a wall leaves it out: the outline is open there and says so; again, it is back
        wq = px(e, ((P[0][0] + P[1][0]) / 2, (P[0][1] + P[1][1]) / 2, Z + 140))[0]
        e.inp({'key_down': 'Shift'}, {'wait': 2}, {'move': wq}, {'wait': 3}, {'click': 'left'}, {'wait': 2}, {'key_up': 'Shift'}, {'wait': 4}, frames=6)
        i = info(e)
        check(len(i.get('felt_skip') or []) == 1, f'wing: Shift+click took a block out ({i.get("felt_skip")})')
        hover(e, (mid[0], mid[1], Z))
        i = info(e)
        print(e.shot('wing_skip'))
        check((i.get('felt') or {}).get('open') and 'контур замкнут' in (i.get('note') or ''), f'wing: without that wall the outline is open and said ({i.get("note")!r})')
        e.inp({'key_down': 'Shift'}, {'wait': 2}, {'move': wq}, {'wait': 3}, {'click': 'left'}, {'wait': 2}, {'key_up': 'Shift'}, {'wait': 4}, frames=6)
        check(not (info(e).get('felt_skip') or []), 'wing: a second Shift+click puts it back')
        roof = click_build(e, 'roof', (mid[0], mid[1], Z))
        if roof:
            check(roof['shape'] == 'hip' and len(roof['poly']) == 7, f'wing: a hip over the slanted outline ({roof["shape"]}, {len(roof["poly"])} corners)')
            check(abs(roof['z'] - (Z + 170)) < 0.6, f'wing: the roof stands on the highest wall top ({roof["z"]})')
            assert_roof(e, 'wing hip', roof, LAST_FELT, aw)
        look(e, mid, 1300, 900)
        print(e.shot('wing_roof'))

        # -------------------------------------------------- save, open again, the same parts
        before = sorted((p['kind'], len(p.get('solids') or [])) for p in info(e)['parts'])
        vmf = d + '/hbroof.vmf'
        e.call(cmd='save', path=vmf)
        F.until(lambda: os.path.exists(vmf), 20.0)
        time.sleep(1.0)
        e.call(cmd='open', path=vmf, force=True)
        e.wait_loaded()
        e.settle(10)
        after = sorted((p['kind'], len(p.get('solids') or [])) for p in info(e)['parts'])
        check(before == after, f'save and open again: the same parts ({len(before)} -> {len(after)})')
        look(e, mid, 1300, 900)
        print(e.shot('reopened'))
    finally:
        e.stop()
    rc, bad, leaked, bsp = vbsp(vmf, F.SB + '/vbsp_' + TAG)
    check(bsp and not bad and not leaked, f'vbsp++: bsp {bsp}, leak {leaked}, complaints {bad[:5]}')


# ------------------------------------------------------------------ the owner's pier house, on a copy

def owner(src):
    exe = F.setup({'ui_scale': float(SCALE)})
    m = F.SB + '/maps/owner.vmf'
    shutil.copy2(src, m)
    base = os.path.dirname(src)
    for extra in ('owner.packs.json',):
        if os.path.exists(os.path.join(base, extra)):
            shutil.copy2(os.path.join(base, extra), F.SB + '/maps/' + extra)
    if os.path.isdir(os.path.join(base, 'content')):
        shutil.copytree(os.path.join(base, 'content'), F.SB + '/maps/content', dirs_exist_ok=True)
    e = F.Ed(exe, f'h26own_{TAG}', args=(m,), extra_env={'WF_SCALE': SCALE})
    try:
        e.wait_loaded()
        e.settle(10)
        for name, at in [('main', (-2150, -1000, 18)), ('wing', (-2350, -1500, 18))]:
            e.call(cmd='camera', pos=[at[0] + 300, at[1] - 1300, 1300], ang=[45, 100])
            e.settle(10)
            tool(e, 'Крыша')
            e.click('build:roof:1', frames=6)
            hover(e, at)
            i = info(e)
            felt = i.get('felt') or {}
            print(f'   [{name}] felt taken {len(felt.get("taken") or [])}, inner {len(felt.get("inner") or [])} corners, open {felt.get("open")}, doors {felt.get("doors")}, note {i.get("note")!r}, error {i.get("error")!r}')
            check(i.get('fill') is not None, f'owner {name}: the roof tool sees the pier house ({i.get("error")!r})')
            print(e.shot(f'{name}_preview'))
            if name == 'main':
                roof = click_build(e, 'roof', at)
                if roof:
                    ws = wall_blocks(e, [t for t in felt.get('taken') or []][:40])
                    assert_roof(e, 'owner hip', roof, LAST_FELT, ws)
                    print(e.shot('main_roof'))
                    e.call(cmd='camera', pos=[-2700, -2300, 700], ang=[25, 45])
                    e.settle(10)
                    print(e.shot('main_roof_low'))
                    undo(e)
                    check(not parts_of(e, 'roof') or roof['ent'] not in {p['ent'] for p in parts_of(e, 'roof')}, 'owner: Ctrl+Z takes it back')
    finally:
        e.stop()


if __name__ == '__main__':
    if len(sys.argv) > 2 and sys.argv[1] == 'owner':
        owner(sys.argv[2])
    else:
        fresh()
    F.finish()
