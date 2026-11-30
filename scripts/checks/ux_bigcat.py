"""The large catalogue over the 3D view, through real input.

Opened by its button in the catalogue header: it covers the view with large tiles, the view under it gets
no wheel (the camera stays) and no click. The panel's search narrows it as typed; «Недавние» narrows it
too. Esc closes it, the button closes it. A click on a tile closes it and starts placing that model (the
tool and the model in the report and the status line), and a click on the ground places it.

usage: ux_bigcat.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
new_map(e, 'bigcat')
e.settle(20)


def tap(name, frames=6):
    r = until(lambda: e.mark(name), 4)
    if e.check(r is not None, f'{name} is on the screen'):
        e.click(centre(r), frames=frames)
    return r is not None


def big():
    return bool(e.ui().get('big_catalog'))


def tiles():
    return {k: v for k, v in e.ui().get('rects', {}).items() if k.startswith('big:') and k.split(':')[1].isdigit()}


def cam():
    c = e.call(cmd='status').get('camera') or {}
    return c.get('pos')


e.call(cmd='camera', pos=[0, -600, 400], ang=[35, 90])
e.settle(10)
tap('seg:Вещи')
tap('seg:Каталог')
panel_tile = e.mark('model:0')
tap('browser:big', frames=10)
e.check(until(big, 3), 'the button opens the large catalogue')
u = e.ui()
area, view = u['rects'].get('big:area'), u.get('view_rect')
e.check(area is not None and view is not None and all(abs(a - b) < 2 for a, b in zip(area, view)), f'it covers the 3D view ({area} over {view})')
t = until(tiles, 5)
e.check(len(t) >= 6, f'large tiles are shown ({len(t)} on screen)')
if t and panel_tile:
    w = t['big:0'][2] - t['big:0'][0]
    e.check(w > (panel_tile[2] - panel_tile[0]) * 1.3, f'the tiles are large: {w:.0f} wide against {panel_tile[2] - panel_tile[0]:.0f} in the panel')
e.shot('open')

# nothing under it reaches the view
c0 = cam()
mid = centre(view)
e.inp({'move': mid}, {'wait': 2}, {'wheel': -6}, frames=6)
e.inp({'move': [mid[0] + 30, mid[1]]}, {'press': 'right'}, {'drag': {'to': [mid[0] + 130, mid[1] + 40], 'frames': 8}}, {'release': 'right'}, frames=6)
c1 = cam()
e.check(c0 == c1, f'the wheel and a right drag over it leave the camera ({c0} -> {c1})')
e.check(big(), 'it is still open after them')

# the panel's search drives it
e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'barrel'}, frames=20)
e.settle(10)
rows = e.ui().get('cat_rows', [])
t = tiles()
e.check(big() and len(t) > 0, f'search «barrel» typed with the large catalogue open: still open, {len(t)} tiles')
e.check(rows and all('barrel' in r['model'].lower() or 'боч' in r['title'].lower() for r in rows),
        f'the tiles are the search\'s: {[r["title"] for r in rows[:6]]} (of {len(rows)} reported)')
e.shot('search')

# Esc closes it, the button opens and closes it
e.inp({'key': 'Escape'}, frames=6)
if big():
    e.inp({'key': 'Escape'}, frames=6)
e.check(not big(), 'Esc closes it')
tap('browser:big', frames=8)
e.check(big(), 'the button opens it again')
tap('browser:big', frames=8)
e.check(not big(), 'the button closes it')
tap('browser:big', frames=8)

# the keys of the map and of the tools do not reach behind it
u0 = e.ui()
mm0 = (e.call(cmd='status').get('minimap') or {}).get('show')
for k in ['k', 'w', 'g', '1', 'm', 'Delete']:
    e.key(k, frames=4)
u1 = e.ui()
mm1 = (e.call(cmd='status').get('minimap') or {}).get('show')
e.check(big(), 'tool and map keys leave it open')
e.check(u1.get('tool') == u0.get('tool') and u1.get('tool_row') == u0.get('tool_row'), f'K, W, G, 1 take no tool behind it ({u0.get("tool")} -> {u1.get("tool")}, row {u1.get("tool_row")})')
e.check(mm0 == mm1, f'M does not open the map from above behind it ({mm0} -> {mm1})')
# the command search over it: Esc closes the search only
e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=8)
e.check(until(lambda: e.ui().get('palette') is not None, 3), 'Ctrl+K opens the command search over it')
e.shot('palette_over')
e.inp({'key': 'Escape'}, frames=8)
u = e.ui()
e.check(u.get('palette') is None, 'Esc closes the command search')
e.check(big(), 'and the large catalogue stays open under it')

# a tile starts placing its model; the ground takes it
until(tiles, 4)
e.inp({'move': mid}, {'wait': 2}, {'wheel': 40}, frames=8)
t = tiles()
rows = e.ui().get('cat_rows') or []
# the grid may be scrolled: the first tile in sight, its model from the report's rows
k = min((int(n.split(':')[1]) for n in t), default=None)
first = rows[k]['model'] if k is not None and k < len(rows) else None
if e.check(bool(t) and first, f'a tile to take (big:{k}, {first})'):
    e.click(centre(t[f'big:{k}']), frames=8)
    u = e.ui()
    e.check(not u.get('big_catalog'), 'the click closes the large catalogue')
    e.check('Place' in u.get('tool', '') and first.lower() in u.get('tool', '').lower(), f'and starts placing it: tool {u.get("tool")}')
    print('  status line:', u.get('status_msg'), '| hint:', u.get('hint'))
    e.shot('placing')
    h0 = len(e.call(cmd='history')['undo'])
    e.click([mid[0], mid[1] + 80], frames=10)
    h1 = len(e.call(cmd='history')['undo'])
    stem = first.rsplit('/', 1)[-1].split('.')[0]
    found = e.call(cmd='list', query=stem, limit=20)['entities']
    e.check(h1 > h0 and any((x.get('model') or '').lower() == first.lower() for x in found), f'a click on the ground places it (undo {h0} -> {h1}, {len(found)} with {stem})')
    e.shot('placed')
    e.inp({'key': 'Escape'}, frames=4)

# «Недавние» drives it too: the model just placed (the placed thing is picked, its card is in front)
tap('seg:Вещи')
tap('seg:Каталог')
tap('browser:big', frames=8)
tap('quick:recent', frames=8)
rows = e.ui().get('cat_rows', [])
t = tiles()
e.check(big() and len(t) >= 1 and any(r['model'].lower() == (first or '').lower() for r in rows), f'«Недавние» shows the model just placed among {len(t)} tiles')
e.shot('recent')
tap('quick:all', frames=6)
e.inp({'key': 'Escape'}, frames=6)
sys.exit(1 if e.done() else 0)
