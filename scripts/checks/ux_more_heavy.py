"""«Что тяжёлое» is on the first screen of «Ещё инструменты»: right after the window opens, with no wheel,
its tile lies whole inside the visible part of the list, and a click on it opens the window.

usage: ux_more_heavy.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import shutil, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre, new_map, until

e = Ed()


def rects():
    return (e.ui() or {}).get('rects') or {}


def inside(a, b, slack=1.0):
    return a[0] >= b[0] - slack and a[1] >= b[1] - slack and a[2] <= b[2] + slack and a[3] <= b[3] + slack


maps = new_map(e, 'heavy')
if until(lambda: e.ui().get('tour') is not None, 3):
    e.key('Escape', frames=6)
# the window belongs to the simple layout only
for layout in ('simple',):
    e.call(cmd='settings', set={'simple': True})
    e.settle(6)
    b = until(lambda: rects().get('tool:Ещё'), 8)
    if not e.check(b is not None, f'{layout}: the «Ещё» tile is on the tool strip'):
        continue
    e.click(centre(b), frames=8)
    if not e.check(until(lambda: rects().get('more:list'), 8) is not None, f'{layout}: «Ещё инструменты» opens'):
        continue
    e.settle(6)
    r = rects()
    band, h, first, edit = r.get('more:list'), r.get('more:view.heavy'), r.get('more:tool.light'), r.get('more:sel.duplicate')
    e.shot(f'more_heavy_{layout}')
    v = e.ui().get('view_rect')
    e.check(h is not None and inside(h, band), f'{layout}: the «Что тяжёлое» tile is whole inside the visible list without scrolling (tile {h}, list {band})')
    e.check(h is not None and v is not None and inside(band, v), f'{layout}: and the list itself is whole inside the view (list {band}, view {v})')
    e.check(None not in (h, first, edit) and first[1] <= h[1] and h[3] <= edit[1], f'{layout}: it stands in the first section, above «Правка» (tile {h}, «Копия» {edit})')
    if h:
        e.click(centre(h), frames=8)
        win = until(lambda: rects().get('opt:win'), 10)
        e.check(win is not None, f'{layout}: a click on the tile opens «Что тяжёлое»')
        e.check('more:list' not in rects(), f'{layout}: and «Ещё инструменты» is put away')
        e.shot(f'more_heavy_open_{layout}')
        if win:
            # the cross in the window's corner
            z = e.ui().get('zoom', 1.0)
            e.click([win[2] - 16 * z, win[1] + 16 * z], frames=8)
            e.check(until(lambda: 'opt:win' not in rects(), 8), f'{layout}: the cross closes it')

n = e.done()
if not n:
    shutil.rmtree(maps, ignore_errors=True)
sys.exit(1 if n else 0)
