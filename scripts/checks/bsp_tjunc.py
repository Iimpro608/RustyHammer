"""Which faces of a BSP carry t-junction primitives inside a box: index count per material and face
direction, and the worst faces. Used to see where a built house spends the primindices lump.
usage: bsp_tjunc.py [-v] [--grid N] <bsp> x0 y0 x1 y1 [z0 z1]
--grid N: also the hottest N-unit cells of the box with their top materials."""
import collections, struct, sys


def lump(b, i):
    ofs, ln = struct.unpack('<ii', b[8 + i * 16: 16 + i * 16])
    return b[ofs:ofs + ln]


def main(path, box):
    b = open(path, 'rb').read()
    planes = [struct.unpack('<4fi', x) for x in iter_chunks(lump(b, 1), 20)]
    verts = [struct.unpack('<3f', x) for x in iter_chunks(lump(b, 3), 12)]
    edges = [struct.unpack('<2H', x) for x in iter_chunks(lump(b, 12), 4)]
    surf = struct.unpack(f'<{len(lump(b, 13)) // 4}i', lump(b, 13))
    texinfo = [struct.unpack('<16f2i', x) for x in iter_chunks(lump(b, 6), 72)]
    texdata = [struct.unpack('<3f5i', x) for x in iter_chunks(lump(b, 2), 32)]
    tab = struct.unpack(f'<{len(lump(b, 44)) // 4}i', lump(b, 44))
    sdata = lump(b, 43)
    prims = [struct.unpack('<B x 4H', x) for x in iter_chunks(lump(b, 37), 10)]

    def tname(ti):
        td = texdata[texinfo[ti][17]]
        o = tab[td[3]]
        return sdata[o:sdata.index(b'\0', o)].decode('latin1')

    by = collections.Counter()
    cells = collections.defaultdict(collections.Counter)
    worst = []
    total = inside = 0
    for x in iter_chunks(lump(b, 7), 56):
        pn, side, on, fe, ne, ti, di, fog = struct.unpack('<HBBihhhh', x[:16])
        nprim, fprim = struct.unpack('<HH', x[48:52])
        if not nprim:
            continue
        idx = sum(prims[fprim + k][2] for k in range(nprim))
        total += idx
        pts = []
        for k in range(ne):
            e = surf[fe + k]
            pts.append(verts[edges[e][0] if e >= 0 else edges[-e][1]])
        c = [sum(p[i] for p in pts) / len(pts) for i in range(3)]
        if not (box[0] <= c[0] <= box[2] and box[1] <= c[1] <= box[3] and box[4] <= c[2] <= box[5]):
            continue
        inside += idx
        n = planes[pn][:3]
        if side:
            n = tuple(-v for v in n)
        d = 'up' if n[2] > 0.7 else 'down' if n[2] < -0.7 else 'slope' if abs(n[2]) > 0.2 else 'side'
        by[(tname(ti), d)] += idx
        cell = (int(c[0] // GRID), int(c[1] // GRID)) if GRID else None
        if cell:
            cells[cell][tname(ti)] += idx
        worst.append((idx, tname(ti), d, ne, [round(v) for v in c], [tuple(round(v, 1) for v in q) for q in pts]))
    print(f'primindices: {total} in the map, {inside} in the box')
    for (t, d), n in by.most_common(20):
        print(f'  {n:6d}  {d:5s}  {t}')
    for cell, m in sorted(cells.items(), key=lambda kv: -sum(kv[1].values()))[:12]:
        x, y = cell[0] * GRID, cell[1] * GRID
        print(f'  cell {x},{y} +{GRID}: {sum(m.values())}  ' + ', '.join(f'{t} {n}' for t, n in m.most_common(3)))
    for w in sorted(worst, reverse=True)[:15]:
        print('   face', w[:5])
        if VERBOSE:
            print('        ', w[5])


def iter_chunks(data, n):
    return (data[i:i + n] for i in range(0, len(data) - n + 1, n))


VERBOSE = '-v' in sys.argv
GRID = 0
if __name__ == '__main__':
    a = [x for x in sys.argv if x != '-v']
    if '--grid' in a:
        i = a.index('--grid')
        GRID = float(a[i + 1])
        del a[i:i + 2]
    box = [float(v) for v in a[2:6]] + ([float(a[6]), float(a[7])] if len(a) > 7 else [-1e9, 1e9])
    main(a[1], box)
