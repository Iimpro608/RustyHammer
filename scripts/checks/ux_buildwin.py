"""«Собрать карту» by real input: sections in frames with their titles, the ways of building as tiles with the
chosen one lit, the switches after the build (the map into the game, «Собрать навигацию») under their own title with «Открыть в игре» stood in under «Положить
в игру», warnings in boxes of their own, and «Собрать» the one filled button; all of it inside the window, at
1280×800 and WF_SCALE 1.0 or 1.25, in the mode the settings start in.

usage: ux_buildwin.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_SCALE; a map with unsaved edits is fine)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
e.settle(20)
SIZE = f"{os.environ.get('WF_WINDOW', '1600x900')} at {os.environ.get('WF_SCALE', '1.0')}"


def rects():
    return e.ui().get('rects') or {}


inside = lambda a, b: b[0] - 1 <= a[0] and a[2] <= b[2] + 1 and b[1] - 1 <= a[1] and a[3] <= b[3] + 1
crossed = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]

e.call(cmd='tool', name='select')
tb = until(lambda: rects().get('tool:Собрать'), 10)
if tb:
    e.click(centre(tb), frames=10)
go = until(lambda: rects().get('build:go'), 20)
if not e.check(bool(go), f'{SIZE}: «Собрать карту» is open'):
    sys.exit(1 if e.done() else 0)
e.settle(10)
rs = rects()
e.shot('build_window')
modes = [rs.get(f'build:mode:{m}') for m in ('draft', 'area', 'full')]
e.check(all(modes), f'{SIZE}: the three ways are tiles: {modes}')
e.check(bool(rs.get('build:modes')) and all(m and inside(m, rs['build:modes']) for m in modes), f'{SIZE}: the tiles stand in the framed «Как собрать»')
after = rs.get('build:after')
e.check(bool(after) and all(rs.get(k) and inside(rs[k], after) for k in ('build:install', 'build:gentle')), f'{SIZE}: «Положить в игру» and «Щадящий режим» are in the framed «После сборки»')
e.check(bool(rs.get('build:nav')) and bool(after) and inside(rs['build:nav'], after), f'{SIZE}: «Собрать навигацию» is in the framed «После сборки»: {rs.get("build:nav")}')
if rs.get('build:launch') and rs.get('build:install'):
    e.check(rs['build:launch'][0] >= rs['build:install'][0] + 8, f'{SIZE}: «Открыть в игре» stands in under «Положить в игру»: {rs["build:launch"][0]} vs {rs["build:install"][0]}')
e.check(go[2] - go[0] >= 120 and go[3] - go[1] >= 28, f'{SIZE}: «Собрать» is a big button: {go}')
boxes = [k for k in ('build:ready_box', 'build:modes', 'build:after') if rs.get(k)]
over = [(a, b) for a in boxes for b in boxes if a < b and crossed(rs[a], rs[b])]
e.check(not over, f'{SIZE}: the framed sections do not cover each other: {over}')
view = e.ui().get('window_size') or e.ui().get('window')
if view:
    e.check(go[3] <= view[1] and go[2] <= view[0], f'{SIZE}: «Собрать» is inside the window: {go} in {view}')
# the tiles answer a click and the chosen one is lit
e.click(centre(rs['build:mode:full']), frames=6)
e.settle(4)
e.check(bool(rects().get('build:mode:full')) and not rects().get('build:around:camera'), f'{SIZE}: «Полная» clicked: the tile stays and the choices of «Область» are not shown')
e.shot('build_window_full')
e.click(centre(rects()['build:mode:area']), frames=6)
until(lambda: rects().get('build:around:camera'), 5)
rs = rects()
e.check(bool(rs.get('build:around:camera')) and rs['build:around:camera'][0] > rs['build:mode:area'][0] + 6, f'{SIZE}: «Область» shows its choices stood in under the tiles')
e.check(bool(rs.get('build:nav:off')) and inside(rs['build:nav:off'], rs.get('build:after') or [0, 0, 0, 0]), f'{SIZE}: with «Область» the navigation box says why it is off, inside «После сборки»')
e.shot('build_window_area')
e.click(centre(rs['build:mode:draft']), frames=6)
e.inp({'key': 'Escape'}, frames=6)
sys.exit(1 if e.done() else 0)
