"""«Проём / вырез» in the tool column and every way of it on its card, by real input on a new map.

At the scale the editor was started with (WF_SCALE), in «Простой»:
- a click on the «Строить» tile opens the column; «Проём / вырез» is a line of it with no «Остальные» to open
  and no scrolling, whole inside the 3D view;
- a click on it takes a way of cutting; the card shows the five ways, each chip whole in the
  window and over nothing else of the card;
- a click on each way takes that tool (door or window → «Строить» with the opening; frame → cut-out;
  hole and own shape → the shape cut; under a model → the model cut).

usage: cut_column.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_EDITOR_ERR)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map, until

LINE = 'tool:Проём / вырез'
WAYS = [
    ('build.opening', 'Build', 'opening'),
    ('tool.cutout', 'Cutout', None),
    ('tool.hole', 'ShapeCut', None),
    ('tool.shapecut', 'ShapeCut', None),
    ('tool.modelcut', 'ModelCut', None),
]

e = Ed()
e.wait_loaded()
new_map(e, 'cutcol')
e.settle(20)
SCALE = os.environ.get('WF_SCALE', '1.0')


def u():
    return e.ui() or {}


def inside(r, box, tol=1.0):
    return box[0] - tol <= r[0] and r[2] <= box[2] + tol and box[1] - tol <= r[1] and r[3] <= box[3] + tol


def overlap(a, b):
    return min(a[2], b[2]) - max(a[0], b[0]) > 1.0 and min(a[3], b[3]) - max(a[1], b[1]) > 1.0


for _ in range(3):
    e.key('Escape', frames=2)
# the weather offer is left alone: on an empty map at the larger scales the «С чего начать» tiles lie over
# its buttons, and a click on «Не надо» lands on a tile
e.call(cmd='tool', name='select')
e.settle(4)

tile = e.mark('group:build')
if e.check(tile, 'the «Строить» tile is on the strip'):
    e.click(centre(tile), frames=8)
r = until(lambda: e.mark(LINE), 4)
rs = u().get('rects') or {}
win = u().get('window_size') or u().get('window')
e.check(r, f'«Проём / вырез» is a line of the open «Строить» column without «Остальные»: {sorted(k for k in rs if k.startswith("tool:"))}')
if r:
    v = rs.get('view')
    e.check(v and inside(r, v), f'the line is whole inside the 3D view: {r} in {v}')
    e.check(not win or (r[2] <= win[0] and r[3] <= win[1]), f'and inside the window: {r} in {win}')
    e.shot('a0_column')
    e.click(centre(r), frames=10)
    until(lambda: u().get('rects', {}).get('cutkind:title'), 4)
    got = u()
    e.check(got.get('tool') in [w[1] for w in WAYS], f'the click takes a way of cutting: {got.get("tool")}')
    rs = got.get('rects') or {}
    chips = {w[0]: rs.get(f'cutkind:{w[0]}') for w in WAYS}
    e.check(all(chips.values()), f'the card shows all five ways: {chips}')
    present = [c for c in chips.values() if c]
    e.check(all(not win or (c[2] <= win[0] + 1 and c[3] <= win[1] + 1 and c[0] >= -1 and c[1] >= -1) for c in present), f'every way is whole in the window {win}: {chips}')
    e.check(not any(overlap(a, b) for i, a in enumerate(present) for b in present[i + 1:]), f'no two ways over each other: {chips}')
    e.shot('a1_card')
    for code, tool, kind in WAYS:
        c = e.reach(f'cutkind:{code}', area='card:view') or e.mark(f'cutkind:{code}')
        if not e.check(c, f'{code}: its chip can be reached'):
            continue
        e.click(centre(c), frames=10)
        ok = until(lambda: u().get('tool') == tool and (kind is None or u().get('build_kind') == kind), 4)
        now = u()
        e.check(ok, f'{code}: the chip takes it — tool {now.get("tool")}, build {now.get("build_kind")}')
        e.shot(f'b_{code.replace(".", "_")}')
sys.exit(1 if e.done() else 0)
