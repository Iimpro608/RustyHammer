"""The tools of an open group as a column beside the strip, and panels that fade while the pointer is away.

By real input on a new map, at the scale the editor was started with (WF_SCALE):
- every tool of the strip, every group tile and the snap switch has a picture (the editor's `status` → `icons`),
  also when the exe was copied without its icon folder;
- every group with more than one tool opens a column by a click on its tile; in «Полный» and in «Простой» with
  «Остальные» open every tool of the group is a line of it, whole inside the window, right of the strip, no two
  lines over each other; a line the column scrolls past is brought into sight by the wheel;
- in a window of 1280×800 or more every line is in sight without scrolling — on the empty new map, where the
  «С чего начать» tiles give way to the column, and once a thing stands on it; with a tool in hand the column
  also ends above the keys panel;
- a click on a line takes that tool and lights it;
- with «Прозрачные панели» on: the pointer over the view for longer than the delay fades the column and the side
  panel, judged by the clock; the pointer back over a panel brings it up at once; a caret in the catalogue
  search keeps the side panel up; switched off by a click in «Настройки» — nothing fades.

usage: ux_column.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_EDITOR_ERR)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map

TOL = 1.0
# the fade starts a second after the pointer leaves and takes 0.3 s; the port answers a little late
FADED_AFTER = 2.5

e = Ed()
e.wait_loaded()
new_map(e, 'column')
e.settle(20)
SCALE = os.environ.get('WF_SCALE', '1.0')


def ui():
    return e.ui() or {}


def rects():
    return ui().get('rects') or {}


def inside(r, box, tol=TOL):
    return box[0] - tol <= r[0] and r[2] <= box[2] + tol and box[1] - tol <= r[1] and r[3] <= box[3] + tol


def overlap(a, b):
    return min(a[2], b[2]) - max(a[0], b[0]) > TOL and min(a[3], b[3]) - max(a[1], b[1]) > TOL


def until(f, secs):
    end = time.time() + secs
    while True:
        v = f()
        if v or time.time() > end:
            return v
        time.sleep(0.1)


def fresh():
    e.reset_input()
    for _ in range(3):
        e.inp({'key': 'Escape'}, frames=2)
    e.call(cmd='tool', name='select')
    e.settle(4)


def away():
    """A point of the 3D view clear of the column (it may reach close to the view's right edge), in window pixels."""
    # the `view` mark, in the same units as every other mark and as `input`
    rs = rects()
    v = rs['view']
    x = v[2] - 14
    c = rs.get('group:row:build')
    if c and c[2] > x - 12:
        e.check(False, f'the column {c} leaves no room of the view {v} for the pointer')
    return [x, (v[1] + v[3]) / 2]


def fade():
    return ui().get('fade') or {}


u = ui()
win = u.get('window_size') or u.get('window')
groups = u.get('group_tools') or {}
e.check(bool(win) and bool(groups), f'the report has the window size {win} and the tools of each group ({list(groups)})')
print(f'scale {SCALE}, window {win}')
# a tool, group tile or the snap switch without a picture is a blank button or two letters of its meaning
ic = until(lambda: (lambda i: i if i.get('loaded') else None)(e.call(cmd='status').get('icons') or {}), 10) or {}
e.check(ic.get('loaded', 0) > 0 and not ic.get('missing_art'),
        f'the strip, its groups and the snap switch all have their icons ({ic.get("loaded", 0)} loaded, without: {ic.get("missing_art")})')


def column(code, mode):
    """Opens the group by a click on its tile and checks its column line by line."""
    fresh()
    tile = e.mark(f'group:{code}')
    if not e.check(tile is not None, f'{mode} «{code}»: its tile is on the strip'):
        return
    e.click(centre(tile), frames=6)
    e.settle(4)
    tools = groups[code]
    col = e.mark(f'group:row:{code}')
    if len(tools) < 2:
        e.check(col is None, f'{mode} «{code}»: one tool, no column')
        return
    if not e.check(col is not None, f'{mode} «{code}»: a click on the tile opens its column'):
        return
    more = e.mark(f'group:more:{code}')
    if more:
        e.click(centre(more), frames=6)
        e.settle(4)
        col = e.mark(f'group:row:{code}')
    strip = rects().get('strip')
    screen = [0, 0, win[0], win[1]]
    e.check(inside(col, screen), f'{mode} «{code}»: the column {col} lies inside the window {win}')
    e.check(strip is not None and col[0] >= strip[2] - TOL, f'{mode} «{code}»: the column {col} is right of the strip {strip}')
    e.shot(f'col_{MAP}_{mode}_{code}')
    # the middle of the view stays the world's: the column ends left of it, and the pointer there is over no panel
    view = rects().get('view')
    if view:
        mid = [(view[0] + view[2]) / 2, (view[1] + view[3]) / 2]
        e.check(col[2] < mid[0], f'{mode} «{code}»: the column {col} ends left of the middle of the view {mid}')
        e.inp({'move': mid}, {'wait': 3}, frames=3)
        if not e.check(not ui().get('over_ui'), f'{mode} «{code}»: the pointer in the middle of the view is over the world, not a panel'):
            e.shot(f'col_{MAP}_{mode}_{code}_mid')
        # a tool of the group in hand folds the column while the pointer is away: back on the tile it opens again
        e.inp({'move': centre(tile)}, {'wait': 3}, frames=4)
        col = e.mark(f'group:row:{code}') or col
    # a window of 1280×800 or more: the choice of a tool needs no scrolling, whatever stands in the corner
    first = rects()
    unseen = [n for _, n in tools if first.get(f'tool:{n}') is None or not inside(first[f'tool:{n}'], col)]
    if FITS:
        e.check(not unseen, f'{mode} «{code}», {MAP} map: every line is in sight without scrolling (out of sight {len(unseen)}: {unseen})')
    elif unseen:
        print(f'{mode} «{code}», {MAP} map: {len(unseen)} line(s) out of sight below 1280×800: {unseen}')
    if MAP == 'empty':
        e.check('starter:panel' not in first, f'{mode} «{code}»: the starter tiles give way to the open column')
    lines, missing, outside, hidden = {}, [], [], []
    # lines measured after the column scrolled stand at another offset: the layout is judged on the ones before
    scrolled = set()
    for tid, name in tools:
        r = rects().get(f'tool:{name}')
        if r is None:
            missing.append(name)
            continue
        if scrolled or not inside(r, col):
            scrolled.add(name)
            # below the fold of a scrolling column: the wheel brings it up
            for _ in range(20):
                c = rects().get(f'group:row:{code}')
                r = rects().get(f'tool:{name}')
                if r is None or c is None or inside(r, c):
                    break
                e.inp({'move': centre(c)}, {'wait': 2}, {'wheel': -2 if r[3] > c[3] else 2}, frames=4)
            col = rects().get(f'group:row:{code}') or col
            if r is None or not inside(r, col):
                hidden.append(name)
                continue
        if not inside(r, screen) or (strip and r[0] < strip[2] - TOL):
            outside.append((name, r))
        lines[name] = (tid, r)
    e.check(not missing, f'{mode} «{code}»: every tool has its line ({len(tools) - len(missing)}/{len(tools)}, missing {missing})')
    e.check(not hidden, f'{mode} «{code}»: every line can be brought into the column ({hidden})')
    e.check(not outside, f'{mode} «{code}»: every line is whole inside the window and right of the strip ({outside})')
    lines = {n: v for n, v in lines.items() if n not in scrolled}
    # a column, not a row: at most three stacks of lines, each line under the one before it
    xs = sorted({round(r[0]) for _, r in lines.values()})
    # «Простой» puts the five everyday tools first, so only «Полный» keeps the group's order
    stacked = mode == 'simple' or all(sorted((r[1] for _, r in lines.values() if round(r[0]) == x)) == [r[1] for _, r in lines.values() if round(r[0]) == x] for x in xs)
    e.check(lines and len(xs) <= 3 and len(lines) >= 2 * len(xs) - 1 and stacked, f'{mode} «{code}»: the lines stand in {len(xs)} column(s), top to bottom in the order of the group')
    rs = list(lines.items())
    clash = [(a[0], b[0]) for i, a in enumerate(rs) for b in rs[i + 1:] if overlap(a[1][1], b[1][1])]
    e.check(not clash, f'{mode} «{code}»: no two lines over each other ({clash})')
    # the port gives rects in interface points: a line is 28 high at any scale
    small = [n for n, (_, r) in lines.items() if r[3] - r[1] < 20 or r[2] - r[0] < 80]
    e.check(not small, f'{mode} «{code}»: no line squeezed ({small})')
    # a click on a line takes its tool; a group of two takes its first, the rest their second line
    pick = tools[1] if len(tools) > 2 else tools[0]
    r = rects().get(f'tool:{pick[1]}')
    if r:
        e.click(centre(r), frames=6)
        e.settle(6)
        row = until(lambda: ui().get('tool_row') == pick[0], 3)
        e.check(bool(row), f'{mode} «{code}»: a click on «{pick[1]}» takes it ({ui().get("tool_row")})')
        e.check(e.mark(f'group:row:{code}') is not None, f'{mode} «{code}»: the column stays with its tool in hand')
        # the tool in hand brings up its keys panel in the corner below: the whole column stays above it,
        # or the panel would take the clicks of the lowest lines
        more = e.mark(f'group:more:{code}')
        if more:
            e.click(centre(more), frames=6)
            e.settle(6)
        col, keys = e.mark(f'group:row:{code}'), rects().get('keys:panel')
        if col and keys:
            e.check(not overlap(col, keys), f'{mode} «{code}»: the column {col} ends above the keys panel {keys}')
        if col:
            now = rects()
            unseen = [n for _, n in tools if now.get(f'tool:{n}') is None or not inside(now[f'tool:{n}'], col)]
            if FITS:
                e.check(not unseen, f'{mode} «{code}», {MAP} map, a tool in hand: every line is in sight without scrolling (out of sight {len(unseen)}: {unseen})')
            elif unseen:
                print(f'{mode} «{code}», {MAP} map, a tool in hand: {len(unseen)} line(s) out of sight below 1280×800: {unseen}')
        e.shot(f'col_{MAP}_{mode}_{code}_picked')


ww, wh = (int(v) for v in os.environ.get('WF_WINDOW', '1280x800').lower().split('x'))
FITS = ww >= 1280 and wh >= 800
e.call(cmd='settings', set={'fade_panels': False})
# the new map is empty and shows «С чего начать»; then a thing on it, and the map is an ordinary one
for MAP in ('empty', 'loaded'):
    if MAP == 'loaded':
        fresh()
        c = (e.call(cmd='status').get('camera') or {}).get('pos') or [0, 0, 0]
        e.call(cmd='place', model='models/props_borealis/bluebarrel001.mdl', pos=[c[0] + 2500, c[1] - 2500, 0], ground=True)
        e.settle(10)
        e.check(until(lambda: 'starter:panel' not in rects(), 5), 'a thing on the map: no starter tiles')
    for simple in (False, True):
        mode = 'simple' if simple else 'full'
        e.call(cmd='settings', set={'simple': simple})
        e.settle(6)
        for code in groups:
            column(code, mode)
fresh()

# ---------------------------------------------------------------- fading
e.call(cmd='settings', set={'simple': False, 'fade_panels': True})
e.settle(6)
fresh()
e.click(centre(e.mark('group:build')), frames=6)
e.settle(4)
col = e.mark('group:row:build')
side = rects().get('side')
e.inp({'move': centre(col)}, frames=4)
f = fade()
low = f.get('faded') or 0.4
# the side panel has been away from the pointer all along: it may be faded already
e.check(f.get('tools') == 1, f'the pointer on the column: the column is opaque ({f})')
e.inp({'move': away()}, frames=1)
t0 = time.time()
# by the editor's own clock: the port may answer late on a loaded machine
f = fade()
gone = (f.get('away') or {}).get('tools')
if gone is not None and gone < (f.get('delay') or 1.0):
    e.check(f.get('tools') == 1, f'{gone:.2f} s after the pointer left, less than the delay: the column is still opaque ({f})')
else:
    print(f'not judged: the first answer came {gone} s after the pointer left')
f = until(lambda: (lambda x: x if x.get('tools') == low and x.get('side') == low else None)(fade()), FADED_AFTER + 2)
e.check(bool(f), f'the pointer over the view: the column and the side panel fade to {low} ({fade()}, {time.time() - t0:.1f} s)')
if f:
    e.check(min((f.get('away') or {}).get('tools') or 0, (f.get('away') or {}).get('side') or 0) >= (f.get('delay') or 1.0), f'faded only after the delay, by the editor clock ({f.get("away")})')
e.shot('fade_away')
# away from the pointer, with a tool of the group in hand, the faded column is folded to that tool's line; the
# pointer on it brings the column up whole, and a click on a line takes its tool
folded = rects().get('group:row:build')
e.check(bool(folded) and folded[3] - folded[1] < 60, f'faded and away, the column is folded to one line ({folded})')
if folded:
    e.inp({'move': centre(folded)}, {'wait': 3}, frames=4)
r = until(lambda: rects().get('tool:Комната'), 3)
if e.check(bool(r), 'the pointer on the folded line opens the column again'):
    e.click(centre(r), frames=4)
    e.check(until(lambda: ui().get('tool_row') == 'build.room', 3), f'a click on a line takes its tool ({ui().get("tool_row")})')
    f = fade()
    e.check(f.get('tools') == 1, f'and the column is up while the pointer is on it ({f})')
e.inp({'move': away()}, frames=2)
until(lambda: fade().get('tools') == low, FADED_AFTER + 2)
# away from the pointer the column has folded to the line of the tool in hand
col = rects().get('group:row:build') or col
e.inp({'move': centre(col)}, frames=1)
f = fade()
e.check(f.get('tools') == 1, f'the pointer back on the column: opaque at once ({f})')
e.inp({'move': centre(side)}, frames=1)
f = fade()
e.check(f.get('side') == 1, f'the pointer on the side panel: opaque at once ({f})')
e.shot('fade_hover_side')

# a caret in a field of the side panel keeps it up
fresh()
seg = e.mark('seg:Вещи')
if seg:
    e.click(centre(seg), frames=6)
s = e.mark('cat:search')
if e.check(s is not None, 'the catalogue search field is on the side panel'):
    e.click(centre(s), frames=4)
    e.inp({'text': 'бочка'}, frames=4)
    e.inp({'move': away()}, frames=2)
    time.sleep(FADED_AFTER)
    u = ui()
    e.check(u.get('caret') and (u.get('fade') or {}).get('side') == 1, f'typing in the search: the side panel stays opaque (caret {u.get("caret")}, {u.get("fade")})')
    e.shot('fade_typing')
    e.inp({'key': 'Escape'}, frames=4)
    e.click(away(), frames=4)
    e.inp({'move': away()}, frames=2)
    f = until(lambda: (lambda x: x if x.get('side') == low else None)(fade()), FADED_AFTER + 2)
    e.check(bool(f) and not ui().get('caret'), f'the caret gone, the side panel fades again ({fade()})')

# switched off by a click in «Настройки»
fresh()
e.inp({'key_down': 'Control'}, {'key': ','}, {'key_up': 'Control'}, frames=8)
sw = until(lambda: e.mark('set:fade_panels'), 5)
if e.check(sw is not None, '«Настройки» has «Прозрачные панели»'):
    e.shot('settings_fade')
    e.click(centre(sw), frames=6)
    kept = lambda: (e.call(cmd='settings').get('settings') or {}).get('fade_panels')
    e.check(until(lambda: kept() is False, 3), f'a click switches it off ({kept()})')
e.inp({'key': 'Escape'}, frames=4)
fresh()
e.click(centre(e.mark('group:build')), frames=6)
e.inp({'move': away()}, frames=2)
time.sleep(FADED_AFTER)
f = fade()
e.check(f.get('tools') == 1 and f.get('side') == 1, f'switched off: nothing fades ({f})')
e.shot('fade_off')
fresh()
sys.exit(1 if e.done() else 0)
