"""A VTF 7.x reader written from the format description, apart from the editor's writer: the header, and the largest
mip of the first frame decoded to RGBA rows (DXT1, DXT3, DXT5, BGRA8888, RGBA8888, BGR888, RGB888)."""
import struct

FORMATS = {0: 'RGBA8888', 2: 'RGB888', 3: 'BGR888', 12: 'BGRA8888', 13: 'DXT1', 14: 'DXT3', 15: 'DXT5', 16: 'BGRX8888'}


def size_of(fmt, w, h):
    bw, bh = max(1, (w + 3) // 4), max(1, (h + 3) // 4)
    return {13: bw * bh * 8, 14: bw * bh * 16, 15: bw * bh * 16, 0: w * h * 4, 12: w * h * 4, 16: w * h * 4, 2: w * h * 3, 3: w * h * 3}[fmt]


def header(b):
    assert b[:4] == b'VTF\0', 'not a VTF'
    major, minor, hsize = struct.unpack_from('<III', b, 4)
    w, h, flags, frames, first = struct.unpack_from('<HHIHH', b, 16)
    fmt, mips, low_fmt, lw, lh = struct.unpack_from('<iBiBB', b, 52)
    depth = struct.unpack_from('<H', b, 63)[0] if (major, minor) >= (7, 2) else 1
    return {'version': (major, minor), 'header_size': hsize, 'w': w, 'h': h, 'flags': flags, 'frames': frames, 'format': fmt,
            'format_name': FORMATS.get(fmt, str(fmt)), 'mips': mips, 'low_format': low_fmt, 'low': (lw, lh), 'depth': depth}


def _565(c):
    return ((c >> 11) & 31) * 255 // 31, ((c >> 5) & 63) * 255 // 63, (c & 31) * 255 // 31


def _colour_block(b, o, opaque_only):
    c0, c1, bits = struct.unpack_from('<HHI', b, o)
    p0, p1 = _565(c0), _565(c1)
    if c0 > c1 or opaque_only:
        pal = [p0 + (255,), p1 + (255,), tuple((2 * x + y) // 3 for x, y in zip(p0, p1)) + (255,), tuple((x + 2 * y) // 3 for x, y in zip(p0, p1)) + (255,)]
    else:
        pal = [p0 + (255,), p1 + (255,), tuple((x + y) // 2 for x, y in zip(p0, p1)) + (255,), (0, 0, 0, 0)]
    return [pal[(bits >> (2 * k)) & 3] for k in range(16)]


def _alpha5(b, o):
    a0, a1 = b[o], b[o + 1]
    bits = int.from_bytes(b[o + 2:o + 8], 'little')
    if a0 > a1:
        pal = [a0, a1] + [((7 - k) * a0 + k * a1) // 7 for k in range(1, 7)]
    else:
        pal = [a0, a1] + [((5 - k) * a0 + k * a1) // 5 for k in range(1, 5)] + [0, 255]
    return [pal[(bits >> (3 * k)) & 7] for k in range(16)]


def decode(b, fmt, w, h, o):
    px = [[(0, 0, 0, 0)] * w for _ in range(h)]
    if fmt in (13, 14, 15):
        step = 8 if fmt == 13 else 16
        for by in range(max(1, (h + 3) // 4)):
            for bx in range(max(1, (w + 3) // 4)):
                if fmt == 13:
                    cols = _colour_block(b, o, False)
                else:
                    cols = _colour_block(b, o + 8, True)
                    if fmt == 15:
                        al = _alpha5(b, o)
                    else:
                        raw = int.from_bytes(b[o:o + 8], 'little')
                        al = [((raw >> (4 * k)) & 15) * 17 for k in range(16)]
                    cols = [c[:3] + (a,) for c, a in zip(cols, al)]
                o += step
                for k in range(16):
                    x, y = bx * 4 + k % 4, by * 4 + k // 4
                    if x < w and y < h:
                        px[y][x] = cols[k]
        return px
    n = 3 if fmt in (2, 3) else 4
    for y in range(h):
        for x in range(w):
            q = b[o:o + n]
            o += n
            if fmt == 0:
                px[y][x] = tuple(q)
            elif fmt in (12, 16):
                px[y][x] = (q[2], q[1], q[0], q[3] if fmt == 12 else 255)
            elif fmt == 2:
                px[y][x] = (q[0], q[1], q[2], 255)
            else:
                px[y][x] = (q[2], q[1], q[0], 255)
    return px


def read(path):
    """(header, rows of RGBA of the largest mip, first frame)."""
    b = open(path, 'rb').read()
    hd = header(b)
    o = hd['header_size']
    if hd['low_format'] != -1 and hd['low'][0] and hd['low'][1]:
        o += size_of(hd['low_format'], *hd['low'])
    # mips run smallest first; each mip holds every frame
    for m in range(hd['mips'] - 1, 0, -1):
        o += size_of(hd['format'], max(1, hd['w'] >> m), max(1, hd['h'] >> m)) * max(1, hd['frames']) * max(1, hd['depth'])
    assert o + size_of(hd['format'], hd['w'], hd['h']) <= len(b), 'file shorter than its header says'
    return hd, decode(b, hd['format'], hd['w'], hd['h'], o)


def grid(rows, n=8):
    """Mean colour of n×n cells, to compare with the source picture at any size."""
    h, w = len(rows), len(rows[0])
    out = []
    for gy in range(n):
        for gx in range(n):
            acc, k = [0, 0, 0, 0], 0
            for y in range(gy * h // n, (gy + 1) * h // n):
                for x in range(gx * w // n, (gx + 1) * w // n):
                    p = rows[y][x]
                    for c in range(len(p)):
                        acc[c] += p[c]
                    k += 1
            out.append(tuple(a / max(1, k) for a in acc))
    return out
