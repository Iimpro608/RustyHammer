"""The «С чего начать» tiles never lie under a window: on a new empty map they stand over the view, any
window opened by key or mouse takes them off the screen, closing it brings them back, and a tile still
does its job afterwards.

usage: ux_starter.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import shutil, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre, new_map, png_size, until

e = Ed()
TILES = ['starter:terrain', 'starter:water', 'starter:forest', 'starter:house', 'starter:sky']


def ui():
    return e.ui() or {}


def rects():
    return ui().get('rects') or {}


def tiles():
    r = rects()
    return [r[k] for k in TILES if k in r]


def shown():
    return len(tiles()) == 5


def gone():
    r = rects()
    return not any(k.startswith('starter:') for k in r)


def dialog():
    return e.call(cmd='compile', op='status').get('dialog')


def windows():
    return ui().get('windows') or {}


def cross(mark):
    """A click on the cross in the corner of the window whose frame carries this mark."""
    win = rects().get(mark)
    z = ui().get('zoom', 1.0)
    if win:
        e.click([win[2] - 16 * z, win[1] + 16 * z], frames=8)


def chord(mod, k):
    e.inp({'key_down': mod}, {'key': k}, {'key_up': mod}, frames=6)


def more():
    b = rects().get('tool:Ещё')
    if b:
        e.click(centre(b), frames=8)


def heavy():
    more()
    h = until(lambda: rects().get('more:view.heavy'), 5)
    if h:
        e.click(centre(h), frames=8)


# name, how a person opens it, what says it is open, how it is closed
CASES = [
    ('«Как пользоваться» (F1)', lambda: e.key('F1', frames=6), lambda: ui().get('help'), lambda: e.key('Escape', frames=6)),
    ('«Собрать карту» (F9)', lambda: e.key('F9', frames=6), dialog, lambda: e.key('Escape', frames=6)),
    ('«Найти команду» (Ctrl+K)', lambda: chord('Control', 'k'), lambda: ui().get('palette') is not None, lambda: e.key('Escape', frames=6)),
    ('«Клавиши» (Shift+F1)', lambda: chord('Shift', 'F1'), lambda: windows().get('keys'), lambda: chord('Shift', 'F1')),
]
# «Ещё инструменты» is a window of the simple layout only
SIMPLE = [
    ('«Ещё инструменты»', more, lambda: 'more:list' in rects(), lambda: e.key('Escape', frames=6)),
    ('«Что тяжёлое»', heavy, lambda: 'opt:win' in rects(), lambda: cross('opt:win')),
]

maps = new_map(e, 'starter')
if until(lambda: ui().get('tour') is not None, 3):
    e.key('Escape', frames=6)
for layout, simple in (('full', False), ('simple', True)):
    e.call(cmd='settings', set={'simple': simple})
    e.settle(6)
    if not e.check(until(shown, 10), f'{layout}: the five tiles stand over the empty map ({len(tiles())} of 5)'):
        e.shot(f'starter_none_{layout}')
        continue
    shot = e.shot(f'starter_free_{layout}')
    w, h = png_size(shot)
    v = ui().get('view_rect') or [0, 0, w, h]
    e.check(all(t[0] >= v[0] and t[2] <= v[2] and t[1] >= v[1] and t[3] <= min(v[3], h) for t in tiles()), f'{layout}: the tiles are whole inside the view {v}')
    for k, (name, open_it, is_open, close_it) in enumerate(CASES + (SIMPLE if simple else [])):
        open_it()
        if not e.check(until(is_open, 8), f'{layout}: {name} opens'):
            e.shot(f'starter_noopen_{layout}_{k}')
            continue
        e.check(until(gone, 3), f'{layout}: with {name} open the tiles are off the screen (left: {[n for n in rects() if n.startswith("starter:")]})')
        e.shot(f'starter_window_{layout}_{k}')
        close_it()
        e.check(until(lambda: not is_open(), 8), f'{layout}: {name} closes')
        e.check(until(shown, 5), f'{layout}: the tiles are back after {name}')
    e.shot(f'starter_back_{layout}')

# a tile still works after all that
t = rects().get('starter:terrain')
if e.check(t is not None, 'the «Слепить рельеф» tile is there'):
    e.click(centre(t), frames=8)
    e.check(until(lambda: ui().get('tool') == 'Terrain', 5), f'the tile switches to the terrain tool (tool {ui().get("tool")})')
    e.check(until(gone, 3), 'and the tiles step aside for the tool')
    e.shot('starter_tool')

n = e.done()
if not n:
    shutil.rmtree(maps, ignore_errors=True)
sys.exit(1 if n else 0)
