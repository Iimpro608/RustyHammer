"""Openings in roof slopes and the ladder hatch, by real input on the sbhouse test map:
- a room under a gable roof put on by a click;
- «Окно в крыше» and «Люк» clicked onto the south slope, «Слуховое окно» (each ready size tried) onto the
  north one; Ctrl+Z / Ctrl+Y one step each;
- the window dragged along the roof and the hatch taken away with Delete, one undo step each;
- «Люк с лестницей» clicked onto the ceiling from inside the room, Delete and Ctrl+Z;
- the roof's pitch changed in «Править» and a wall moved by its arrow: the openings stay where they were;
- saved: every roof brush makes its faces, no corner of a drawn face sits on another's edge, each opening
  is a clear shaft through its slope (only glass in a window), the slope round it is covered once, the dormer
  stands on the slope and its roof runs into it; the ladder stands in the hole from the floor to over the
  ceiling, with its func_useableladder from floor to ceiling top and two step-off points;
- reopened as saved; re-saved after an undo the file is the same byte for byte, and after a change elsewhere
  the roof's and the ladder's text is unchanged;
- Alt sets the height of a wall and of a room's walls by the mouse, Esc gives it back, one undo step;
- draft compile with vbsp++: nothing reported; the ladder entities are in the BSP.
Frames from outside and from inside the attic: sbhouse/shots/h20_*.png
usage: h20_roof_openings.py"""
import math, os, re, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F

tag = 'h20'
MAP = f'{W}/maps/{tag}.vmf'
# a copy of the saved house for the brush tool's copy, mirror and move
DMAP = f'{W}/maps/{tag}_d.vmf'
# the roof without openings again, for each ready dormer on a gable and a hip roof
EMAP = f'{W}/maps/{tag}_e.vmf'
# the map the editor has open
CUR = [MAP]
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = None
A, B = (-256, 64), (192, 384)
MID = ((A[0] + B[0]) / 2, (A[1] + B[1]) / 2)
GLASS = 'GLASS/GLASSWINDOW007A'
BASE_TJ = set()


def info():
    return ed.house(op='info')


def parts(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def roof():
    rs = parts('roof')
    return rs[0] if rs else None


def ceiling():
    cs = [c for c in parts('ceiling') if A[0] < c['poly'][0][0] + 1 and c['poly'][0][0] - 1 < B[0]]
    return cs[0] if cs else None


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def save(copy=None):
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    ok = not ed.call(cmd='status')['unsaved']
    time.sleep(0.5)
    if copy:
        shutil.copy2(CUR[0], copy)
    return ok


def tool():
    if ed.rect('seg:Проём') is None:
        ed.click('group:build') if ed.rect('tool:Стена') is None else None
        ed.click('tool:Стена')


def holes():
    r = roof()
    return r['holes'] if r else []


def light_mode():
    return (ed.call(cmd='status').get('light') or {}).get('mode') or ''


def light_view(game):
    """The view's light by the switch in its corner: the map's own (game) or the even one; waits for it."""
    if game and ed.rect('daylight:offer_yes') is not None:
        ed.click('daylight:offer_yes')
    elif game != light_mode().startswith('Как в игре'):
        r = ed.rect('daylight:switch')
        if r:
            ed.inp({'move': [r[0] + (r[2] - r[0]) * (0.75 if game else 0.25), (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=8)
    t0 = time.time()
    while time.time() - t0 < 120 and (game != light_mode().startswith('Как в игре') or (ed.call(cmd='status').get('light') or {}).get('busy')):
        time.sleep(0.5)
    ed.settle(10)
    time.sleep(1.0)
    return light_mode()


def tjunc_edges(vmf):
    """vbsp's own count of edges it added to mend t-junctions over the whole map, and whether the compile was clean."""
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), vmf], capture_output=True, text=True, errors='replace', env={**os.environ, 'HV_TJUNC': '1'})
    m = re.search(r'^tjunc edges (\d+)', r.stdout, re.M)
    return (int(m.group(1)) if m else None), r.returncode == 0, r.stdout


def bsp_splits(bsp):
    """Corners of compiled faces lying on the line between their neighbours: where vbsp split a face's edge
    to mend a t-junction, as (point, face normal)."""
    import struct
    b = open(bsp, 'rb').read()

    def lump(i):
        ofs, ln = struct.unpack_from('<ii', b, 8 + i * 16)
        return b[ofs:ofs + ln]
    vl, el, sl, pl, fl = lump(3), lump(12), lump(13), lump(1), lump(7)
    verts = [struct.unpack_from('<3f', vl, i) for i in range(0, len(vl), 12)]
    edges = [struct.unpack_from('<2H', el, i) for i in range(0, len(el), 4)]
    surf = [struct.unpack_from('<i', sl, i)[0] for i in range(0, len(sl), 4)]
    planes = [struct.unpack_from('<3f', pl, i) for i in range(0, len(pl), 20)]
    out = set()
    for i in range(0, len(fl), 56):
        pn, side, _, first, num = struct.unpack_from('<HBBih', fl, i)
        vs = [verts[edges[e][0]] if e >= 0 else verts[edges[-e][1]] for e in surf[first:first + num]]
        for k in range(num):
            a, p, c = vs[k - 1], vs[k], vs[(k + 1) % num]
            ab = [p[j] - a[j] for j in range(3)]
            bc = [c[j] - p[j] for j in range(3)]
            cr = [ab[1] * bc[2] - ab[2] * bc[1], ab[2] * bc[0] - ab[0] * bc[2], ab[0] * bc[1] - ab[1] * bc[0]]
            la, lb = math.sqrt(sum(x * x for x in ab)), math.sqrt(sum(x * x for x in bc))
            if la > 1e-3 and lb > 1e-3 and math.sqrt(sum(x * x for x in cr)) / (la * lb) < 3e-2:
                n = planes[pn]
                out.add((tuple(round(x, 1) for x in p), tuple(round(-x if side else x, 2) + 0.0 for x in n)))
    return out


def top_z(pl, p):
    c, gx, gy = pl['top']
    return c + gx * p[0] + gy * p[1]


def hover(p3, frames=6):
    ed.inp({'move': px(p3)[0]}, {'wait': 4}, frames=frames)


def click3(p3, frames=12):
    hover(p3)
    ed.inp({'click': 'left'}, frames=frames)
    ed.settle(8)


def slope_point(x, south, up):
    """A point `up` units (in plan) up the south or north slope from the eave, at about its top."""
    r = roof()
    tan = math.tan(math.radians(r['pitch']))
    ys = [q[1] for q in r['poly']]
    y0, y1 = min(ys), max(ys)
    y = y0 + up if south else y1 - up
    return (x, y, r['z'] + up * tan + r['thick'])


# geometry of the saved brushes

def column(solids, x, y):
    """[(z low, z high, solid)] where the vertical line through (x, y) runs inside each solid."""
    out = []
    for so in solids:
        lo, hi = -1e9, 1e9
        ok = True
        for s in so['sides']:
            n, d = s['n'], s['d']
            r = d - n[0] * x - n[1] * y
            if abs(n[2]) < 1e-9:
                if r < 1e-6:
                    ok = False
                    break
            elif n[2] > 0:
                hi = min(hi, r / n[2])
            else:
                lo = max(lo, r / n[2])
        if ok and hi - lo > 1e-3:
            out.append((lo, hi, so))
    return out


def lo_normal(so, x, y):
    """The unit normal of the face a solid's bottom lies on under (x, y)."""
    best = None
    for s in so['sides']:
        n, d = s['n'], s['d']
        if n[2] < -1e-9:
            z = (d - n[0] * x - n[1] * y) / n[2]
            if best is None or z > best[0]:
                best = (z, n)
    if not best:
        return None
    ln = math.sqrt(sum(v * v for v in best[1]))
    return [v / ln for v in best[1]]


def in_poly(poly, p):
    n = len(poly)
    s = [(poly[(i + 1) % n][0] - poly[i][0]) * (p[1] - poly[i][1]) - (poly[(i + 1) % n][1] - poly[i][1]) * (p[0] - poly[i][0]) for i in range(n)]
    return all(v > 0 for v in s) or all(v < 0 for v in s)


def shrunk(poly, by):
    c = [sum(p[0] for p in poly) / len(poly), sum(p[1] for p in poly) / len(poly)]
    out = []
    for p in poly:
        d = math.hypot(p[0] - c[0], p[1] - c[1])
        k = max(0.0, (d - by) / d) if d > 1e-9 else 0.0
        out.append([c[0] + (p[0] - c[0]) * k, c[1] + (p[1] - c[1]) * k])
    return out


def grid_in(poly, step):
    xs, ys = [p[0] for p in poly], [p[1] for p in poly]
    out = []
    x = min(xs) + step / 2
    while x < max(xs):
        y = min(ys) + step / 2
        while y < max(ys):
            if in_poly(poly, (x, y)):
                out.append((x, y))
            y += step
        x += step
    return out


def ring_out(poly, by, n=6):
    """Points `by` outside each edge of convex `poly`, n per edge."""
    c = [sum(p[0] for p in poly) / len(poly), sum(p[1] for p in poly) / len(poly)]
    out = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        e = [b[0] - a[0], b[1] - a[1]]
        ln = math.hypot(*e)
        nrm = [e[1] / ln, -e[0] / ln]
        mid = [(a[0] + b[0]) / 2 - c[0], (a[1] + b[1]) / 2 - c[1]]
        if nrm[0] * mid[0] + nrm[1] * mid[1] < 0:
            nrm = [-nrm[0], -nrm[1]]
        for k in range(1, n + 1):
            t = k / (n + 1)
            out.append((a[0] + e[0] * t + nrm[0] * by, a[1] + e[1] * t + nrm[1] * by))
    return out


def brushes_by_id(text):
    return {s['id']: s for kv, sols in F.parse(text) for s in sols}


def entities(text):
    return [kv for kv, sols in F.parse(text)]


def ents_of(cls):
    out = []
    for x in ed.call(cmd='list', **{'class': cls}, limit=200)['entities']:
        out.append({k: v for k, v in ed.call(cmd='io', op='get', ent=x['id'])['kv']})
    return out


def lad_check(label, n=1):
    """Each ceiling ladder has its own climbing entities where its recipe puts them: the climb starts in its
    hole on the floor, both step-off points name it, no two share a key."""
    cs = [c for c in parts('ceiling') if c['ladders']]
    lads = [e for e in ents_of('func_useableladder') if 'rh_hatch' in e]
    dis = [e for e in ents_of('info_ladder_dismount') if 'rh_hatch' in e]
    tags = [e['rh_hatch'] for e in lads + dis]
    bad = []
    for c in cs:
        for l in c['ladders']:
            hole = c['holes'][l['hole']]
            mine = [e for e in lads if in_poly(hole, [float(v) for v in e['point0'].split()][:2]) and abs(float(e['point0'].split()[2]) - l['z0']) < 1.5]
            if len(mine) != 1:
                bad.append(('no ladder in its hole', [p for p in hole][:2]))
                continue
            name = mine[0].get('targetname')
            if sum(1 for d in dis if d.get('target') == name) != 2:
                bad.append(('step-offs', name))
    check(len(cs) == n and len(lads) == n and len(dis) == 2 * n and len(set(tags)) == len(tags) and not bad,
          f'{label}: {len(cs)} ceiling ladders, {len(lads)} climbing entities, {len(dis)} step-offs, keys unique {len(set(tags)) == len(tags)}, {bad}')

def on_opening_lines(p, r):
    """Whether plan point `p` lies on the line of a side of a placed opening of `r`, or on the foot of a dormer's
    wall. The slope is cut only along its openings' sides, and a dormer's walls stand on whole pieces, so only
    there may a corner stand on the middle of a neighbour's edge (a cut ending on the ridge or a hip, the
    corners of the walls' feet); vbsp mends those."""
    for h in r['holes']:
        pl = h['placed']
        if not pl:
            continue
        for ring, endless in ((pl['hole'], True), (pl.get('stand') or [], False)):
            for i in range(len(ring)):
                a, b = ring[i], ring[(i + 1) % len(ring)]
                d = (b[0] - a[0], b[1] - a[1])
                ll = math.hypot(*d)
                if ll < 1e-6:
                    continue
                t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / ll
                off = abs((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]) / ll
                if off < 0.1 and (endless or -0.1 < t < ll + 0.1):
                    return True
    return False


def judge_roof(label, text, r, cut=True, base=BASE_TJ):
    """Assertions on the saved roof `r` (from info) and its brushes in `text`; `base`: the t-junction points of
    the same roof without openings."""
    bs = brushes_by_id(text)
    sol = [bs[i] for i in r['solids'] if i in bs]
    check(len(sol) == len(r['solids']), f'{label}: all {len(r["solids"])} roof brushes are in the file: {len(sol)}')
    bad = [s['id'] for s in sol if not F.valid(s)]
    check(not bad, f'{label}: every side of every roof brush makes a face: {bad}')
    # corners of drawn faces on another's edge (t-junctions) that the roof without openings does not have: only
    # on an opening's own lines and the feet of a dormer's walls; a dormer's own pieces meet corner to corner
    dormer_feet = [shrunk(h['placed']['foot'], -1.0) for h in r['holes'] if h['placed'] and h['kind'] == 'dormer']
    of_dormer = lambda so: all(any(in_poly(f, p) for f in dormer_feet) for fc in F.faces(so) for p in fc)
    tj = {}
    seen = F.seen_faces(sol)
    for fi, (si, s, f) in enumerate(seen):
        for e in range(len(f)):
            a, b = f[e], f[(e + 1) % len(f)]
            for gi, (sj, _, g) in enumerate(seen):
                if gi != fi:
                    for v in g:
                        if F.seg_dist(v, a, b) < 0.01 and F.seg_dist(v, a, a) > 0.01 and F.seg_dist(v, b, b) > 0.01:
                            k = tuple(round(c, 1) for c in v)
                            if k not in base:
                                tj.setdefault(k, set()).update({si, sj})
    stray = [k for k in tj if not on_opening_lines(k, r)]
    check(not stray, f'{label}: a corner on the middle of an edge only on the lines of an opening or the feet of dormer walls: {stray[:6]} ({len(tj)} there)')
    inner = [k for k, ss in tj.items() if all(of_dormer(sol[i]) for i in ss) and not on_opening_lines(k, r)]
    if dormer_feet:
        check(not inner, f'{label}: the pieces of the dormer meet each other corner to corner: {inner[:8]}')
    th = r['thick'] / math.cos(math.radians(r['pitch']))
    placed = [h for h in r['holes'] if h['placed']]
    for k, h in enumerate(placed):
        pl = h['placed']
        hole = pl['hole']
        mid = (pl['c'][0], pl['c'][1])
        # the opening is in its slope: all of it on the slope's side of the ridge, inside the outline
        ys = [q[1] for q in r['poly']]
        ridge = (min(ys) + max(ys)) / 2
        side_ok = all((q[1] - ridge) * (mid[1] - ridge) > 0 for q in pl['foot'])
        # what stands on the slope is inside the walls; a dormer's own eaves may reach over the roof's
        stand = shrunk(pl.get('stand') or pl['foot'], 0.5)
        out_pts = [[round(c, 1) for c in q] for q in stand if not in_poly(r['poly'], q)]
        inside = not out_pts
        check(side_ok and inside, f'{label}: {h["kind"]} lies within its slope, off the ridge: {side_ok} {inside} {out_pts}')
        # a shaft through the slope: nothing but glass in a window, nothing at all in a hatch or a dormer
        pts = grid_in(shrunk(hole, 1.0), 6.0)
        blocked = []
        for p in pts:
            zt = top_z(pl, p)
            for lo, hi, so in column(sol, *p):
                if hi > zt - th + 0.05 and lo < zt - 0.05:
                    mats = {s['mat'] for s in so['sides']}
                    if not (h['kind'] == 'window' and mats <= {GLASS, F.NODRAW}):
                        blocked.append((round(p[0], 1), round(p[1], 1), round(lo, 1), round(hi, 1)))
        check(pts and not blocked, f'{label}: {h["kind"]} goes through its slope at {len(pts)} points: blocked at {blocked[:4]}')
        if h['kind'] == 'window':
            glass = [p for p in pts if any({s['mat'] for s in so['sides']} <= {GLASS, F.NODRAW} and abs(hi - top_z(pl, p)) < 0.1 for lo, hi, so in column(sol, *p))]
            check(len(glass) == len(pts), f'{label}: a pane fills the window flush with the slope: {len(glass)}/{len(pts)}')
        # round it the slope is whole: just outside the hole, one slope brush covers the band, once
        if h['kind'] != 'dormer':
            wrong = []
            for p in ring_out(hole, 1.5):
                zt = top_z(pl, p)
                hits = [(lo, hi) for lo, hi, so in column(sol, *p) if hi > zt - th + 0.05 and lo < zt - 0.05]
                if len(hits) != 1 or abs(hits[0][1] - zt) > 0.1 or abs(hits[0][0] - (zt - th)) > 0.1:
                    wrong.append((round(p[0], 1), round(p[1], 1), [(round(a, 1), round(b, 1)) for a, b in hits]))
            check(not wrong, f'{label}: the slope round the {h["kind"]} is whole, once, flush: {wrong[:3]}')
        else:
            # the cheeks stand on the slope's top, no gap, no overlap; the front too
            u, v = pl['top'][1:], None
            g = pl['top'][1:]
            gl = math.hypot(*g)
            vdir = [g[0] / gl, g[1] / gl]
            udir = [vdir[1], -vdir[0]]
            bad = []
            # sample on the cheeks: 4 inside the foot's long sides, past the front
            fx = [q[0] for q in hole]
            hw_in = max(abs((q[0] - mid[0]) * udir[0] + (q[1] - mid[1]) * udir[1]) for q in hole)
            for sgn in (-1, 1):
                for t in (0.3, 0.5, 0.7):
                    b0 = min((q[0] - mid[0]) * vdir[0] + (q[1] - mid[1]) * vdir[1] for q in hole)
                    b1 = max((q[0] - mid[0]) * vdir[0] + (q[1] - mid[1]) * vdir[1] for q in hole)
                    b = b0 + (b1 - b0) * t
                    a = sgn * (hw_in + 4.0)
                    p = (mid[0] + udir[0] * a + vdir[0] * b, mid[1] + udir[1] * a + vdir[1] * b)
                    zt = top_z(pl, p)
                    col = sorted(column(sol, *p), key=lambda x: x[0])
                    slope = [c for c in col if abs(c[1] - zt) < 0.1]
                    cheek = [c for c in col if abs(c[0] - zt) < 0.1 and c[1] > zt + 8]
                    over = [c for c in col if c[0] < zt - 0.1 and c[1] > zt + 0.1]
                    if not slope or not cheek or over:
                        bad.append((round(p[0], 1), round(p[1], 1), [(round(c[0], 1), round(c[1], 1)) for c in col]))
            check(not bad, f'{label}: the dormer\'s cheeks stand on the slope, no gap, no overlap: {bad[:3]}')
            # behind it the dormer's roof runs into the slope: no air between them on the valley line. Under the
            # eaves the dormer's own underside rises off the slope, so only a piece lying along the slope with
            # air under it is a crack.
            gap = []
            sn = [-pl['top'][1], -pl['top'][2], 1.0]
            sl = math.sqrt(sum(x * x for x in sn))
            for p in ring_out(pl['foot'], -3.0, 4):
                zt = top_z(pl, p)
                col = sorted(column(sol, *p), key=lambda x: x[0])
                if not col:
                    continue
                for c1, c2 in zip(col, col[1:]):
                    if c2[0] > c1[1] + 0.1 and c1[1] >= zt - 0.1 and c2[0] < zt + 2:
                        n = lo_normal(c2[2], *p)
                        if n and abs(sum(a * b for a, b in zip(n, sn))) / sl > 0.999:
                            gap.append((round(p[0], 1), round(p[1], 1), round(c1[1], 1), round(c2[0], 1)))
            check(not gap, f'{label}: no crack between the dormer and the slope: {gap[:3]}')
    return sol


def judge_ladder(label, text, c, floor_z):
    """The ladder hatch in ceiling `c`: brushes in the hole, climbing entities on it."""
    bs = brushes_by_id(text)
    hole = c['holes'][c['ladders'][0]['hole']]
    sol = [bs[i] for i in c['solids'] if i in bs]
    rails = []
    for so in sol:
        fs = [p for f in F.faces(so) for p in f]
        if not fs:
            continue
        xs, ys, zs = [p[0] for p in fs], [p[1] for p in fs], [p[2] for p in fs]
        cx, cy = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2
        if in_poly(hole, (cx, cy)):
            rails.append((min(zs), max(zs)))
    tall = [z for z in rails if z[0] <= floor_z + 0.1 and z[1] >= c['z'][1] + 8]
    check(len(tall) == 2 and len(rails) >= 6, f'{label}: two rails from the floor ({floor_z}) up past the ceiling top ({c["z"][1]}) and rungs, in the hole: {len(tall)} rails, {len(rails)} pieces')
    ents = entities(text)
    lad = [e for e in ents if e.get('classname') == 'func_useableladder' and 'rh_hatch' in e]
    dis = [e for e in ents if e.get('classname') == 'info_ladder_dismount' and 'rh_hatch' in e]
    check(len(lad) == 1 and len(dis) == 2, f'{label}: one func_useableladder and two step-off points: {len(lad)} {len(dis)}')
    if lad:
        p0 = [float(x) for x in lad[0]['point0'].split()]
        p1 = [float(x) for x in lad[0]['point1'].split()]
        check(abs(p0[2] - floor_z) < 0.6 and abs(p1[2] - c['z'][1]) < 0.6 and in_poly(hole, p0) and in_poly(hole, p1),
              f'{label}: the climb runs inside the hole from the floor to the ceiling top: {p0} {p1}')
        check(all(d.get('target') == lad[0].get('targetname') for d in dis), f'{label}: the step-off points name the ladder')
        if len(dis) == 2:
            zs = sorted(float(d['origin'].split()[2]) for d in dis)
            check(abs(zs[0] - floor_z) < 0.6 and abs(zs[1] - c['z'][1]) < 0.6, f'{label}: one step-off on the floor, one on the attic floor: {zs}')
    return lad, dis


def block_of(text, key, value):
    """The text of the entity whose `key` starts with `value`."""
    for m in re.finditer(r'^entity\r?\n\{.*?^\}', text, re.S | re.M):
        if re.search(r'"%s" "%s' % (re.escape(key), re.escape(value)), m.group(0)):
            yield m.group(0)


def stable_bits(text):
    return sorted(list(block_of(text, 'rh_part', 'roof1')) + list(block_of(text, 'rh_hatch', '')) + list(block_of(text, 'rh_part', 'slab1 k=ceiling')))


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    floor_z = next(f['z'][1] for f in parts('floor'))
    check(ceiling() is not None, 'a room with its ceiling')

    # the roof, by a click
    ed.click('seg:Крыша')
    ed.click('build:roof:0')
    ed.click('build:pitch:40')
    cam([MID[0], MID[1] - 1000, 760], [35, 90])
    click3((MID[0], MID[1], 0))
    r = roof()
    check(r is not None and r['shape'] == 'gable', f'a gable roof: {r and r["shape"]}')
    ys = [q[1] for q in r['poly']]
    xs = [q[0] for q in r['poly']]
    if max(xs) - min(xs) < max(ys) - min(ys):
        # the checks below take the ridge along x
        ctrl('z')
        hover((MID[0], MID[1], 0))
        ed.key('r')
        click3((MID[0], MID[1], 0))
        r = roof()
    check(r and r['side'] % 2 == 0, f'ridge along x: side {r and r["side"]}')
    ed.shot('0_roof')
    check(save(f'{W}/maps/{tag}_0.vmf'), 'saved the roof without openings')
    bs0 = brushes_by_id(open(f'{W}/maps/{tag}_0.vmf', encoding='utf-8', errors='replace').read())
    BASE_TJ.update(tuple(round(c, 1) for c in t[0]) for t in F.t_junctions([bs0[i] for i in roof()['solids'] if i in bs0]))
    print(f'info: the roof without openings: {len(BASE_TJ)} t-junction points (gable tops under the ridge)')

    # «Окно в крыше» on the south slope
    ed.click('seg:Проём')
    ed.click('build:op:roof_window')
    check(info()['op_kind'] >= 4, f'the card on «Окно в крыше»: {info()["op_kind"]}')
    cam([MID[0], MID[1] - 700, 560], [32, 90])
    WIN = slope_point(-120, True, 90)
    hover(WIN)
    i = info()
    check(not i['error'] and 'окно' in (i['readout'] or '').lower(), f'over the slope: ghost and size ({i["readout"]}; {i["error"]}; {i["hint"]})')
    ed.shot('1_window_ghost')
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)
    hs = holes()
    check(len(hs) == 1 and hs[0]['kind'] == 'window' and hs[0]['placed'], f'a window in the roof: {[(h["kind"], bool(h["placed"])) for h in hs]}')
    if hs and hs[0]['placed']:
        c = hs[0]['placed']['c']
        check(math.hypot(c[0] - WIN[0], c[1] - WIN[1]) < 24, f'where clicked: {c} for {WIN[:2]}')
    ctrl('z')
    check(holes() == [], 'one Ctrl+Z takes the window')
    ctrl('y')
    check(len(holes()) == 1, 'Ctrl+Y puts it back')

    # «Люк» on the same slope
    ed.click('build:op:roof_hatch')
    HAT = slope_point(110, True, 100)
    click3(HAT)
    hs = holes()
    check(len(hs) == 2 and hs[1]['kind'] == 'hatch' and hs[1]['placed'], f'a hatch in the roof: {[(h["kind"], bool(h["placed"])) for h in hs]}')

    # «Слуховое окно» on the north slope, each ready size
    ed.click('build:op:roof_dormer')
    cam([MID[0], MID[1] + 760, 600], [32, 270])
    DOR = slope_point(MID[0], False, 70)
    for k in range(3):
        ed.click(f'build:dormer:{k}')
        hover(DOR)
        i = info()
        check(not i['error'] and i['dormer'] == k, f'dormer size {k}: a ghost on the slope ({i["readout"]}; {i["error"]})')
        ed.shot(f'2_dormer_ghost_{k}')
    ed.click('build:dormer:1')
    click3(DOR)
    hs = holes()
    check(len(hs) == 3 and hs[2]['kind'] == 'dormer' and hs[2]['placed'], f'a dormer on the north slope: {[(h["kind"], bool(h["placed"])) for h in hs]}')
    ed.shot('2_dormer')
    ctrl('z')
    check(len(holes()) == 2, 'one Ctrl+Z takes the dormer')
    ctrl('y')
    check(len(holes()) == 3, 'Ctrl+Y puts it back')

    # drag the window along the slope
    ed.click('build:op:roof_window')
    cam([MID[0], MID[1] - 700, 560], [32, 90])
    w0 = holes()[0]['placed']
    at = (w0['c'][0], w0['c'][1], w0['z'])
    hover(at)
    check(info()['hover_roof'] is not None and info()['hover_roof'][1] == 0, f'the window under the cursor is offered to drag: {info()["hover_roof"]} ({info()["hint"]})')
    to = (at[0] - 64, at[1], at[2])
    p0, p1 = px(at, to)
    ed.inp({'move': p0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': p1, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=10)
    ed.settle(8)
    w1 = holes()[0]['placed']
    check(w1 and abs(w1['c'][0] - (w0['c'][0] - 64)) < 6 and abs(w1['c'][1] - w0['c'][1]) < 6, f'dragged 64 along the slope: {w0["c"]} -> {w1 and w1["c"]}')
    ctrl('z')
    check(holes()[0]['placed']['c'] == w0['c'], 'one Ctrl+Z puts it back')
    ctrl('y')
    check(holes()[0]['placed']['c'] == w1['c'], 'Ctrl+Y moves it again')

    # refused: a window dragged onto the hatch, a new one put half over it, one bigger than the slope
    hs0 = [(h['kind'], h['placed'] and h['placed']['c']) for h in holes()]
    hp = holes()[1]['placed']
    at, to = (w1['c'][0], w1['c'][1], w1['z']), (hp['c'][0], hp['c'][1], hp['z'])
    p0, p1 = px(at, to)
    ed.inp({'move': p0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': p1, 'frames': 14}}, {'wait': 4}, frames=6)
    i = info()
    check(i['error'] == 'Здесь уже есть проём' and i['bad'] > 0, f'dragged onto the hatch: red outline and «{i["error"]}» ({i["bad"]} red lines)')
    ed.shot('3a_refused_drag')
    ed.inp({'release': 'left'}, frames=10)
    ed.settle(8)
    check([(h['kind'], h['placed'] and h['placed']['c']) for h in holes()] == hs0, 'let go there: nothing moved, nothing lost')
    half = holes()[1]['w'] / 2
    near = (hp['c'][0] + half + 8, hp['c'][1], hp['z'])
    hover(near)
    i = info()
    check(i['error'] == 'Здесь уже есть проём' and i['bad'] > 0, f'a new window half over the hatch: red outline and «{i["error"]}»')
    ed.shot('3b_refused_new')
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)
    check(len(holes()) == 3, f'the click puts nothing: {len(holes())} openings')
    ok, err = ed.try_call(cmd='house', op='roof_hole', ent=roof()['ent'], at=list(slope_point(0, True, 80)[:2]), kind='window', w=64, h=600)
    check(not ok and 'не помещается в скат' in str(err) and len(holes()) == 3, f'a window longer than the slope is refused: {err}')

    # Delete over the hatch
    h1 = holes()[1]['placed']
    hover((h1['c'][0], h1['c'][1], h1['z']))
    check(info()['hover_roof'] == [roof()['ent'], 1], f'the hatch under the cursor: {info()["hover_roof"]}')
    ed.key('Delete', frames=10)
    ed.settle(8)
    check([h['kind'] for h in holes()] == ['window', 'dormer'], f'Delete fills the hatch in: {[h["kind"] for h in holes()]}')
    check('Удалить' not in str(ed.ui().get('toast')), f'and is not also taken as «Удалить»: {ed.ui().get("toast")}')
    ctrl('z')
    check([h['kind'] for h in holes()] == ['window', 'hatch', 'dormer'], f'one Ctrl+Z brings it back: {[h["kind"] for h in holes()]}')
    ed.shot('3_south')

    # «Люк с лестницей» from inside the room
    ed.click('build:op:ladder_hatch')
    c0 = ceiling()
    LAD = (MID[0] + 40, MID[1] + 20, c0['z'][0])
    cam([MID[0] + 40, MID[1] - 120, 60], [-40, 90])
    click3(LAD)
    c1 = ceiling()
    check(c1 and len(c1['holes']) == 1 and len(c1['ladders']) == 1, f'a hatch with a ladder in the ceiling: {c1 and (len(c1["holes"]), c1["ladders"])}')
    check(c1 and c1['ladders'] and abs(c1['ladders'][0]['z0'] - floor_z) < 0.1, f'the ladder starts on the floor: {c1 and c1["ladders"]}')
    ed.shot('4_ladder_hatch')
    ctrl('z')
    check(ceiling()['holes'] == [] and ceiling()['ladders'] == [], 'one Ctrl+Z: no hatch, no ladder')
    ctrl('y')
    check(len(ceiling()['ladders']) == 1, 'Ctrl+Y: the ladder back')
    # dragged along the ceiling: the ladder goes with it
    hole0 = ceiling()['holes'][0]
    m0 = [sum(p[k] for p in hole0) / len(hole0) for k in (0, 1)]
    at, to = (m0[0], m0[1], c0['z'][0]), (m0[0] - 48, m0[1] + 32, c0['z'][0])
    hover(at)
    check('{mouse:drag}' in info()['hint'] or 'тяните' in info()['hint'], f'over the hatch it offers a drag: {info()["hint"]}')
    q0, q1 = px(at, to)
    ed.inp({'move': q0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': q1, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=10)
    ed.settle(8)
    c2 = ceiling()
    h2 = c2['holes'][0] if c2['holes'] else None
    m2 = [sum(p[k] for p in h2) / len(h2) for k in (0, 1)] if h2 else None
    check(m2 and abs(m2[0] - (m0[0] - 48)) < 6 and abs(m2[1] - (m0[1] + 32)) < 6 and len(c2['ladders']) == 1, f'the hatch dragged with its ladder: {m0} -> {m2}, {c2["ladders"]}')
    ed.shot('4b_ladder_moved')
    ctrl('z')
    check(ceiling()['holes'][0] == hole0 and len(ceiling()['ladders']) == 1, 'one Ctrl+Z puts it back')
    hover(LAD)
    check('Delete' in info()['hint'], f'over the hatch: {info()["hint"]}')
    ed.key('Delete', frames=10)
    ed.settle(8)
    check(ceiling()['holes'] == [] and ceiling()['ladders'] == [], 'Delete: hatch and ladder gone')
    check('Удалить' not in str(ed.ui().get('toast')), f'and is not also taken as «Удалить»: {ed.ui().get("toast")}')
    ctrl('z')
    check(len(ceiling()['ladders']) == 1, 'one Ctrl+Z: both back')
    check(save(f'{W}/maps/{tag}_a.vmf'), 'saved')
    text_a = open(f'{W}/maps/{tag}_a.vmf', encoding='utf-8', errors='replace').read()
    r_a = roof()
    judge_roof('saved', text_a, r_a)
    judge_ladder('saved', text_a, ceiling(), floor_z)

    # frames in the game's light: outside from two sides, inside the attic, the ladder from below
    ed.key('Escape')
    ed.key('Escape')
    lm = light_view(True)
    check(lm.startswith('Как в игре'), f'the frames are in the game light: {lm}')
    cam([MID[0] - 500, MID[1] - 700, 520], [28, 55])
    ed.shot('5_out_sw')
    cam([MID[0] + 500, MID[1] + 760, 520], [28, 235])
    ed.shot('5_out_ne')
    zc = ceiling()['z'][1]
    cam([MID[0] - 150, MID[1], zc + 40], [-10, 0])
    ed.shot('6_attic_east')
    hs = holes()
    d, w = hs[2]['placed']['c'], hs[0]['placed']['c']
    cam([d[0], MID[1] - 90, zc + 24], [-28, 90])
    ed.shot('6_attic_north_dormer')
    cam([w[0], MID[1] + 90, zc + 24], [-28, 270])
    ed.shot('6_attic_south_window')
    cam([MID[0] + 40, MID[1] - 110, 50], [-30, 90])
    ed.shot('6_ladder_below')
    light_view(False)

    # the pitch changed in «Править»: the openings keep their places
    tool()
    ed.click('seg:Править')
    ed.house(op='select', ent=roof()['ent'])
    ed.settle(6)
    before = [(h['kind'], h['placed']['c']) for h in holes()]
    for pitch in (55, 25):
        ed.click(f'build:pitch:{pitch}')
        ed.settle(12)
        r = roof()
        now = [(h['kind'], h['placed'] and h['placed']['c']) for h in r['holes']]
        check(r['pitch'] == pitch and all(n[1] for n in now), f'pitch {pitch}: all three openings still placed: {now}')
        moved = [round(math.hypot(a[1][0] - b[1][0], a[1][1] - b[1][1]), 1) for a, b in zip(before, now) if b[1]]
        check(moved and max(moved) < 48, f'pitch {pitch}: they stay about where they were (plan shift {moved})')
        ed.shot(f'7_pitch_{pitch}')
        if pitch == 25:
            text_p = None
    ctrl('z')
    ctrl('z')
    check(roof()['pitch'] == 40, f'two Ctrl+Z: pitch 40 again: {roof()["pitch"]}')
    # under the dormer's least pitch the dormer waits, the others stay
    ok, err = ed.try_call(cmd='house', op='edit', ent=roof()['ent'], set={'pitch': 15})
    if ok:
        r = roof()
        st = [(h['kind'], bool(h['placed'])) for h in r['holes']] if r else None
        check(r and len(r['holes']) == 3 and st[2] == ('dormer', False) and st[0][1] and st[1][1], f'pitch 15: the dormer is kept but not built, window and hatch stay: {st}')
        ed.settle(6)
        check(ed.rect('build:drop_holes') is not None, 'the roof card says one opening is not built and offers to remove it')
        ed.shot('7b_not_built')
        ed.click('build:drop_holes')
        ed.settle(10)
        check([h['kind'] for h in holes()] == ['window', 'hatch'] and ed.rect('build:drop_holes') is None, f'removed: {[h["kind"] for h in holes()]}')
        ctrl('z')
        check([h['kind'] for h in holes()] == ['window', 'hatch', 'dormer'], 'one Ctrl+Z brings the dormer back')
        ctrl('z')
    else:
        print('info: pitch 15 by op:', err)

    # a wall moved by its arrow: the roof grows and the openings keep their world places
    ed.click('seg:Комната')
    cam([MID[0], MID[1] - 1000, 760], [35, 90])
    before = [(h['kind'], h['placed']['c']) for h in holes()]
    east = next(p for p in parts('wall') if p['a'][0] == B[0] and p['b'][0] == B[0])
    hover((MID[0], MID[1], 0))
    hp = next((h['px'] for h in info()['handles'] if h['ent'] == east['ent']), None)
    check(hp is not None, 'the east wall has its arrow')
    if hp:
        tgt = px((B[0] + 64, MID[1], 154))[0]
        ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': tgt, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
        ed.settle(8)
        r = roof()
        now = [(h['kind'], h['placed'] and h['placed']['c']) for h in r['holes']]
        grown = max(q[0] for q in r['poly']) > max(xs) + 32
        same = all(b[1] and math.hypot(a[1][0] - b[1][0], a[1][1] - b[1][1]) < 1.0 for a, b in zip(before, now))
        check(grown and same, f'the roof grew with the wall and the openings stayed put: grown {grown}, {before} -> {now}')
        ed.shot('8_grown')
        ctrl('z')
        r = roof()
        check(max(q[0] for q in r['poly']) == max(xs) and [(h['kind'], h['placed']['c']) for h in r['holes']] == before, 'one Ctrl+Z: wall, roof and openings back')
    ed.stop()

    # reopened as saved; re-saved after an undo: byte for byte; a change elsewhere leaves the roof's text alone
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    r = roof()
    same = r and [(h['kind'], h['placed'] and h['placed']['c'], h['w'], h['l']) for h in r['holes']] == [(h['kind'], h['placed'] and h['placed']['c'], h['w'], h['l']) for h in r_a['holes']]
    check(same, f'reopened: the same openings: {r and [(h["kind"], h["placed"] and h["placed"]["c"]) for h in r["holes"]]}')
    check(ceiling() and len(ceiling()['ladders']) == 1, 'reopened: the ladder hatch')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='wall', a=[600, -400], b=[800, -400])
    ctrl('z')
    save()
    text_b = open(MAP, encoding='utf-8', errors='replace').read()
    check(text_b == text_a, f'a change undone and saved: the file is the same byte for byte ({len(text_a)} / {len(text_b)})')
    ed.house(op='wall', a=[600, -400], b=[800, -400])
    save(f'{W}/maps/{tag}_c.vmf')
    text_c = open(MAP, encoding='utf-8', errors='replace').read()
    check(stable_bits(text_c) == stable_bits(text_a) and len(stable_bits(text_a)) >= 5, f'a wall added elsewhere: the roof, ceiling and ladder text unchanged ({len(stable_bits(text_a))} blocks)')

    # Alt sets the wall height
    ed.click('seg:Стена')
    cam([700, -1300, 600], [30, 90])
    h0 = info()['height']
    G = (700, -700, 0)
    g = px(G)[0]
    ed.inp({'move': g}, {'wait': 4}, frames=4)
    steps = [{'key_down': 'Alt'}, {'wait': 3}] + [x for k in range(1, 9) for x in ({'move': [g[0], g[1] - 10 * k]}, {'wait': 2})]
    ed.inp(*steps, frames=6)
    i = info()
    h1 = i['height']
    lift = i['lift']
    check(i['alt'] and h1 > h0 and h1 % 8 == 0, f'Alt + mouse up: taller by grid steps: {h0} -> {h1}')
    check('Высота стены' in (i['readout'] or '') and ' м)' in (i['readout'] or ''), f'the height in metres by the cursor: {i["readout"]}')
    # G is aimed at z 0 and the ground there is higher, so the foot lands a little nearer the camera
    check(lift and math.hypot(lift[0][0] - G[0], lift[0][1] - G[1]) < 40 and lift[0][:2] == lift[1][:2] and abs(lift[1][2] - lift[0][2] - h1) < 0.5, f'the height line, upright from the foot to the top: {lift}')
    kp = ed.call(cmd='status').get('keys') or {}
    ed.shot('9_alt_wall')
    ed.inp({'key_up': 'Alt'}, frames=6)
    check(not info()['alt'] and info()['height'] == h1, f'Alt let go: the height stays {info()["height"]}')
    n0 = len(parts('wall'))
    g2 = px((G[0] + 256, G[1], 0))[0]
    ed.inp({'move': g}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': g2, 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=10)
    ed.settle(6)
    ws = parts('wall')
    new = ws[-1] if len(ws) > n0 else None
    check(new and abs(new['top'] - new['base'] - h1) < 0.5, f'the wall drawn next is that tall: {new and new["top"] - new["base"]}')
    ctrl('z')
    check(len(parts('wall')) == n0, 'one Ctrl+Z takes the wall')
    # Esc during the hold gives the height back and keeps the tool
    ed.inp({'move': g}, {'wait': 3}, {'key_down': 'Alt'}, {'wait': 3}, *[x for k in range(1, 7) for x in ({'move': [g[0], g[1] + 8 * k]}, {'wait': 2})], frames=6)
    h2 = info()['height']
    ed.inp({'key': 'Escape'}, {'wait': 3}, frames=6)
    i = info()
    check(h2 != h1 and i['height'] == h1 and not i['alt'] and ed.rect('seg:Стена') is not None, f'Esc in the hold: the height back to {h1} (was {h2}), the tool stays')
    ed.inp({'move': [g[0], g[1] - 40]}, {'wait': 3}, frames=6)
    check(info()['height'] == h1, f'Alt still down after Esc does nothing more: {info()["height"]}')
    ed.inp({'key_up': 'Alt'}, frames=6)
    # a room's walls
    ed.click('seg:Комната')
    hr0 = info()['height']
    ed.inp({'move': g}, {'wait': 3}, {'key_down': 'Alt'}, {'wait': 3}, *[x for k in range(1, 6) for x in ({'move': [g[0], g[1] + 10 * k]}, {'wait': 2})], frames=6)
    hr = info()['height']
    check(info()['alt'] and hr < hr0, f'room: Alt + mouse down: lower walls {hr0} -> {hr}')
    ed.shot('9_alt_room')
    ed.inp({'key_up': 'Alt'}, frames=6)
    n0 = len(parts('wall'))
    g3 = px((G[0] + 256, G[1] + 192, 0))[0]
    ed.inp({'move': g}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': g3, 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=10)
    ed.settle(6)
    ws = parts('wall')[n0:]
    check(len(ws) == 4 and all(abs(w['top'] - w['base'] - hr) < 0.5 for w in ws), f'the room drawn next has walls that tall: {[w["top"] - w["base"] for w in ws]}')
    ctrl('z')
    check(len(parts('wall')) == n0, 'one Ctrl+Z takes the room')
    ed.stop()

    # the house with its ladder hatch copied, mirrored and moved with the brush tool
    shutil.copy2(f'{W}/maps/{tag}_a.vmf', DMAP)
    ed = Ed(tag + 'c', {'WF_SCALE': '1.0'}, args=(DMAP,))
    ed.wait_loaded()
    time.sleep(2)
    lad_check('opened')
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([MID[0], MID[1] - 700, 300], [12, 90])
    q = px((MID[0], A[1], 70))[0]
    # Ctrl+click takes the whole house (a double click does too, but a busy machine can split its two clicks)
    ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    sel = ed.call(cmd='brush', op='info')
    house_solids = {s for p in info()['parts'] for s in p['solids']}
    # the reply lists 64 ids at most: the count says the rest
    check(sel['selected'] >= len(house_solids) and set(sel['ids']) <= house_solids,f'Ctrl+click takes the whole house: {sel["selected"]} blocks for {len(house_solids)}')
    n_undo = len(ed.call(cmd='history')['undo'])
    ctrl('d')
    ed.settle(10)
    check(len(ed.call(cmd='history')['undo']) == n_undo + 1, 'Ctrl+D is one undo step')
    lad_check('copied', 2)
    ed.shot('10_copied')
    ctrl('z')
    lad_check('copy undone')
    ctrl('y')
    lad_check('copy redone', 2)
    ctrl('z')
    lad_check('copy undone again')
    # mirrored along X from the «Расставить» menu
    ed.key('Escape', frames=4)
    ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    ed.click('bar:arrange', frames=6)
    ed.settle(6)
    ed.click('arrange:sel.mirror_x', frames=12)
    ed.settle(10)
    check(ed.call(cmd='brush', op='info').get('released', 0) == 0, 'mirrored: nothing let go as plain blocks')
    lad_check('mirrored')
    ed.shot('10_mirrored')
    ctrl('z')
    lad_check('mirror undone')
    ctrl('y')
    lad_check('mirror redone')
    # moved by the X arrow of the move tool
    ed.key('Escape', frames=4)
    ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    tips = (ed.ui().get('handles') or {}).get('tips') or []
    if not tips:
        ed.key('w', frames=8)
        tips = (ed.ui().get('handles') or {}).get('tips') or []
    check(bool(tips), f'the move arrows: {tips}')
    if tips:
        c0 = [p for p in parts('ceiling') if p['ladders']][0]
        ed.inp({'move': tips[0]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [tips[0][0] + 120, tips[0][1]], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=10)
        ed.settle(10)
        c1 = [p for p in parts('ceiling') if p['ladders']][0]
        check(c1['poly'] != c0['poly'], f'the house moved: {c0["poly"][0]} -> {c1["poly"][0]}')
        lad_check('moved')
        ctrl('z')
        lad_check('move undone')
        ctrl('y')
    check(save(), 'saved the mirrored, moved house')
    ed.stop()
    ed = Ed(tag + 'd', {'WF_SCALE': '1.0'}, args=(DMAP,))
    ed.wait_loaded()
    time.sleep(2)
    lad_check('reopened')
    ed.stop()

    # each ready dormer on a gable and on a hip roof: a corner on the middle of another's edge only where the
    # slope is cut for it, and what vbsp mends beyond the roof without it only there
    shutil.copy2(f'{W}/maps/{tag}_0.vmf', EMAP)
    CUR[0] = EMAP
    ed = Ed(tag + 'e', {'WF_SCALE': '1.0'}, args=(EMAP,))
    ed.wait_loaded()
    time.sleep(2)
    tool()
    for shape in ('gable', 'hip'):
        r = roof()
        # the roof built anew in this editor, so the save below writes it as every later save will
        ed.click('seg:Править')
        if r['shape'] == shape:
            ed.house(op='edit', ent=r['ent'], set={'shape': 'hip' if shape == 'gable' else 'gable'})
            ed.settle(8)
        ed.house(op='edit', ent=roof()['ent'], set={'shape': shape})
        ed.settle(8)
        check(roof()['shape'] == shape and holes() == [], f'{shape}: the roof without openings')
        base_map = f'{W}/maps/{tag}_e_{shape}.vmf'
        check(save(base_map), f'{shape}: saved')
        bs = brushes_by_id(open(base_map, encoding='utf-8', errors='replace').read())
        base = {tuple(round(c, 1) for c in t[0]) for t in F.t_junctions([bs[i] for i in roof()['solids'] if i in bs])}
        base_n, ok, _ = tjunc_edges(base_map)
        check(ok and base_n is not None, f'{shape}: vbsp++ on the roof without openings: {base_n} edges added for t-junctions')
        base_split = bsp_splits(f'{W}/vbsp/{tag}_e_{shape}.bsp') if ok else set()
        ed.click('seg:Проём')
        ed.click('build:op:roof_dormer')
        cam([MID[0], MID[1] + 760, 600], [32, 270])
        for k in range(3):
            ed.click(f'build:dormer:{k}')
            click3(slope_point(MID[0], False, 70))
            hs = holes()
            placed = len(hs) == 1 and hs[0]['kind'] == 'dormer' and bool(hs[0]['placed'])
            check(placed, f'{shape}: dormer size {k} on the north slope: {[(h["kind"], bool(h["placed"])) for h in hs]}')
            if not placed:
                continue
            m = f'{W}/maps/{tag}_e_{shape}_{k}.vmf'
            check(save(m), f'{shape} dormer {k}: saved')
            judge_roof(f'{shape} dormer {k}', open(m, encoding='utf-8', errors='replace').read(), roof(), base=base)
            n, ok, out = tjunc_edges(m)
            check(ok, f'{shape} dormer {k}: vbsp++ clean')
            if not ok:
                print(out[-1500:])
            # vbsp's counter goes up by a few with the dormer though no face it writes keeps an extra corner;
            # what the game gets is the compiled faces
            print(f'info: {shape} dormer {k}: vbsp says {n} edges added for t-junctions, {base_n} without the dormer')
            new = sorted(bsp_splits(f'{W}/vbsp/{tag}_e_{shape}_{k}.bsp') - base_split) if ok else [((0, 0, 0), 'no bsp')]
            stray = [x for x in new if not on_opening_lines(x[0], roof())]
            check(not stray, f'{shape} dormer {k}: every corner vbsp mended that the roof without the dormer has not is on the lines of the dormer or the feet of its walls: {stray[:6]} ({len(new)} mended)')
            if k == 2:
                ed.key('Escape')
                lm = light_view(True)
                d = hs[0]['placed']['c']
                cam([MID[0] + 420, MID[1] + 640, 520], [26, 235])
                ed.shot(f'11_{shape}_dormer_out')
                zc = ceiling()['z'][1]
                cam([d[0], MID[1] - 90, zc + 24], [-28, 90])
                ed.shot(f'11_{shape}_dormer_attic')
                cam([d[0] - 60, MID[1] + 40, zc + 30], [-8, 60])
                ed.shot(f'11_{shape}_dormer_attic_side')
                light_view(False)
                tool()
                ed.click('seg:Проём')
                ed.click('build:op:roof_dormer')
                cam([MID[0], MID[1] + 760, 600], [32, 270])
            ctrl('z')
            check(holes() == [], f'{shape} dormer {k}: Ctrl+Z after the save takes it back ({ed.ui().get("toast")})')
finally:
    if ed:
        ed.stop()

# draft compile
r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), f'{W}/maps/{tag}_a.vmf'], capture_output=True, text=True, errors='replace')
check(r.returncode == 0, 'vbsp++ on the saved map: no leak, no invalid brush, no warning')
if r.returncode != 0:
    print(r.stdout[-2500:])
bsp = f'{W}/vbsp/{tag}_a.bsp'
if os.path.exists(bsp):
    import struct
    b = open(bsp, 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8:16])
    ents = b[ofs:ofs + ln].decode('latin1')
    check(ents.count('"func_useableladder"') == 1 and ents.count('"info_ladder_dismount"') == 2, f'the ladder and its step-off points are in the BSP: {ents.count("func_useableladder")} {ents.count("info_ladder_dismount")}')
    check('rh_' not in ents, 'no editor keys in the BSP')
    print('info:', [l for l in r.stdout.splitlines() if 'brushes' in l.lower()][:6])
if os.path.exists(DMAP):
    import struct
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), DMAP], capture_output=True, text=True, errors='replace')
    check(r.returncode == 0, 'vbsp++ on the mirrored, moved house: no leak, no warning')
    bsp = f'{W}/vbsp/{tag}_d.bsp'
    if os.path.exists(bsp):
        b = open(bsp, 'rb').read()
        ofs, ln = struct.unpack('<ii', b[8:16])
        ents = b[ofs:ofs + ln].decode('latin1')
        check(ents.count('"func_useableladder"') == 1 and ents.count('"info_ladder_dismount"') == 2, f'its ladder is in the BSP: {ents.count("func_useableladder")} {ents.count("info_ladder_dismount")}')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for p in [f'{W}/maps/{x}' for x in os.listdir(f'{W}/maps') if x == f'{tag}.vmf' or x.startswith(tag + '_')]:
        os.remove(p)
    for p in [x for x in os.listdir(f'{W}/vbsp') if x.startswith(tag + '_')] if os.path.isdir(f'{W}/vbsp') else []:
        if not p.endswith('.log'):
            os.remove(f'{W}/vbsp/{p}')
sys.exit(1 if FAILS else 0)
