"""The open «Строить» column leaves the middle of the view to the world, by real input, in «Простой» and «Полный», at
WF_SCALE (1.0 and 1.25) and WF_WINDOW (1280×800):
  1. G takes a tool of «Строить» and opens its column: the column ends left of the middle of the view;
  2. the pointer goes to the middle: the column folds to the line of the tool in hand, the pointer is over the world;
  3. a click in the middle stays with the world: the tool in hand is the same, no line of the column took it;
  4. a press in the middle dragged onto the folded line: the drag stays the world's (the pointer counts as over the
     world all the way), the release takes no tool;
  5. the pointer on the tile or the line opens the column again, every line of the group in it.
usage: ux_column_mid.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_SCALE; any open map)"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
e.settle(20)
SIZE = f"{os.environ.get('WF_WINDOW', '1600x900')} at {os.environ.get('WF_SCALE', '1.0')}"


def ui():
    return e.ui()


def rects():
    return ui().get('rects') or {}


def lines():
    """The tool lines of the open column (the top bar has tool: marks of its own)."""
    rs = rects()
    col = rs.get('group:row:build')
    if not col:
        return []
    return [r for k, r in rs.items() if k.startswith('tool:') and col[0] - 1 <= r[0] and r[2] <= col[2] + 1 and col[1] - 1 <= r[1] and r[3] <= col[3] + 1]


for simple in (True, False):
    mode = 'simple' if simple else 'full'
    e.call(cmd='settings', set={'simple': simple})
    e.inp({'key': 'Escape'}, frames=4)
    view = until(lambda: rects().get('view'), 5)
    mid = [(view[0] + view[2]) / 2, (view[1] + view[3]) / 2]
    # 1
    tile = rects().get('group:build')
    keys_before = rects().get('keys:panel')
    keys_were_open = bool(keys_before) and keys_before[3] - keys_before[1] > 50
    e.inp({'move': [mid[0], view[3] - 40]}, {'wait': 2}, frames=2)
    e.key('G', frames=8)
    col = until(lambda: rects().get('group:row:build'), 5)
    if not e.check(bool(col), f'{SIZE} {mode}: G opens «Строить»'):
        continue
    held = ui().get('tool_row')
    e.check(bool(held), f'{SIZE} {mode}: G takes a tool of the group ({held})')
    # the pointer on the tile: the whole column
    if tile:
        e.inp({'move': centre(tile)}, {'wait': 3}, frames=4)
    open_col = rects().get('group:row:build')
    many = len(lines())
    e.check(many >= 5, f'{SIZE} {mode}: the pointer on the tile opens the whole group ({many} lines)')
    e.check(open_col and open_col[2] < mid[0], f'{SIZE} {mode}: the open column {open_col} ends left of the middle of the view {mid}')
    free = view[2] - (open_col or view)[2]
    e.check(free >= (view[2] - view[0]) / 2, f'{SIZE} {mode}: the view right of the open column is at least half its width ({free:.0f} of {view[2] - view[0]:.0f})')
    # at 1.0 two columns fit left of the middle: the group spreads into them and keeps to the upper part of the
    # view; at 1.25 only one fits, and it may run the whole height with the keys panel folded under it
    if float(os.environ.get('WF_SCALE', '1.0')) < 1.1:
        tall = (open_col or view)[3] - (open_col or view)[1]
        e.check(tall <= 0.65 * (view[3] - view[1]), f'{SIZE} {mode}: the open column keeps to the upper part of the view ({tall:.0f} of {view[3] - view[1]:.0f} high)')
    e.shot(f'mid_{mode}_open')
    # 2
    e.inp({'move': mid}, {'wait': 4}, frames=4)
    u = ui()
    folded = (u.get('rects') or {}).get('group:row:build')
    e.check(not u.get('over_ui'), f'{SIZE} {mode}: the pointer in the middle is over the world')
    e.check(folded and len(lines()) == 1 and not (folded[0] <= mid[0] <= folded[2] and folded[1] <= mid[1] <= folded[3]),
            f'{SIZE} {mode}: the column folds to the line of the tool in hand ({len(lines())} line(s), {folded})')
    e.shot(f'mid_{mode}_folded')
    # 3
    e.click(mid, frames=6)
    e.check(ui().get('tool_row') == held, f'{SIZE} {mode}: a click in the middle leaves the tool in hand ({ui().get("tool_row")} vs {held})')
    e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=4)
    e.key('Escape', frames=2)
    e.key('G', frames=6)
    held = ui().get('tool_row')
    # 4
    e.inp({'move': mid}, {'wait': 4}, frames=4)
    line = next(iter(lines()), None)
    if e.check(bool(line), f'{SIZE} {mode}: the folded line is drawn'):
        e.inp({'move': mid}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': centre(line), 'frames': 12}}, {'wait': 3}, frames=3)
        u = ui()
        e.check(not u.get('over_ui'), f'{SIZE} {mode}: a drag from the middle over the column stays the world\'s')
        e.check(len(lines()) == 1, f'{SIZE} {mode}: the drag does not open the column on its way ({len(lines())} lines)')
        e.inp({'release': 'left'}, frames=6)
        e.check(ui().get('tool_row') == held, f'{SIZE} {mode}: the release over the column takes no tool ({ui().get("tool_row")} vs {held})')
        e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=4)
        # 5
        e.inp({'move': centre(line)}, {'wait': 4}, frames=4)
        e.check(len(lines()) >= min(many, 2), f'{SIZE} {mode}: the pointer on the line opens the column again ({len(lines())} of {many} lines)')
        e.shot(f'mid_{mode}_again')
    e.reset_input()
    e.key('Escape', frames=4)
    # a column that made the keys panel keep to its title line gives it back once it is gone
    e.inp({'move': mid}, {'wait': 4}, frames=4)
    keys = until(lambda: (lambda r: r if r and not rects().get('group:row:build') and r[3] - r[1] > 50 else None)(rects().get('keys:panel')), 3)
    e.check(not keys_were_open or bool(keys), f'{SIZE} {mode}: with the column gone the keys panel is open again ({rects().get("keys:panel")})')
sys.exit(1 if e.done() else 0)
