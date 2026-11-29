"""Seams between terrain patches in a VMF, read from the text (independent of the editor).

Two patches meet where a border vertex of one sits at the same spot as a border vertex of the other (a weld), or
inside one of its border edges (a T-junction, finer patch against a coarser one). `pairs` lists every such
meeting with its height gap; comparing the lists of two files of the same map shows seams a change opened."""
import math, sys
from collections import defaultdict
import terrain_h as T

NEAR = 16.0     # a gap above this is another surface (a cliff top over its foot, a cave under a hill)
XY = 0.05


def verts(p):
    last = p.n - 1
    return {(r, c): p.pos[r][c] for r in range(p.n) for c in range(p.n) if r in (0, last) or c in (0, last)}


def edges(p):
    last = p.n - 1
    return [[(0, c) for c in range(p.n)], [(last, c) for c in range(p.n)], [(r, 0) for r in range(p.n)], [(r, last) for r in range(p.n)]]


def pairs(path, box=None):
    """{(kind, patch a, vertex of a, patch b, where on b): gap}; patches are indexed in file order."""
    t = T.Terrain(path)
    ps = t.patches
    vs = [verts(p) for p in ps]
    inside = (lambda x, y: True) if box is None else (lambda x, y: box[0] <= x <= box[2] and box[1] <= y <= box[3])
    grid = defaultdict(list)
    for i, v in enumerate(vs):
        for k, (x, y, z) in v.items():
            if inside(x, y):
                grid[(math.floor(x), math.floor(y))].append((i, k, x, y, z))

    def near(x0, y0, x1, y1):
        for gx in range(math.floor(x0) - 1, math.floor(x1) + 2):
            for gy in range(math.floor(y0) - 1, math.floor(y1) + 2):
                yield from grid.get((gx, gy), ())

    out = {}
    for cell in list(grid.values()):
        for i, ki, x, y, zi in cell:
            for j, kj, qx, qy, zj in near(x, y, x, y):
                if (i, ki) < (j, kj) and i != j and abs(qx - x) <= XY and abs(qy - y) <= XY:
                    out[('weld', i, ki, j, kj)] = abs(zi - zj)
    for i, p in enumerate(ps):
        for e in edges(p):
            for a, b in zip(e, e[1:]):
                (ax, ay, az), (bx, by, bz) = vs[i][a], vs[i][b]
                if not inside((ax + bx) / 2, (ay + by) / 2):
                    continue
                L2 = (bx - ax) ** 2 + (by - ay) ** 2
                if L2 < 1e-6:
                    continue
                for j, kj, qx, qy, z in near(min(ax, bx), min(ay, by), max(ax, bx), max(ay, by)):
                    if j == i:
                        continue
                    s = ((qx - ax) * (bx - ax) + (qy - ay) * (by - ay)) / L2
                    if s <= 1e-4 or s >= 1 - 1e-4:
                        continue
                    fx, fy = ax + (bx - ax) * s, ay + (by - ay) * s
                    if abs(qx - fx) <= XY and abs(qy - fy) <= XY:
                        out[('tjoint', j, kj, i, (a, b))] = abs(z - (az + (bz - az) * s))
    return out


def border(ps, new_i):
    """Every border vertex of patch `new_i` against the surface of the neighbours that cover its spot: [(vertex,
    (x, y, z), gap or None)]. The gap is to the neighbour surface nearest in height, so a missing neighbour or one
    left high above shows as a gap, not as a meeting that is not counted."""
    p = ps[new_i]
    out = []
    for k, (x, y, z) in sorted(verts(p).items()):
        hs = [h for j, q in enumerate(ps) if j != new_i for h in [q.height(x, y)] if h is not None]
        out.append((k, (x, y, z), min((abs(h - z) for h in hs), default=None)))
    return out


def opened(before, after, tol=0.01):
    """Meetings of the same surface (gap under NEAR before) whose gap grew."""
    return sorted(((k, g0, after[k]) for k, g0 in before.items() if g0 < NEAR and k in after and after[k] > g0 + tol), key=lambda x: -x[2])


def worst(ps):
    w = [g for k, g in ps.items() if k[0] == 'weld' and g < NEAR]
    t = [g for k, g in ps.items() if k[0] == 'tjoint' and g < NEAR]
    return max(w, default=0.0), max(t, default=0.0), sum(1 for g in w + t if g > 0.01)


if __name__ == '__main__':
    box = tuple(map(float, sys.argv[-1].split(','))) if len(sys.argv) > 2 and ',' in sys.argv[-1] else None
    if len(sys.argv) > 2 and ',' not in sys.argv[2]:
        a, b = pairs(sys.argv[1], box), pairs(sys.argv[2], box)
        op = opened(a, b)
        print(f'opened {len(op)}')
        for x in op[:10]:
            print(x)
    else:
        w, t, n = worst(pairs(sys.argv[1], box))
        print(f'weld {w:.4f}  tjoint {t:.4f}  gaps over 0.01: {n}')
