"""Every built part stands on the ground or on another part: no air under its bottom anywhere along it.

Asks the editor's «gap» probe (the ground and the other parts under a point, the part's own brushes left
out) along each part's underside. Roofs sit on the tops of their walls. Floors and ceilings of a room are
carried by its walls and are not probed; a free floor is.
usage: from onground import stands; stands(ed, check, 'label')"""


def along(a, b, step=16.0):
    l = ((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2) ** 0.5
    n = max(1, int(l // step))
    return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]


def inside(poly, inset=4.0, k=4):
    xs, ys = [p[0] for p in poly], [p[1] for p in poly]
    x0, x1, y0, y1 = min(xs) + inset, max(xs) - inset, min(ys) + inset, max(ys) - inset
    return [(x0 + (x1 - x0) * i / k, y0 + (y1 - y0) * j / k) for i in range(k + 1) for j in range(k + 1)]


def underside(p):
    k = p['kind']
    if k == 'wall':
        return along(p['a'], p['b']), p['bottom']
    if k in ('fence', 'stair', 'ramp'):
        return along(p['a'], p['b']), p['z'][0]
    if k == 'found' or (k == 'floor' and not p.get('group')):
        return inside(p['poly']), p['z'][0]
    return None


def stands(ed, check, label, tol=1.0):
    ps = ed.house(op='info')['parts']
    bad = []
    for p in ps:
        u = underside(p)
        if u is None:
            continue
        pts, z = u
        r = ed.house(op='gap', ent=p['ent'], pts=[[q[0], q[1], z] for q in pts])['gap']
        worst = max((g if g is not None else float('inf')) for g in r)
        if worst > tol:
            bad.append(f"{p['kind']} {p.get('a') or p['poly'][0]} bottom {z:g}: {worst:g} of air")
    walls = [p for p in ps if p['kind'] == 'wall']
    for r in (p for p in ps if p['kind'] == 'roof'):
        xs, ys = [q[0] for q in r['poly']], [q[1] for q in r['poly']]
        box = lambda q: min(xs) - 0.5 <= q[0] <= max(xs) + 0.5 and min(ys) - 0.5 <= q[1] <= max(ys) + 0.5
        tops = [w['top'] for w in walls if box(w['a']) and box(w['b'])]
        # a taller neighbour's shared wall may rise through the eaves; no wall under the roof is lower than it
        if not tops or abs(r['z'] - min(tops)) > tol:
            bad.append(f"roof {r['poly'][0]} at {r['z']:g} over wall tops {sorted(set(tops))}")
    check(not bad, f'{label}: {len(ps)} parts stand on the ground or on each other' + ('' if not bad else ': ' + '; '.join(bad[:6])))
