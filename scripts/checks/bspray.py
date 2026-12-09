"""Compiled maps for the «Оптимизация» checks: the map compilers on sandbox copies, BSP lump sizes, and what a
player sees — rays cast from points in the open against the drawn faces of the BSP, first front face hit."""
import math, os, struct, subprocess

T = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'
BELOW_NORMAL = 0x00004000
SURF_SKY, SURF_NODRAW = 0x4, 0x80


def compile_map(vmf, vis=True, rad=True, extra_vbsp=()):
    """vbsp++ (+ vvis++ -fast, + vrad++ -fast) next to the VMF. Returns (bsp path or None, log text)."""
    base = os.path.splitext(vmf)[0]
    log = []
    steps = [['vbsp++.exe', *extra_vbsp]]
    if vis:
        steps.append(['vvis++.exe', '-fast'])
    if rad:
        steps.append(['vrad++.exe', '-fast'])
    for exe, *flags in steps:
        p = subprocess.run([f'{T}/{exe}', '-game', GAME, '-threads', '6', *flags, base], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           timeout=1800, creationflags=BELOW_NORMAL)
        txt = p.stdout.decode('utf-8', 'replace')
        log.append(f'== {exe} exit {p.returncode}\n{txt}')
        if p.returncode != 0 or 'leaked' in txt.lower():
            break
    text = '\n'.join(log)
    open(base + '.compile.log', 'w', encoding='utf-8').write(text)
    return (base + '.bsp' if os.path.exists(base + '.bsp') else None), text


class Bsp:
    def __init__(self, path):
        self.b = open(path, 'rb').read()

    def lump(self, i):
        off, ln, _, _ = struct.unpack_from('<iiii', self.b, 8 + 16 * i)
        return self.b[off:off + ln]

    def count(self, i, size):
        return len(self.lump(i)) // size

    def faces_n(self):
        return self.count(7, 56)

    def lighting(self):
        return len(self.lump(8))

    def leaves_n(self):
        return self.count(10, 32)

    def static_fades(self):
        """[(model, fade min, fade max)] of every static prop in the game lump 'sprp'."""
        gl = self.lump(35)
        n = struct.unpack_from('<i', gl, 0)[0]
        for k in range(n):
            gid, _, _, ofs, ln = struct.unpack_from('<iHHii', gl, 4 + k * 16)
            if gid != 0x73707270:
                continue
            sp = self.b[ofs:ofs + ln]
            names_n = struct.unpack_from('<i', sp, 0)[0]
            names = [sp[4 + i * 128:4 + i * 128 + 128].split(b'\0')[0].decode('latin1').lower() for i in range(names_n)]
            o = 4 + names_n * 128
            leaves = struct.unpack_from('<i', sp, o)[0]
            o += 4 + leaves * 2
            cnt = struct.unpack_from('<i', sp, o)[0]
            o += 4
            size = (len(sp) - o) // cnt if cnt else 0
            out = []
            for i in range(cnt):
                e = o + i * size
                ptype = struct.unpack_from('<H', sp, e + 24)[0]
                fmin, fmax = struct.unpack_from('<2f', sp, e + 36)
                out.append((names[ptype] if ptype < len(names) else '?', fmin, fmax))
            return out
        return []

    def areas_n(self):
        return self.count(20, 8)

    def portals_vis(self):
        """(clusters, sum over clusters of clusters it can see) from the visibility lump."""
        v = self.lump(4)
        if len(v) < 4:
            return 0, 0
        n = struct.unpack_from('<i', v, 0)[0]
        total = 0
        for c in range(n):
            pvs = struct.unpack_from('<i', v, 4 + 8 * c)[0]
            total += len(self.visible(c, n, v, pvs))
        return n, total

    @staticmethod
    def visible(c, n, v, off):
        out = []
        i, k = off, 0
        while k < n and i < len(v):
            byte = v[i]
            if byte == 0:
                k += 8 * v[i + 1]
                i += 2
                continue
            for bit in range(8):
                if byte & (1 << bit) and k + bit < n:
                    out.append(k + bit)
            k += 8
            i += 1
        return out

    def textures(self):
        """Texture name per texdata index."""
        data = self.lump(43)
        table = self.lump(44)
        offs = struct.unpack_from(f'<{len(table) // 4}i', table)
        td = self.lump(2)
        names = []
        for i in range(len(td) // 32):
            sid = struct.unpack_from('<i', td, i * 32 + 12)[0]
            o = offs[sid]
            names.append(data[o:data.index(b'\0', o)].decode('latin1').upper())
        return names

    def drawn_faces(self):
        """[(material, [verts], normal)] for every face the engine draws (no nodraw, no sky)."""
        verts = [struct.unpack_from('<3f', self.lump(3), i * 12) for i in range(self.count(3, 12))]
        edges = [struct.unpack_from('<2H', self.lump(12), i * 4) for i in range(self.count(12, 4))]
        se = self.lump(13)
        surf = struct.unpack_from(f'<{len(se) // 4}i', se)
        ti = self.lump(6)
        names = self.textures()
        out = []
        fl = self.lump(7)
        for i in range(len(fl) // 56):
            plane, side, onnode, first, num, tex, disp = struct.unpack_from('<HBBihhh', fl, i * 56)
            if disp != -1:
                continue
            flags, tdi = struct.unpack_from('<ii', ti, tex * 72 + 64)
            if flags & (SURF_SKY | SURF_NODRAW):
                continue
            poly = []
            for k in range(num):
                e = surf[first + k]
                a = edges[e][0] if e >= 0 else edges[-e][1]
                poly.append(verts[a])
            if len(poly) < 3:
                continue
            # BSP windings run clockwise seen from the front
            n = (0.0, 0.0, 0.0)
            for k in range(1, len(poly) - 1):
                c = _cross(_sub(poly[k], poly[0]), _sub(poly[k + 1], poly[0]))
                if _dot(c, c) > 1e-6:
                    n = _norm((-c[0], -c[1], -c[2]))
                    break
            out.append((names[tdi] if 0 <= tdi < len(names) else '?', poly, n))
        return out


def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _norm(a):
    l = math.sqrt(_dot(a, a))
    return (a[0] / l, a[1] / l, a[2] / l) if l > 1e-9 else (0.0, 0.0, 0.0)


def directions(n):
    """n directions spread evenly over the sphere."""
    out = []
    g = math.pi * (3 - math.sqrt(5))
    for i in range(n):
        z = 1 - 2 * (i + 0.5) / n
        r = math.sqrt(1 - z * z)
        out.append((r * math.cos(g * i), r * math.sin(g * i), z))
    return out


def first_hits(faces, eyes, dirs, see_through=()):
    """For each eye and direction: (material, distance rounded to 0.1) of the first face seen from its front.
    Faces of `see_through` materials (glass) do not stop a ray: what is behind them counts as seen. A hit is
    tested even-odd in the face's own plane: vbsp's t-junction fixing can leave a vertex a hair off a straight
    edge, and a convexity test would then miss the whole face."""
    pre = []
    clear = {m.upper() for m in see_through}
    for mat, poly, n in faces:
        if _dot(n, n) < 0.5 or mat.upper() in clear:
            continue
        ax = max(range(3), key=lambda k: abs(n[k]))
        u, v = [k for k in range(3) if k != ax]
        lo = [min(p[i] for p in poly) - 0.1 for i in range(3)]
        hi = [max(p[i] for p in poly) + 0.1 for i in range(3)]
        pre.append((mat, n, _dot(n, poly[0]), [(q[u], q[v]) for q in poly], u, v, lo, hi))
    out = []
    for e in eyes:
        for r in dirs:
            best, bm = 1e18, None
            for mat, n, d, pts, u, v, lo, hi in pre:
                dn = _dot(n, r)
                if dn >= -1e-9:
                    continue
                t = (d - _dot(n, e)) / dn
                if t <= 0.01 or t >= best:
                    continue
                p = (e[0] + r[0] * t, e[1] + r[1] * t, e[2] + r[2] * t)
                if not all(lo[i] <= p[i] <= hi[i] for i in range(3)):
                    continue
                x, y = p[u], p[v]
                inside = False
                for k in range(len(pts)):
                    (x1, y1), (x2, y2) = pts[k], pts[(k + 1) % len(pts)]
                    if (y1 > y) != (y2 > y) and x < x1 + (y - y1) * (x2 - x1) / (y2 - y1):
                        inside = not inside
                if inside:
                    best, bm = t, mat
            out.append((bm, round(best, 1) if bm else None))
    return out


def brushes(b):
    """Every brush of the BSP as its planes (n, d), bevels left out."""
    planes = [struct.unpack_from('<4f', b.lump(1), i * 20) for i in range(b.count(1, 20))]
    sides = [struct.unpack_from('<Hhhh', b.lump(19), i * 8) for i in range(b.count(19, 8))]
    out = []
    for i in range(b.count(18, 12)):
        first, n, _ = struct.unpack_from('<iii', b.lump(18), i * 12)
        out.append([planes[sides[k][0]] for k in range(first, first + n) if not sides[k][3]])
    return out


def in_brush(bs, p, pad=2.0):
    """`p` is inside one of the brushes or within `pad` of it: no eye for a ray test."""
    return any(all(x * p[0] + y * p[1] + z * p[2] - d <= pad for x, y, z, d in pl) for pl in bs)
