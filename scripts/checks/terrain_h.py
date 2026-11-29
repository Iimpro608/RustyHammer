"""Ground height of the displacements in a VMF, read straight from the text (independent of the editor).
Each patch: corners from the displaced side's face, vertex = flat point + normal * distance + offset."""
import re

NUM = re.compile(r'-?\d+(?:\.\d+)?(?:e[+-]?\d+)?')


def _nums(s):
    return [float(x) for x in NUM.findall(s)]


def _blocks(text):
    """(side text, dispinfo text) for every side with a dispinfo block."""
    out = []
    for m in re.finditer(r'\n(\t*)side\n\1\{\n', text):
        ind = m.group(1)
        end = text.find('\n' + ind + '}\n', m.end())
        body = text[m.end():end]
        if 'dispinfo' in body:
            out.append(body)
    return out


def _rows(body, name):
    m = re.search(r'\n\t*' + name + r'\n\t*\{\n(.*?)\n\t*\}', body, re.S)
    if not m:
        return []
    return [_nums(v) for v in re.findall(r'"row\d+" "([^"]*)"', m.group(1))]


class Patch:
    def __init__(self, body):
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]*)\)', re.search(r'"plane" "([^"]*)"', body).group(1))]
        self.power = int(re.search(r'"power" "(\d+)"', body).group(1))
        self.start = tuple(_nums(re.search(r'"startposition" "([^"]*)"', body).group(1)))
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        self.x0, self.x1, self.y0, self.y1 = min(xs), max(xs), min(ys), max(ys)
        self.z = pts[0][2]
        n = (1 << self.power) + 1
        self.n = n
        nr, dr, orr = _rows(body, 'normals'), _rows(body, 'distances'), _rows(body, 'offsets')
        self.h = [[0.0] * n for _ in range(n)]
        # full vertex positions: some patches push their vertices sideways too
        self.pos = [[None] * n for _ in range(n)]
        last = n - 1
        for r in range(n):
            for c in range(n):
                nv = nr[r][c * 3:c * 3 + 3] if r < len(nr) else [0.0, 0.0, 1.0]
                d = dr[r][c] if r < len(dr) else 0.0
                ov = orr[r][c * 3:c * 3 + 3] if r < len(orr) and orr[r] else [0.0, 0.0, 0.0]
                fx = min(xs) + (max(xs) - min(xs)) * c / last
                fy = min(ys) + (max(ys) - min(ys)) * r / last
                self.pos[r][c] = (fx + nv[0] * d + ov[0], fy + nv[1] * d + ov[1], self.z + nv[2] * d + ov[2])
                self.h[r][c] = self.pos[r][c][2]
        self.flat = abs(self.z - pts[1][2]) < 1e-6 and abs(self.z - pts[2][2]) < 1e-6

    def height(self, x, y):
        """Rows along +y from the start corner, columns along +x (the generator's layout)."""
        if not (self.x0 <= x <= self.x1 and self.y0 <= y <= self.y1):
            return None
        last = self.n - 1
        fc = (x - self.x0) / (self.x1 - self.x0) * last
        fr = (y - self.y0) / (self.y1 - self.y0) * last
        c, r = min(int(fc), last - 1), min(int(fr), last - 1)
        u, v = fc - c, fr - r
        h = self.h
        a, b, cc, d = h[r][c], h[r][c + 1], h[r + 1][c + 1], h[r + 1][c]
        if (r + c) % 2 == 0:       # a b cc / a cc d
            return a + u * (b - a) + v * (cc - b) if u >= v else a + u * (cc - d) + v * (d - a)
        # a b d / b cc d
        return a + u * (b - a) + v * (d - a) if u + v <= 1 else cc + (1 - u) * (d - cc) + (1 - v) * (b - cc)


class Terrain:
    def __init__(self, path):
        text = open(path, encoding='utf-8', errors='replace').read()
        self.patches = [Patch(b) for b in _blocks(text)]
        self.patches = [p for p in self.patches if p.flat]

    def height(self, x, y):
        hs = [h for h in (p.height(x, y) for p in self.patches) if h is not None]
        return max(hs) if hs else None

    def slope(self, x, y, d=32.0):
        hs = [self.height(x + dx, y + dy) for dx, dy in ((d, 0), (-d, 0), (0, d), (0, -d))]
        if None in hs:
            return None
        return max(abs(hs[0] - hs[1]), abs(hs[2] - hs[3])) / (2 * d)
