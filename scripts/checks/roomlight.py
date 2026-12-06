"""Light the build stored on the faces inside a box of a compiled BSP: every non-displacement face whose vertices all lie
in the box, with its lightmap read luxel by luxel (LDR and HDR). A closed room with no lamp inside should come out
black from the sky; a slit lets sky light in, and the luxels by it show it.
`luxels` places every luxel in the world, so a box can take only what shows in a room: a luxel a little over the
ceiling's underside still tints the wall under it, the game blends neighbouring luxels.
Usage: roomlight.py <bsp> x0 y0 z0 x1 y1 z1"""
import struct, sys

PLANE, FACE, LDR_LIGHT, HDR_LIGHT, HDR_FACES = 1, 7, 8, 53, 58
TEXINFO, VERT, EDGE, SURFEDGE = 6, 3, 12, 13
SURF_SKY, SURF_NODRAW, SURF_NOLIGHT = 0x4, 0x80, 0x400


def lump(d, i):
    o, n, _v, _c = struct.unpack_from('<iiii', d, 8 + i * 16)
    return d[o:o + n]


def lum(buf, k):
    r, g, b, e = struct.unpack_from('<BBBb', buf, k * 4)
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) * 2.0 ** e


def _faces(d, fl, ll):
    """(verts, flags, samples, (texinfo, plane, mins, size)) per lit non-displacement face."""
    vert, edg, surf, ti = lump(d, VERT), lump(d, EDGE), lump(d, SURFEDGE), lump(d, TEXINFO)
    for k in range(len(fl) // 56):
        plane = struct.unpack_from('<H', fl, k * 56)[0]
        fe, ne, tex, disp = struct.unpack_from('<ihhh', fl, k * 56 + 4)
        if disp != -1:
            continue
        flags = struct.unpack_from('<i', ti, tex * 72 + 64)[0]
        if flags & (SURF_SKY | SURF_NODRAW | SURF_NOLIGHT):
            continue
        pts = []
        for q in range(ne):
            se = struct.unpack_from('<i', surf, (fe + q) * 4)[0]
            v = struct.unpack_from('<2H', edg, abs(se) * 4)[0 if se >= 0 else 1]
            pts.append(struct.unpack_from('<3f', vert, v * 12))
        styles = fl[k * 56 + 16:k * 56 + 20]
        ofs = struct.unpack_from('<i', fl, k * 56 + 20)[0]
        mins = struct.unpack_from('<2i', fl, k * 56 + 28)
        sw, sh = struct.unpack_from('<2i', fl, k * 56 + 36)
        if not pts or ofs < 0 or styles[0] == 255:
            continue
        n = (sw + 1) * (sh + 1)
        vals = [lum(ll, ofs // 4 + i) for i in range(n) if ofs + i * 4 + 4 <= len(ll)]
        if vals:
            yield pts, vals, (tex, plane, mins, (sw, sh))


def faces_in(path, lo, hi, pad=0.5, skip_above=None):
    """[{'verts', 'luxels', 'max', 'mean'}] per lit face inside lo..hi, for LDR and HDR: {'ldr': [...], 'hdr': [...]}.
    `skip_above`: leave out faces lying wholly at or over this height (the outside top of the ceiling)."""
    d = open(path, 'rb').read()
    out = {}
    for tag, fl, ll in (('ldr', lump(d, FACE), lump(d, LDR_LIGHT)), ('hdr', lump(d, HDR_FACES), lump(d, HDR_LIGHT))):
        if not fl or not ll:
            out[tag] = None
            continue
        rows = []
        for pts, vals, _ in _faces(d, fl, ll):
            if not all(lo[i] - pad <= p[i] <= hi[i] + pad for p in pts for i in range(3)):
                continue
            if skip_above is not None and min(p[2] for p in pts) >= skip_above:
                continue
            rows.append({'verts': pts, 'luxels': len(vals), 'max': max(vals), 'mean': sum(vals) / len(vals)})
        out[tag] = rows
    return out


def _solve(a, b):
    """x of a·x = b for a 3×3 a."""
    det = lambda m: (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                     + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))
    D = det(a)
    if abs(D) < 1e-9:
        return None
    out = []
    for c in range(3):
        m = [list(r) for r in a]
        for r in range(3):
            m[r][c] = b[r]
        out.append(det(m) / D)
    return out


def luxels(path, lo, hi, pad=0.5, tag='ldr'):
    """[(world point, brightness, face normal)] of every luxel of a lit face that lies in lo..hi."""
    d = open(path, 'rb').read()
    fl, ll = (lump(d, FACE), lump(d, LDR_LIGHT)) if tag == 'ldr' else (lump(d, HDR_FACES), lump(d, HDR_LIGHT))
    if not fl or not ll:
        return None
    planes, ti = lump(d, PLANE), lump(d, TEXINFO)
    out = []
    for pts, vals, (tex, plane, mins, (sw, sh)) in _faces(d, fl, ll):
        flo = [min(p[i] for p in pts) for i in range(3)]
        fhi = [max(p[i] for p in pts) for i in range(3)]
        if any(fhi[i] < lo[i] - pad or flo[i] > hi[i] + pad for i in range(3)):
            continue
        nrm = struct.unpack_from('<3f', planes, plane * 20)
        dist = struct.unpack_from('<f', planes, plane * 20 + 12)[0]
        lv = struct.unpack_from('<8f', ti, tex * 72 + 32)
        for j in range(sh + 1):
            for i in range(sw + 1):
                k = j * (sw + 1) + i
                if k >= len(vals):
                    continue
                p = _solve([lv[0:3], lv[4:7], nrm], [mins[0] + i - lv[3], mins[1] + j - lv[7], dist])
                if p and all(lo[a] - pad <= p[a] <= hi[a] + pad for a in range(3)):
                    out.append((p, vals[k], nrm))
    return out


def _clip(poly, k, sign, at):
    """poly (2-D) cut to the side sign*(x[k] - at) <= 0."""
    out = []
    for a, b in zip(poly, poly[1:] + poly[:1]):
        da, db = sign * (a[k] - at), sign * (b[k] - at)
        if da <= 0:
            out.append(a)
        if (da < 0) != (db < 0) and da != db:
            t = da / (da - db)
            out.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
    return out


def _area(poly):
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(poly, poly[1:] + poly[:1]))) / 2


def seen(path, lo, hi, pad=0.5):
    """[(world point, brightness, face normal)] of the luxels in lo..hi that tint what is drawn: a luxel is drawn into
    the face within one luxel of it, so the row just past an edge counts and the rows further out, which the
    lightmap only pads with, do not."""
    d = open(path, 'rb').read()
    fl, ll = lump(d, FACE), lump(d, LDR_LIGHT)
    planes, ti = lump(d, PLANE), lump(d, TEXINFO)
    out = []
    for pts, vals, (tex, plane, mins, (sw, sh)) in _faces(d, fl, ll):
        flo = [min(p[i] for p in pts) for i in range(3)]
        fhi = [max(p[i] for p in pts) for i in range(3)]
        if any(fhi[i] < lo[i] - 16 or flo[i] > hi[i] + 16 for i in range(3)):
            continue
        nrm = struct.unpack_from('<3f', planes, plane * 20)
        dist = struct.unpack_from('<f', planes, plane * 20 + 12)[0]
        lv = struct.unpack_from('<8f', ti, tex * 72 + 32)
        uv = [(sum(lv[a] * p[a] for a in range(3)) + lv[3] - mins[0], sum(lv[4 + a] * p[a] for a in range(3)) + lv[7] - mins[1]) for p in pts]
        for j in range(sh + 1):
            for i in range(sw + 1):
                k = j * (sw + 1) + i
                if k >= len(vals):
                    continue
                q = uv
                for ax, sg, at in ((0, -1, i - 0.999), (0, 1, i + 0.999), (1, -1, j - 0.999), (1, 1, j + 0.999)):
                    q = _clip(q, ax, sg, at)
                    if len(q) < 3:
                        break
                if len(q) < 3 or _area(q) < 1e-4:
                    continue
                # placed where it is drawn: a row centred past the face's edge still tints the face inside the box
                cr = [(q[m][0] * q[m - 1][1] - q[m - 1][0] * q[m][1], q[m], q[m - 1]) for m in range(len(q))]
                a6 = 3 * sum(c for c, _, _ in cr)
                cu, cv = (sum(c * (u[k] + w[k]) for c, u, w in cr) / a6 for k in (0, 1))
                p = _solve([lv[0:3], lv[4:7], nrm], [mins[0] + cu - lv[3], mins[1] + cv - lv[7], dist])
                if p and all(lo[a] - pad <= p[a] <= hi[a] + pad for a in range(3)):
                    out.append((p, vals[k], nrm))
    return out


def summary(path, lo, hi, skip_above=None):
    """{'ldr'|'hdr': {'faces', 'luxels', 'max', 'mean', 'lit'}} where lit counts luxels brighter than 1 (of 255)."""
    r = {}
    for tag, rows in faces_in(path, lo, hi, skip_above=skip_above).items():
        if rows is None:
            r[tag] = None
            continue
        lux = sum(x['luxels'] for x in rows)
        r[tag] = {'faces': len(rows), 'luxels': lux, 'max': max((x['max'] for x in rows), default=0.0),
                  'mean': sum(x['mean'] * x['luxels'] for x in rows) / max(lux, 1)}
    return r


def shown(path, lo, hi, flat_below=None):
    """{'luxels', 'max', 'mean', 'lit'} of the luxels in lo..hi: what the room shows (LDR). `flat_below`: floors and
    ceilings count only under this height, so the top of the ceiling, out under the sky, is left out while the
    walls' luxel row over the ceiling's underside, which tints the wall under it, is in."""
    v = [b for p, b, n in luxels(path, lo, hi) or [] if flat_below is None or abs(n[2]) < 0.5 or p[2] < flat_below]
    return {'luxels': len(v), 'max': max(v, default=0.0), 'mean': sum(v) / max(len(v), 1), 'lit': sum(1 for b in v if b > 1.0)}


if __name__ == '__main__':
    a = [float(x) for x in sys.argv[2:8]]
    print(summary(sys.argv[1], a[:3], a[3:]))
    print(shown(sys.argv[1], a[:3], a[3:]))
