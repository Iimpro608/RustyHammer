"""Solid geometry for the checks of the free cut tools, from the VMF text of a solid alone: its sides, corners,
volume, and whether it is a proper closed convex block. Source's outward normal of a side is
(p2 - p0) x (p1 - p0).
"""
import re
from itertools import combinations

EPS = 1e-3


def sub(a, b):
    return [a[k] - b[k] for k in range(3)]


def dot(a, b):
    return sum(a[k] * b[k] for k in range(3))


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def unit(a):
    ln = dot(a, a) ** 0.5 or 1.0
    return [x / ln for x in a]


def sides(text):
    """Every side as a dict: n (outward unit normal), w (n . p), material, uaxis, vaxis, smooth."""
    out = []
    for blk in re.findall(r'side\s*\{(.*?)\}', text, re.S):
        pl = re.search(r'"plane" "([^"]+)"', blk)
        if not pl:
            continue
        p = [list(map(float, q.split())) for q in re.findall(r'\(([^)]+)\)', pl.group(1))]
        n = unit(cross(sub(p[2], p[0]), sub(p[1], p[0])))
        get = lambda k: (re.search(rf'"{k}" "([^"]*)"', blk) or [None, None])[1]
        out.append({'n': n, 'w': dot(n, p[0]), 'material': get('material'), 'uaxis': get('uaxis'), 'vaxis': get('vaxis'),
                    'smooth': get('smoothing_groups')})
    return out


def _meet(a, b, c):
    d = dot(a['n'], cross(b['n'], c['n']))
    if abs(d) < 1e-9:
        return None
    v = [a['w'] * x for x in cross(b['n'], c['n'])]
    v = [v[k] + b['w'] * cross(c['n'], a['n'])[k] + c['w'] * cross(a['n'], b['n'])[k] for k in range(3)]
    return [x / d for x in v]


def corners(text):
    """The corners of the solid, and for each side the corners on it."""
    ss = sides(text)
    pts = []
    for a, b, c in combinations(ss, 3):
        p = _meet(a, b, c)
        if p is None or any(dot(s['n'], p) - s['w'] > EPS for s in ss):
            continue
        if not any(dot(sub(p, q), sub(p, q)) < 1e-6 for q in pts):
            pts.append(p)
    on = [[p for p in pts if abs(dot(s['n'], p) - s['w']) < EPS] for s in ss]
    return pts, ss, on


def volume(text):
    pts, ss, on = corners(text)
    if not pts:
        return 0.0
    c = [sum(p[k] for p in pts) / len(pts) for k in range(3)]
    v = 0.0
    for s, face in zip(ss, on):
        if len(face) < 3:
            continue
        # the face's area times its distance from the middle, a third of it
        fc = [sum(p[k] for p in face) / len(face) for k in range(3)]
        u = unit(sub(face[0], fc))
        w = cross(s['n'], u)
        ring = sorted(face, key=lambda p: __import__('math').atan2(dot(sub(p, fc), w), dot(sub(p, fc), u)))
        area = 0.0
        for i in range(len(ring)):
            area += dot(cross(sub(ring[i], fc), sub(ring[(i + 1) % len(ring)], fc)), s['n']) / 2.0
        v += area * (s['w'] - dot(s['n'], c)) / 3.0
    return v


def fault(text):
    """None for a proper block, else what is wrong: a side that touches no face, a corner off the block,
    an edge under half a unit, or not closed (corners - edges + faces != 2)."""
    pts, ss, on = corners(text)
    if len(pts) < 4:
        return f'{len(pts)} corners'
    for s, face in zip(ss, on):
        if len(face) < 3:
            return f'side {s["n"]} is empty ({len(face)} corners)'
    edges = set()
    for i, j in combinations(range(len(pts)), 2):
        shared = sum(1 for face in on if any(p is pts[i] for p in face) and any(p is pts[j] for p in face))
        if shared >= 2:
            d = sub(pts[i], pts[j])
            if dot(d, d) < 0.25:
                return f'an edge of {dot(d, d) ** 0.5:.3f}'
            edges.add((i, j))
    if len(pts) - len(edges) + len(ss) != 2:
        return f'not closed: {len(pts)} corners, {len(edges)} edges, {len(ss)} sides'
    return None


def bounds(text):
    pts, _, _ = corners(text)
    return [min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)]


def inside(text, p, eps=0.01):
    return all(dot(s['n'], p) - s['w'] < -eps for s in sides(text))


BAD_LINE = re.compile(r'leak|invalid|no normal|duplicate plane|bad plane|mixed face|outside world|error', re.I)


def draft_build(e, F, check):
    """«Собрать» → «Черновик» through the card, waited for; the compilers' logs must be clean: no leak file,
    no line about a leak or a broken block. Returns the BSP path."""
    import glob, os, time
    e.click('tool:Собрать', frames=10)
    F.until(lambda: e.rect('build:go'), 20)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 400:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job and job.get('exit') == 0 and not job.get('error'), f'the draft build finished: {job and (job.get("exit"), job.get("error"), job.get("last_lines"))}')
    out = F.SB + '/out'
    lins = glob.glob(out + '/**/*.lin', recursive=True)
    check(not lins, f'no leak: {lins}')
    bad = []
    logs = [p for p in glob.glob(out + '/**/*.log', recursive=True) if 'vrad' not in os.path.basename(p).lower()]
    for p in logs:
        for ln in open(p, encoding='utf-8', errors='replace'):
            if BAD_LINE.search(ln) and 'error(s)' not in ln.lower():
                bad.append(f'{os.path.basename(p)}: {ln.strip()}')
    check(logs, f'the compiler logs are there: {logs}')
    check(not bad, f'the compiler logs are clean: {bad[:6]}')
    bsps = sorted(glob.glob(out + '/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bsps, 'a BSP came out')
    return bsps[-1] if bsps else None


def hidden_uncovered(texts, eps=0.02):
    """The nodraw sides of `texts` that no neighbour covers face to face: the same plane turned the other
    way with the same corners. Empty when every hidden joint sits on a neighbour, with no gap between."""
    faces = []
    for i, t in enumerate(texts):
        _, ss, on = corners(t)
        for s, face in zip(ss, on):
            faces.append((i, s, face))
    same = lambda a, b: len(a) == len(b) and all(any(dot(sub(p, q), sub(p, q)) < eps * eps for q in b) for p in a)
    bad = []
    for i, s, face in faces:
        if (s['material'] or '').upper() != 'TOOLS/TOOLSNODRAW':
            continue
        if not any(j != i and dot(s['n'], z['n']) < -0.9999 and abs(s['w'] + z['w']) < eps * 10 and same(face, f2) for j, z, f2 in faces):
            bad.append((i, s['n']))
    return bad


def bsp_brushes(path):
    """How many brushes a compiled BSP holds (lump 18, 12 bytes each)."""
    import struct
    with open(path, 'rb') as f:
        head = f.read(8 + 64 * 16)
    ofs, length = struct.unpack_from('<ii', head, 8 + 18 * 16)
    return length // 12


def solids_of(vmf):
    """Every world and entity solid of a VMF: {id: text}."""
    out = {}
    for m in re.finditer(r'\bsolid\s*\{', vmf):
        depth, i = 0, m.end() - 1
        while i < len(vmf):
            if vmf[i] == '{':
                depth += 1
            elif vmf[i] == '}':
                depth -= 1
                if depth == 0:
                    break
            i += 1
        t = vmf[m.start():i + 1]
        sid = re.search(r'"id" "(\d+)"', t)
        if sid:
            out[int(sid.group(1))] = t
    return out
