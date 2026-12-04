"""Displacement lighting of a compiled BSP: the neighbour tables vbsp wrote, and every luxel of the ground placed
on the world grid, so a seam between two squares can be measured.

A displacement's lightmap is not laid out by its texinfo: (size + 1) luxels run evenly from edge to edge, rows
from the start corner. Both squares on a shared edge store a luxel there, and after vrad smooths across the
neighbours the two should be equal. Lumps are read as vbsp writes them, uncompressed. Usage: disp_light.py <bsp>"""
import struct, sys

FACE, DISP, LDR_LIGHT, HDR_LIGHT, HDR_FACES = 7, 26, 8, 53, 58


def lump(d, i):
    o, n, _v, _c = struct.unpack_from('<iiii', d, 8 + i * 16)
    return d[o:o + n]


def luxel(buf, k):
    """ColorRGBExp32 as a luminance."""
    r, g, b, e = struct.unpack_from('<BBBb', buf, k * 4)
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) * 2.0 ** e


def disps(d):
    """Per dispinfo: start corner, power, its face and the neighbour indices of each edge and corner."""
    raw = lump(d, DISP)
    out = []
    for k in range(len(raw) // 176):
        b = k * 176
        edges = []
        for e in range(4):
            subs = [struct.unpack_from('<H', raw, b + 48 + e * 12 + s * 6)[0] for s in range(2)]
            edges.append([n for n in subs if n != 0xFFFF])
        corners = []
        for c in range(4):
            o = b + 96 + c * 10
            corners.append(list(struct.unpack_from('<4H', raw, o)[:raw[o + 8]]))
        out.append({'start': struct.unpack_from('<3f', raw, b), 'power': struct.unpack_from('<i', raw, b + 20)[0],
                    'face': struct.unpack_from('<H', raw, b + 36)[0], 'edges': edges, 'corners': corners})
    return out


def face_xy(d, faces, k):
    """x and y spans of face k from its vertices."""
    vert, edg, surf = lump(d, 3), lump(d, 12), lump(d, 13)
    fe, ne = struct.unpack_from('<ih', faces, k * 56 + 4)
    xs, ys = [], []
    for q in range(ne):
        se = struct.unpack_from('<i', surf, (fe + q) * 4)[0]
        v = struct.unpack_from('<2H', edg, abs(se) * 4)[0 if se >= 0 else 1]
        x, y, _z = struct.unpack_from('<3f', vert, v * 12)
        xs.append(x)
        ys.append(y)
    return (min(xs), max(xs)), (min(ys), max(ys))


def ground(path, hdr=False, skip=()):
    """{(x, y): [luminance per face that stores a luxel there]} over every displacement, or None without lighting;
    also the count of exactly black luxels and of displacement faces that have a lightmap."""
    d = open(path, 'rb').read()
    light = lump(d, HDR_LIGHT if hdr else LDR_LIGHT)
    if not light:
        return None, 0, 0
    faces = lump(d, HDR_FACES if hdr else FACE)
    pts, black, lit = {}, 0, 0
    for k in range(len(faces) // 56):
        b = k * 56
        if struct.unpack_from('<h', faces, b + 12)[0] < 0:
            continue
        ofs = struct.unpack_from('<i', faces, b + 20)[0]
        if ofs < 0:
            continue
        lit += 1
        sw, sh = struct.unpack_from('<2i', faces, b + 36)
        (x0, x1), (y0, y1) = face_xy(d, faces, k)
        for t in range(sh + 1):
            for s in range(sw + 1):
                v = luxel(light, ofs // 4 + t * (sw + 1) + s)
                key = (round(x0 + (x1 - x0) * s / sw, 2), round(y0 + (y1 - y0) * t / sh, 2))
                if any(a <= key[0] <= c and b_ <= key[1] <= e for a, b_, c, e in skip):
                    continue
                black += v == 0
                pts.setdefault(key, []).append(v)
    return pts, black, lit


def edge_steps(pts):
    """Relative difference between the luxels two squares store at the same point of their shared edge."""
    out = []
    for vs in pts.values():
        if len(vs) >= 2 and max(vs) > 0:
            out.append((max(vs) - min(vs)) / max(vs))
    return sorted(out)


def neighbours(d, ds):
    """Displacements whose edge links differ from the squares that really touch them along an edge, and those whose
    start is not the low corner of their face (the luxel layout above holds only for those)."""
    faces = lump(d, FACE)
    boxes = [face_xy(d, faces, x['face']) for x in ds]
    wrong, odd = [], []
    for i, ((ax0, ax1), (ay0, ay1)) in enumerate(boxes):
        if abs(ds[i]['start'][0] - ax0) > 0.5 or abs(ds[i]['start'][1] - ay0) > 0.5:
            odd.append(i)
        touch = set()
        for j, ((bx0, bx1), (by0, by1)) in enumerate(boxes):
            if i == j:
                continue
            side_x = (abs(ax1 - bx0) < 0.5 or abs(bx1 - ax0) < 0.5) and min(ay1, by1) - max(ay0, by0) > 0.5
            side_y = (abs(ay1 - by0) < 0.5 or abs(by1 - ay0) < 0.5) and min(ax1, bx1) - max(ax0, bx0) > 0.5
            if side_x or side_y:
                touch.add(j)
        linked = {n for e in ds[i]['edges'] for n in e}
        if linked != touch:
            wrong.append((i, sorted(linked), sorted(touch)))
    return wrong, odd


def report(path, skip=()):
    """skip: (x0, y0, x1, y1) boxes on the ground that something stands on: covered luxels are rightly black."""
    d = open(path, 'rb').read()
    ds = disps(d)
    wrong, odd = neighbours(d, ds)
    faces = lump(d, FACE)
    lit = sum(1 for x in ds if struct.unpack_from('<i', faces, x['face'] * 56 + 20)[0] >= 0)
    r = {'disps': len(ds), 'powers': sorted({x['power'] for x in ds}), 'lit': lit,
         'lonely_edges': sum(1 for x in ds for e in x['edges'] if not e), 'wrong_links': wrong[:5], 'wrong_count': len(wrong),
         'start_not_low_corner': len(odd)}
    for tag, hdr in (('ldr', False), ('hdr', True)):
        pts, black, lit = ground(path, hdr, skip)
        if pts is None:
            r[tag] = None
            continue
        st = edge_steps(pts)
        r[tag] = {'faces': lit, 'luxels': sum(len(v) for v in pts.values()), 'black': black, 'shared': len(st),
                  'step_p99': st[int(len(st) * 0.99)] if st else 0.0, 'step_max': st[-1] if st else 0.0}
    return r


if __name__ == '__main__':
    import json
    print(json.dumps(report(sys.argv[1]), indent=1))
