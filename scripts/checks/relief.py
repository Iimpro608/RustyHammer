"""Raised, lowered and sloped ground on a «Новая карта» map: the displacement tops of chosen 512-unit cells
get their distances rewritten. The cells are named by their low corner; the ground there is known exactly,
so a check can ask for the height under any point without the editor.

A cell's rows run along +y and the values in a row along +x (startposition is the cell's low corner)."""
import re

CELL = 512
N = 9  # power 3


def ground(cells, x, y):
    """Height of the ground at (x, y) for `cells` as given to `shape`, flat 0 elsewhere."""
    for (cx, cy), f in cells.items():
        if cx <= x <= cx + CELL and cy <= y <= cy + CELL:
            return f((x - cx) / CELL, (y - cy) / CELL)
    return 0.0


def shape(vmf_text, cells):
    """`cells`: {(x0, y0): f(u, v) -> height}, u along +x and v along +y from 0 to 1 over the cell."""
    out = []
    pos = 0
    for m in re.finditer(r'dispinfo\s*\{', vmf_text):
        start = m.end()
        sp = re.search(r'"startposition" "\[([-\d.]+) ([-\d.]+) ([-\d.]+)\]"', vmf_text[start:start + 400])
        if not sp:
            continue
        key = (round(float(sp.group(1))), round(float(sp.group(2))))
        f = cells.get(key)
        if f is None:
            continue
        d = re.search(r'distances\s*\{([^}]*)\}', vmf_text[start:])
        a, b = start + d.start(1), start + d.end(1)
        indent = re.search(r'\n(\s*)"row0"', vmf_text[a:b]).group(1)
        rows = []
        for r in range(N):
            vals = ' '.join(f'{f(c / (N - 1), r / (N - 1)):g}' for c in range(N))
            rows.append(f'\n{indent}"row{r}" "{vals}"')
        out.append(vmf_text[pos:a])
        out.append(''.join(rows) + vmf_text[a:b][vmf_text[a:b].rstrip().__len__():])
        pos = b
    out.append(vmf_text[pos:])
    return ''.join(out)
