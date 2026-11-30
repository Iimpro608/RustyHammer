"""Water and ground light of a built map, read from the BSP (v20/21).

water(): leaves with water contents, LUMP_LEAFWATERDATA entries and faces drawn with a water material.
ground_light(): the lightmap of every displacement luxel with the height of the ground under it; a luxel's place
on the displacement is its share along the grid, as vrad lays a displacement lightmap out.
usage: bsp_moat.py <map.bsp> [floor z] [top-down picture.png]"""
import json, struct, sys

CONTENTS_WATER = 0x20


def _lump(d, i):
    o, n = struct.unpack_from('<ii', d, 8 + i * 16)
    return d[o:o + n]


def _names(d):
    data, tab = _lump(d, 43), _lump(d, 44)
    names = [data[o:data.index(b'\0', o)].decode('latin1') for o in struct.unpack('<%di' % (len(tab) // 4), tab)]
    td = _lump(d, 2)
    texdata = [struct.unpack_from('<i', td, i * 32 + 12)[0] for i in range(len(td) // 32)]
    ti = _lump(d, 6)
    return [names[texdata[struct.unpack_from('<i', ti, i * 72 + 68)[0]]] for i in range(len(ti) // 72)]


def _faces(d):
    fc = _lump(d, 7)
    for i in range(len(fc) // 56):
        plane, side, onnode, firstedge, numedges, texinfo, disp, fog = struct.unpack_from('<HBBihhhh', fc, i * 56)
        lofs = struct.unpack_from('<i', fc, i * 56 + 20)[0]
        size = struct.unpack_from('<2i', fc, i * 56 + 36)
        yield dict(texinfo=texinfo, disp=disp, firstedge=firstedge, numedges=numedges, lofs=lofs, size=size)


def _verts(d):
    vb, eb, sb = _lump(d, 3), _lump(d, 12), _lump(d, 13)
    V = [struct.unpack_from('<3f', vb, i * 12) for i in range(len(vb) // 12)]
    E = [struct.unpack_from('<2H', eb, i * 4) for i in range(len(eb) // 4)]
    SE = struct.unpack('<%di' % (len(sb) // 4), sb)
    return lambda f: [V[E[e][0]] if e >= 0 else V[E[-e][1]] for e in SE[f['firstedge']:f['firstedge'] + f['numedges']]]


def _meets(lo, hi, box):
    """Boxes `lo`..`hi` and `box` = (lo, hi) overlap; any box meets None."""
    return box is None or all(lo[k] <= box[1][k] and hi[k] >= box[0][k] for k in range(3))


def water(path, box=None):
    """Water of the map, or only the water that meets `box` = ((x, y, z), (x, y, z))."""
    d = open(path, 'rb').read()
    names = _names(d)
    lv = _lump(d, 10)
    leaves = []
    for i in range(len(lv) // 32):
        c = struct.unpack_from('<i', lv, i * 32)[0]
        lo, hi = struct.unpack_from('<3h', lv, i * 32 + 8), struct.unpack_from('<3h', lv, i * 32 + 14)
        if c & CONTENTS_WATER and _meets(lo, hi, box):
            leaves.append(i)
    verts = _verts(d)
    faces = []
    for f in _faces(d):
        if f['texinfo'] < 0 or 'water' not in names[f['texinfo']].lower():
            continue
        v = verts(f)
        if _meets([min(p[k] for p in v) for k in range(3)], [max(p[k] for p in v) for k in range(3)], box):
            faces.append(names[f['texinfo']])
    # LUMP_LEAFWATERDATA is one entry per water volume, read through the leaves' leafWaterDataID
    ids = {struct.unpack_from('<h', lv, i * 32 + 28)[0] for i in leaves} - {-1}
    return {'leafwaterdata': len(_lump(d, 36)) // 12, 'volumes': len(ids), 'water_leaves': len(leaves),
            'water_faces': len(faces), 'materials': sorted(set(faces))}


def ground_light(path):
    """[(x, y, z, brightness)] of every displacement luxel; brightness is the mean of r, g, b times 2^exponent."""
    d = open(path, 'rb').read()
    vb, eb, sb = _lump(d, 3), _lump(d, 12), _lump(d, 13)
    V = [struct.unpack_from('<3f', vb, i * 12) for i in range(len(vb) // 12)]
    E = [struct.unpack_from('<2H', eb, i * 4) for i in range(len(eb) // 4)]
    SE = struct.unpack('<%di' % (len(sb) // 4), sb)
    light, di, dv = _lump(d, 8), _lump(d, 26), _lump(d, 33)
    out = []
    lerp = lambda a, b, t: [a[q] + (b[q] - a[q]) * t for q in range(3)]
    for f in _faces(d):
        if f['disp'] < 0 or f['lofs'] < 0 or f['numedges'] != 4:
            continue
        pts = []
        for k in range(4):
            e = SE[f['firstedge'] + k]
            pts.append(V[E[e][0]] if e >= 0 else V[E[-e][1]])
        sx, sy, sz, vstart, _, power = struct.unpack_from('<3f3i', di, f['disp'] * 176)
        n = (1 << power) + 1
        s0 = min(range(4), key=lambda k: sum((pts[k][q] - (sx, sy, sz)[q]) ** 2 for q in range(3)))
        p = [pts[(s0 + k) % 4] for k in range(4)]
        grid = []
        for r in range(n):
            a, b = lerp(p[0], p[1], r / (n - 1)), lerp(p[3], p[2], r / (n - 1))
            row = []
            for c in range(n):
                base = lerp(a, b, c / (n - 1))
                vx, vy, vz, dist = struct.unpack_from('<4f', dv, (vstart + r * n + c) * 20)
                row.append((base[0] + vx * dist, base[1] + vy * dist, base[2] + vz * dist))
            grid.append(row)
        su, sv = f['size']
        for v in range(sv + 1):
            for u in range(su + 1):
                R, C = v / sv * (n - 1), u / su * (n - 1)
                r0, c0 = min(int(R), n - 2), min(int(C), n - 2)
                a, b = R - r0, C - c0
                P = [grid[r0][c0][q] * (1 - a) * (1 - b) + grid[r0 + 1][c0][q] * a * (1 - b) + grid[r0][c0 + 1][q] * (1 - a) * b + grid[r0 + 1][c0 + 1][q] * a * b for q in range(3)]
                cr, cg, cb, ex = struct.unpack_from('<BBBb', light, f['lofs'] + 4 * (v * (su + 1) + u))
                out.append((P[0], P[1], P[2], (cr + cg + cb) / 3 * 2.0 ** ex))
    return out


def bands(lux, floor, box=None):
    """Mean brightness and the share of black luxels: undug ground, dug ground above `floor`, dug ground below it;
    the dug ground only inside `box` (x, y) when given."""
    groups = {}
    for x, y, z, br in lux:
        if z <= -4 and box is not None and not (box[0][0] <= x <= box[1][0] and box[0][1] <= y <= box[1][1]):
            continue
        k = 'flat' if z > -4 else ('dug_above_floor' if z > floor else 'dug_below_floor')
        groups.setdefault(k, []).append(br)
    return {k: {'n': len(v), 'mean': round(sum(v) / len(v), 1), 'black': round(sum(1 for x in v if x < 2) / len(v), 3)} for k, v in groups.items()}


def picture(lux, path, half=2048):
    from PIL import Image
    im = Image.new('L', (256, 256), 0)
    px, s = im.load(), 2 * half / 256
    top = max(l[3] for l in lux) or 1
    for x, y, z, br in lux:
        X, Y = int((x + half) / s), int((half - y) / s)
        if 0 <= X < 256 and 0 <= Y < 256:
            px[X, Y] = min(255, int(br * 255 / top))
    im.resize((512, 512), Image.NEAREST).save(path)


if __name__ == '__main__':
    lux = ground_light(sys.argv[1])
    print(json.dumps({'water': water(sys.argv[1]), 'ground': bands(lux, float(sys.argv[2]) if len(sys.argv) > 2 else -64)}, indent=1))
    if len(sys.argv) > 3:
        picture(lux, sys.argv[3])
