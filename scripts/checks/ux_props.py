"""Tool panels on the right as one property grid, through real input and the rects of the `ui` report.

For every tool with a panel (and every kind of «Строить») the panel is opened and its rects are checked:
- every value column of the grid starts at the same x;
- a name fits its column (it wraps, never runs under the value) and stays inside the panel;
- the cells of a choice are equally wide, in rows that never grow downwards, the last never holding a lone cell;
- the kind tiles of «Строить» are equal and evenly laid;
- a field and its quiet second unit stand on one line;
- nothing of the panel sticks out of it sideways;
- the seam budget of «Строить» is the last line of its panel.
Then a number is changed by dragging its field and by typing into it, and a ready value is taken by a click.
With `narrow` the panel is first dragged to its narrowest. Shots of every panel go to WF_SHOTS.

usage: ux_props.py [narrow]   (env WF_PORT, WF_SHOTS, WF_TAG; window size from WF_WINDOW of the editor)
"""
import os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

NARROW = 'narrow' in sys.argv[1:]
e = Ed()
e.wait_loaded()
new_map(e, 'props')
e.settle(20)

TOL = 1.5


def rects():
    e.settle(3)
    return e.ui().get('rects', {})


def side(rs):
    return rs.get('side')


def audit(name, rs=None, grid=True):
    rs = rs or rects()
    s = side(rs)
    if not e.check(s is not None, f'{name}: the side panel is reported'):
        return
    values = {k: r for k, r in rs.items() if k.startswith('prop:value:')}
    labels = {k: r for k, r in rs.items() if k.startswith('prop:label:')}
    if grid:
        e.check(len(values) > 0, f'{name}: the panel is a property grid ({len(values)} rows)')
    xs = sorted({round(r[0]) for r in values.values()})
    e.check(not xs or xs[-1] - xs[0] <= TOL, f'{name}: every value column starts at one x ({xs})')
    vx = xs[0] if xs else None
    bad = [k for k, r in labels.items() if r[0] < s[0] - TOL or (vx is not None and r[2] > vx + TOL)]
    e.check(not bad, f'{name}: every name fits its column ({bad})')
    # choices: equal cells, no lone cell on a second row
    groups = {}
    for k, r in rs.items():
        m = re.match(r'prop:cell:(.+):(\d+)$', k)
        if m:
            groups.setdefault(m.group(1), []).append((int(m.group(2)), r))
    for g, cells in groups.items():
        cells.sort()
        rows = {}
        for _, r in cells:
            rows.setdefault(round(r[1]), []).append(r)
        # equal cells in a row, and every row from the same left edge to the same right edge
        ws = [[round(r[2] - r[0]) for r in rows[y]] for y in sorted(rows)]
        e.check(all(max(w) - min(w) <= TOL for w in ws), f'{name}: cells of «{g}» are equally wide in each row ({ws})')
        ends = [(min(r[0] for r in rows[y]), max(r[2] for r in rows[y])) for y in sorted(rows)]
        e.check(max(a for a, _ in ends) - min(a for a, _ in ends) <= TOL and max(b for _, b in ends) - min(b for _, b in ends) <= TOL, f'{name}: rows of «{g}» span the same width ({ends})')
        counts = [len(rows[y]) for y in sorted(rows)]
        even = all(a >= b for a, b in zip(counts, counts[1:]))
        # one column is a plain list, nothing in it is left alone
        single = all(c == 1 for c in counts)
        e.check(even and (len(counts) == 1 or single or counts[-1] >= 2), f'{name}: «{g}» in even rows, no lone cell ({counts})')
    # the quiet unit on the line of its field
    for k, r in rs.items():
        if k.startswith('prop:unit:'):
            f = rs.get(k[len('prop:unit:'):])
            if f:
                e.check(abs((r[1] + r[3]) / 2 - (f[1] + f[3]) / 2) <= 2.5 and r[0] >= f[2] - TOL, f'{name}: {k} beside its field')
    out = [k for k, r in rs.items() if (k.startswith('prop:') or k.startswith('build:') and not k.startswith('build:view')) and (r[0] < s[0] - TOL or r[2] > s[2] + TOL)]
    e.check(not out, f'{name}: nothing sticks out of the panel ({out[:6]})')


def shot(name):
    p = e.shot(name)
    # the lower part of a long panel too
    s = side(rects())
    if s:
        e.inp({'move': [(s[0] + s[2]) / 2, (s[1] + s[3]) / 2]}, {'wheel': -30}, frames=6)
        e.shot(name + '_low')
        e.inp({'wheel': 60}, frames=6)
    return p


def tap(name, frames=6):
    r = until(lambda: e.mark(name), 4)
    # marks are not clipped: a row under «ещё ниже» has a rect, and a click on it lands on the fold
    if r is not None:
        # the block card scrolls by itself; any other tool's settings scroll in fit_scroll's area
        area = next((a for a in ('build:view', 'scroll:tool_options') if e.mark(a)), None)
        if area:
            r = e.reach(name, area) or r
    if e.check(r is not None, f'{name} is on the screen'):
        e.click(centre(r), frames=frames)
    return r


if NARROW:
    s = side(rects())
    # the panel's left edge, dragged as far right as it goes
    e.drag([s[0] + 1, (s[1] + s[3]) / 2], [s[0] + 900, (s[1] + s[3]) / 2], frames=20)
    e.settle(6)
    s2 = side(rects())
    e.check(s2 is not None and s2[2] - s2[0] < s[2] - s[0] - 20, f'the panel is narrower ({round(s[2] - s[0])} -> {round(s2[2] - s2[0])})')

# «Строить», every kind
e.call(cmd='tool', name='build')
until(lambda: e.mark('build:kind:0'), 5)
tiles = {k: r for k, r in rects().items() if re.match(r'build:kind:\d+$', k)}
ws = sorted({round(r[2] - r[0]) for r in tiles.values()})
hs = sorted({round(r[3] - r[1]) for r in tiles.values()})
e.check(len(tiles) == 14 and ws[-1] - ws[0] <= 1 and hs[-1] - hs[0] <= 1, f'«Строить»: 14 equal kind tiles ({len(tiles)}, widths {ws}, heights {hs})')
cols = sorted({round(r[0]) for r in tiles.values()})
per = {}
for r in tiles.values():
    per.setdefault(round(r[1]), 0)
    per[round(r[1])] += 1
counts = [per[y] for y in sorted(per)]
e.check(all(c == counts[0] for c in counts[:-1]) and counts[-1] >= 2, f'«Строить»: tiles in even rows ({counts}, columns at {cols})')
KINDS = ['Дом целиком', 'Стена', 'Комната', 'Пол', 'Потолок', 'Проём', 'Крыша', 'Лестница', 'Ограда', 'Фундамент', 'Башня', 'Клин', 'Арка', 'Править']
for k in KINDS:
    tap(f'seg:{k}')
    rs = rects()
    on = rs.get(f'seg:{k}')
    e.check(e.call(cmd='house', op='info')['kind'] is not None, f'{k}: picked')
    audit(f'Строить/{k}', rs)
    if 'build:seams' in rs:
        others = [r[3] for n, r in rs.items() if n.startswith('build:') and n != 'build:seams' and not n.startswith('build:view') or n.startswith('prop:') and r[0] >= rs['side'][0]]
        e.check(rs['build:seams'][1] >= max(others) - TOL, f'{k}: the seam line is the last line of the panel')
    shot(f'build_{k}')
    # every control a hand can get to: the card scrolls inside the window and brings the lowest one into sight
    view, win = rs.get('build:view'), (e.call(cmd='status').get('camera_view') or {}).get('size')
    e.check(view is not None and (not win or view[3] <= win[1] + 1), f'{k}: the card\'s scrolling part ends inside the window ({view}, window {win})')
    ctl = [n for n, r in rs.items() if (n.startswith('build:') or n.startswith('prop:cell:') or n.startswith('prop:menu:')) and not n.startswith('build:view') and r[0] >= rs['side'][0] - TOL]
    hidden = [n for n in ctl if view and rs[n][3] > view[3] + 1]
    e.check(not hidden or 'build:view:more' in rs, f'{k}: rows below the edge ({len(hidden)}) and the card shows «ещё ниже» there')
    for n in [m for m in ('build:level_up', 'build:level_ground') if m in rs] + sorted(ctl, key=lambda n: rs[n][3])[-2:]:
        e.check(e.reach(n) is not None, f'{k}: «{n}» scrolls into sight ({rs[n]}, area {view})')
    if hidden:
        e.inp({'move': [(view[0] + view[2]) / 2, (view[1] + view[3]) / 2]}, {'wait': 2}, {'wheel': -40}, frames=8)
        e.check('build:view:more' not in rects(), f'{k}: at the bottom of the card «ещё ниже» is gone')
    if view:
        e.inp({'move': [(view[0] + view[2]) / 2, (view[1] + view[3]) / 2]}, {'wait': 2}, {'wheel': 40}, frames=6)

# numbers: drag, type, ready value
tap('seg:Стена')
info = lambda: e.call(cmd='house', op='info')
h0 = info()['height']
f = e.mark('build:height')
c = centre(f)
e.drag(c, [c[0] + 40, c[1]], frames=10)
h1 = info()['height']
e.check(h1 > h0, f'«Высота» grows by dragging its field ({h0} -> {h1})')
e.inp({'move': c}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=4)
e.inp({'key': 'End'}, *[{'key': 'Backspace'} for _ in range(10)], {'text': '3'}, {'key': 'Enter'}, frames=6)
h2 = info()['height']
e.check(abs(h2 - 3 * 52.49) < 1.0, f'«Высота» takes «3» typed in metres ({h2}, want {3 * 52.49:.1f})')
tap('build:height:176')
e.check(abs(info()['height'] - 176) < 0.5, f'the ready value 3,4 м sets the height ({info()["height"]})')
if not e.mark('build:thick:64') and e.mark('prop:menu:thick'):
    # too narrow for two rows of cells: the same values in a dropdown
    tap('prop:menu:thick')
tap('build:thick:64')
e.check(abs(info()['thick'] - 64) < 0.5, f'«с ходом» sets the thickness ({info()["thick"]})')
on = info()['plinth']
tap('build:plinth')
e.check(info()['plinth'] != on, f'the switch «Цоколь» turns over ({on} -> {info()["plinth"]})')

# a wall on the ground, so «Грани» shows all of its card for the picked block
e.drag([300, 520], [620, 520], frames=20)
e.settle(10)
e.shot('wall_drawn')

# the other tools with a panel
TOOLS = [
    ('terrain', 'terrain:brush:raise'), ('foliage', 'foliage:populate'), ('scatter', None), ('erase', None),
    ('measure', None), ('figure', None), ('light', 'lamp:power'), ('cutout', 'cut:done'), ('ladder', 'ladder:done'),
    ('block', 'block:height'), ('decal', 'decal:search'), ('faces', 'face:swatch'), ('thing', 'thing:kind:spawn'),
]
for t, wait in TOOLS:
    e.call(cmd='tool', name=t)
    if wait:
        until(lambda: e.mark(wait), 5)
    e.settle(6)
    # these have only words and buttons until something is picked or measured
    audit(t, grid=t not in ('measure', 'ladder', 'decal', 'thing'))
    if t == 'foliage':
        sets = [r for k, r in rects().items() if re.match(r'foliage:(preset:|own:|own_new$)', k)]
        ws = sorted({round(r[2] - r[0]) for r in sets})
        per = {}
        for r in sets:
            per[round(r[1])] = per.get(round(r[1]), 0) + 1
        counts = [per[y] for y in sorted(per)]
        e.check(sets and ws[-1] - ws[0] <= 1 and all(a >= b for a, b in zip(counts, counts[1:])) and (len(counts) == 1 or max(counts) == 1 or counts[-1] >= 2), f'«Растения»: set tiles equal, no lone tile ({ws}, rows {counts})')
    shot(t)
    if t == 'faces':
        # the side of the wall drawn above, as the faces view shows it
        e.click([460, 588], frames=10)
        n = (e.call(cmd='face', op='info') or {}).get('selected', 0)
        e.check(n > 0, f'«Грани»: a side of the wall is picked ({n})')
        audit('faces/picked')
        shot('faces_picked')
    if t == 'terrain':
        for b in ('lower', 'smooth', 'flatten', 'paint', 'stamp', 'ramp', 'path', 'erode', 'auto'):
            if e.mark(f'terrain:brush:{b}'):
                tap(f'terrain:brush:{b}')
                audit(f'terrain/{b}')
                shot(f'terrain_{b}')
sys.exit(1 if e.done() else 0)
