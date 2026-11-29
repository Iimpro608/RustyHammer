"""The simple layout shows only what a beginner needs every day; the rest stays in the full layout
and under «Ещё».

usage: ux_simple.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()
e.call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])

RARE_FILE = ['file:file.version', 'file:file.export', 'file:file.import', 'file:app.project', 'file:wf_rebuild']
RARE_CTX = ['ctx:Линейка отсюда', 'ctx:Свет здесь', 'ctx:Фигура игрока здесь', 'ctx:Запомнить вид камеры']


def file_items():
    m = e.mark('menu:Файл')
    e.inp({'click_at': centre(m)}, frames=6)
    r = e.ui().get('rects', {})
    e.inp({'key': 'Escape'}, frames=3)
    return r


def ctx_items():
    v = e.ui()['view_rect']
    e.rclick([v[0] + (v[2] - v[0]) * 0.3, v[1] + (v[3] - v[1]) * 0.7])
    r = e.ui().get('rects', {})
    return r


for simple in (False, True):
    e.reset_input()
    e.call(cmd='settings', set={'simple': simple})
    e.inp({'key': 'Escape'}, frames=4)
    e.settle(5)
    mode = 'simple' if simple else 'full'
    r = file_items()
    shown = [k for k in RARE_FILE if k in r]
    if simple:
        e.check(not shown, f'simple: rare File items are gone ({shown})')
        e.check('file:file.open' in r and 'file:file.save' in r and 'file:wf' in r, 'simple: open, save and the working copy stay')
    else:
        e.check(len(shown) == len(RARE_FILE), f'full: the File menu keeps all of them ({shown})')
    r = ctx_items()
    e.shot(f'ctx_{mode}')
    shown = [k for k in RARE_CTX if k in r]
    if simple:
        e.check(not shown and 'ctx:Перелететь сюда' in r, f'simple: the right-click menu keeps the daily lines only ({shown})')
    else:
        e.check(len(shown) == len(RARE_CTX), f'full: the right-click menu keeps the ruler, light, figure and bookmark ({shown})')
    e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)
    r = e.ui().get('rects', {})
    e.check('light:mode' not in r, f'{mode}: with flat light the light switch is out of the way until «Свет» is opened')
    e.inp({'key': '4'}, frames=4)
    e.settle(3)
    e.check('light:mode' in e.ui().get('rects', {}), f'{mode}: key 4 opens «Свет» with the light switch')
    e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)
    e.shot(f'base_{mode}')

# game light from «Ещё» brings the switch back, and it goes away again with flat light
e.call(cmd='settings', set={'simple': True})
e.settle(3)
e.inp({'key': 'Escape'}, frames=3)
m = e.mark('tool:Ещё')
e.inp({'click_at': centre(m)}, frames=6)
t = e.mark('more:view.lit_game')
e.check(t is not None, 'simple: «Свет как в игре» is under «Ещё»')
if t:
    e.inp({'click_at': centre(t)}, frames=10)
    e.inp({'key': 'Escape'}, frames=3)
    e.settle(20)
    e.check(e.mark('light:mode') is not None, 'simple: with game light on, the switch shows to go back')
    e.check(e.mark('light:overlay') is None, 'simple: the light-level overlay and shadow quality stay in the full layout')
    e.shot('lit_game_on')
    sw = e.mark('light:mode')
    if sw:
        e.inp({'click_at': [sw[0] + 20, (sw[1] + sw[3]) / 2]}, frames=10)
        e.settle(10)
        e.check(e.mark('light:mode') is None, 'simple: back on flat light the switch hides again')
e.call(cmd='settings', set={'simple': False})

sys.exit(1 if e.done() else 0)
