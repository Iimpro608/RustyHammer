"""Geometry of saved brushes for the checks that assert a wall made of several pieces reads as one surface:
faces from the planes, t-junctions between seen faces, union sampling, texture coordinates across joints.
Pure Python, reads VMF text."""
import re

NODRAW = 'TOOLS/TOOLSNODRAW'


def _vec(s):
    return [float(x) for x in s.split()]


def parse(vmf):
    """[(entity keyvalues, [solid])] where a solid is {'id', 'sides': [{'pts', 'n', 'd', 'mat', 'u', 'v'}]}.
    World brushes come under the world's keyvalues."""
    lines = [l.strip() for l in vmf.replace('\r\n', '\n').split('\n')]
    out = []
    i = 0
    ent = None
    while i < len(lines):
        t = lines[i]
        if t in ('world', 'entity') and i + 1 < len(lines) and lines[i + 1] == '{':
            ent = ({}, [])
            out.append(ent)
            i += 2
            continue
        if t == 'solid' and i + 1 < len(lines) and lines[i + 1] == '{' and ent is not None:
            depth, j, sides, cur, sid = 0, i + 1, [], None, None
            while j < len(lines):
                s = lines[j]
                if s == '{':
                    depth += 1
                elif s == '}':
                    depth -= 1
                    if depth == 1 and cur is not None:
                        sides.append(cur)
                        cur = None
                    if depth == 0:
                        break
                elif s == 'side' and depth == 1:
                    cur = {}
                elif depth == 1 and sid is None:
                    m = re.match(r'"id" "(\d+)"', s)
                    if m:
                        sid = int(m.group(1))
                elif cur is not None and depth == 2:
                    kv = re.match(r'"([^"]+)" "([^"]*)"', s)
                    if kv:
                        cur[kv.group(1)] = kv.group(2)
                j += 1
            ent[1].append({'id': sid, 'sides': [side(s) for s in sides if 'plane' in s]})
            i = j + 1
            continue
        m = re.match(r'"([^"]+)" "([^"]*)"', t)
        if m and ent is not None:
            ent[0].setdefault(m.group(1), m.group(2))
        i += 1
    return out


def side(s):
    pts = [_vec(p) for p in re.findall(r'\(([^)]*)\)', s['plane'])]
    a = [pts[1][k] - pts[0][k] for k in range(3)]
    b = [pts[2][k] - pts[0][k] for k in range(3)]
    # (p2 - p0) x (p1 - p0) points out of the solid
    n = [b[1] * a[2] - b[2] * a[1], b[2] * a[0] - b[0] * a[2], b[0] * a[1] - b[1] * a[0]]
    ln = sum(x * x for x in n) ** 0.5 or 1.0
    n = [x / ln for x in n]

    def axis(t):
        m = re.match(r'\[([^\]]*)\]\s*([-\d.eE]+)', t or '')
        if not m:
            return None
        v = _vec(m.group(1))
        return v[:3], v[3], float(m.group(2))

    return {'pts': pts, 'n': n, 'd': dot(n, pts[0]), 'mat': s.get('material', '').upper(), 'u': axis(s.get('uaxis')), 'v': axis(s.get('vaxis'))}


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def sub(a, b):
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def det3(m):
    return (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))


def faces(solid, eps=1e-3):
    """For each side, its face corners in order round the face (empty when the side makes no face)."""
    sd = solid['sides']
    pts = []
    for a in range(len(sd)):
        for b in range(a + 1, len(sd)):
            for c in range(b + 1, len(sd)):
                m = [sd[a]['n'], sd[b]['n'], sd[c]['n']]
                dt = det3(m)
                if abs(dt) < 1e-9:
                    continue
                r = [sd[a]['d'], sd[b]['d'], sd[c]['d']]
                p = []
                for k in range(3):
                    mk = [row[:] for row in m]
                    for i in range(3):
                        mk[i][k] = r[i]
                    p.append(det3(mk) / dt)
                if all(dot(s['n'], p) - s['d'] < eps for s in sd) and not any(max(abs(p[k] - q[k]) for k in range(3)) < eps for q in pts):
                    pts.append(p)
    out = []
    for s in sd:
        on = [p for p in pts if abs(dot(s['n'], p) - s['d']) < eps]
        if len(on) < 3:
            out.append([])
            continue
        c = [sum(p[k] for p in on) / len(on) for k in range(3)]
        n = s['n']
        ax = [1.0, 0.0, 0.0] if abs(n[0]) < 0.9 else [0.0, 1.0, 0.0]
        e1 = cross(n, ax)
        l1 = dot(e1, e1) ** 0.5
        e1 = [x / l1 for x in e1]
        e2 = cross(n, e1)
        import math
        on.sort(key=lambda p: math.atan2(dot(sub(p, c), e2), dot(sub(p, c), e1)))
        out.append(on)
    return out


def area(poly):
    s = [0.0, 0.0, 0.0]
    for i in range(len(poly)):
        c = cross(poly[i], poly[(i + 1) % len(poly)])
        s = [s[k] + c[k] for k in range(3)]
    return dot(s, s) ** 0.5 / 2


def valid(solid):
    """Every side makes a face of some area."""
    return all(len(f) >= 3 and area(f) > 1e-3 for f in faces(solid))


def inside(solid, p, m=1e-4):
    return all(dot(s['n'], p) - s['d'] < -m for s in solid['sides'])


def near_face(solids, p, m=1e-3):
    return any(abs(dot(s['n'], p) - s['d']) < m for so in solids for s in so['sides'])


def texel(s, p):
    (ua, us, usc), (va, vs, vsc) = s['u'], s['v']
    return dot(p, ua) / usc + us, dot(p, va) / vsc + vs


def seg_dist(p, a, b):
    ab = sub(b, a)
    l2 = dot(ab, ab)
    t = 0.0 if l2 < 1e-12 else max(0.0, min(1.0, dot(sub(p, a), ab) / l2))
    q = [a[k] + ab[k] * t for k in range(3)]
    e = sub(p, q)
    return dot(e, e) ** 0.5


def seen_faces(solids):
    """[(solid index, side, corners)] of every face that is drawn."""
    out = []
    for i, so in enumerate(solids):
        for s, f in zip(so['sides'], faces(so)):
            if len(f) >= 3 and s['mat'] != NODRAW and not s['mat'].startswith('TOOLS/'):
                out.append((i, s, f))
    return out


def t_junctions(solids, tol=0.01):
    """Corners of drawn faces lying inside an edge of another drawn face: vbsp patches each of them, and a
    gap there would show as a crack."""
    seen = seen_faces(solids)
    found = []
    for fi, (_, s, f) in enumerate(seen):
        for e in range(len(f)):
            a, b = f[e], f[(e + 1) % len(f)]
            for gi, (_, _, g) in enumerate(seen):
                if gi == fi:
                    continue
                for v in g:
                    if seg_dist(v, a, b) < tol and seg_dist(v, a, a) > tol and seg_dist(v, b, b) > tol:
                        found.append((v, s['mat'], a, b))
    return found


# neighbouring pieces of a built wall are told apart for vbsp by shifts of whole periods of this many texels
SHIFT_PERIOD = 4096.0


def off_period(d):
    k = d / SHIFT_PERIOD
    return abs(k - round(k)) * SHIFT_PERIOD


def texture_jumps(solids, tol=0.05):
    """Places where two drawn faces of one material meeting at under 60° share an edge and their texture
    coordinates there differ."""
    seen = seen_faces(solids)
    bad = []
    for fi, (bf, fs, fv) in enumerate(seen):
        for bg, gs, gv in seen[fi + 1:]:
            if bg == bf or gs['mat'] != fs['mat'] or dot(fs['n'], gs['n']) < 0.5:
                continue
            for e in range(len(fv)):
                a, b = fv[e], fv[(e + 1) % len(fv)]
                for k in range(len(gv)):
                    c, d = gv[k], gv[(k + 1) % len(gv)]
                    if seg_dist(c, a, b) < 0.01 and seg_dist(d, a, b) < 0.01:
                        pts = [c, d]
                    elif seg_dist(a, c, d) < 0.01 and seg_dist(b, c, d) < 0.01:
                        pts = [a, b]
                    else:
                        continue
                    for p in pts:
                        x, y = texel(fs, p), texel(gs, p)
                        if off_period(x[0] - y[0]) > tol or off_period(x[1] - y[1]) > tol:
                            bad.append((p, fs['mat'], x, y))
    return bad


def merging(solids):
    """Pairs of drawn faces of different solids in one plane, one material, sharing a stretch of edge, with
    the same texture mapping: vbsp merges such faces and drops the corners where they met, and a corner the
    next piece keeps there becomes a t-junction again."""
    seen = seen_faces(solids)
    out = []
    for fi, (bf, fs, fv) in enumerate(seen):
        for bg, gs, gv in seen[fi + 1:]:
            if bg == bf or gs['mat'] != fs['mat'] or plane_key(fs) != plane_key(gs) or (fs['u'], fs['v']) != (gs['u'], gs['v']):
                continue
            if any(seg_dist(c, a, b) < 0.01 and seg_dist(d, a, b) < 0.01 and seg_dist(c, d, d) > 0.01
                   for a, b in zip(fv, fv[1:] + fv[:1]) for c, d in zip(gv, gv[1:] + gv[:1])):
                out.append((fs['mat'], fv[0]))
    return out


def plane_key(s):
    return tuple(round(x, 4) for x in s['n']), round(s['d'], 2)


def coplanar(solids, mat, normal):
    """The distinct planes of drawn faces in `mat` facing `normal`."""
    out = set()
    for so in solids:
        for s, f in zip(so['sides'], faces(so)):
            if s['mat'] == mat and len(f) >= 3 and dot(s['n'], normal) > 0.999:
                out.add(plane_key(s))
    return out
