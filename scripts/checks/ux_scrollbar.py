"""Scrolling windows keep their scrollbar beside the content, not over it, through real input.

«Настройки» opened from the gear and «Лимиты движка» from the status line: the «Скорость» value and the
status word at the right end of every limits row end left of the scrolled area's right edge, where the bar
begins; the «Скорость» value is whole (wrapped, not cut). The side panel with the catalogue's scrolled grid
keeps its width over time: a row wider than the room left beside the bar would push it out frame by frame.
Shots of both windows are kept for a look.

usage: ux_scrollbar.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
e.settle(20)

import time
# egui::Panel::right("side").default_size in ui.rs
SIDE_DEFAULT = 372.0
u0 = e.ui()
w0 = (u0.get('view_rect') or [0, 0, 0, 0])[2]
# window_size is in pixels, view_rect in points
win = (u0.get('window_size') or [0, 0])[0] / (u0.get('zoom') or 1.0)
time.sleep(3)
w1 = (e.ui().get('view_rect') or [0, 0, 0, 0])[2]
e.check(w0 > 0 and abs(w1 - w0) < 1 and w1 >= win - SIDE_DEFAULT - 2,
        f'the side panel keeps its width beside the catalogue: view right edge {w0:.0f} -> {w1:.0f}, window {win:.0f}, default panel {SIDE_DEFAULT:.0f}')

# «Настройки» from the gear
g = until(lambda: e.mark('top:settings'), 10)
if e.check(g is not None, f'the gear is on the top bar ({g})'):
    e.click(centre(g), frames=8)
    pic = until(lambda: e.mark('settings:section:picture'), 5)
    if pic:
        e.click(centre(pic), frames=6)
    sp = until(lambda: e.mark('settings:speed'), 5)
    sc = e.mark('settings:scroll')
    e.shot('settings')
    e.check(sp is not None and sc is not None, f'«Настройки» open with the «Скорость» row ({sp}) and its scrolled area ({sc})')
    if sp and sc:
        e.check(sp[2] <= sc[2] + 0.5, f'the «Скорость» value ends left of the scrollbar: right {sp[2]:.0f} <= {sc[2]:.0f}')
        e.check(sp[0] >= sc[0], f'the «Скорость» value starts inside the area ({sp[0]:.0f} >= {sc[0]:.0f})')
    e.inp({'key': 'Escape'}, frames=6)
    if e.mark('settings:speed'):
        e.click(centre(g), frames=6)

# «Лимиты движка» from the status line
c = until(lambda: e.mark('status:limits'), 30)
if e.check(c is not None, f'the limits word is in the status line ({c})'):
    e.click(centre(c), frames=10)
    sc = until(lambda: e.mark('limits:scroll'), 5)
    e.settle(6)
    rects = e.ui().get('rects', {})
    rows = {k: v for k, v in rects.items() if k.startswith('limits:status:')}
    e.shot('limits')
    e.check(sc is not None and len(rows) >= 3, f'«Лимиты движка» open: area {sc}, {len(rows)} rows shown')
    if sc:
        over = [(k.split(':')[2], round(v[2])) for k, v in rows.items() if v[2] > sc[2] + 0.5 and v[1] < sc[3]]
        e.check(not over, f'every status word ends left of the scrollbar at {sc[2]:.0f} (over: {over})')
        intro = rects.get('limits:intro')
        e.check(intro is not None and intro[2] <= sc[2] + 12, f'the intro line keeps inside the window ({intro})')
    # scrolled to the end, the last rows too
    if sc:
        e.inp({'move': centre(sc)}, {'wheel': -40}, frames=8)
        rects = e.ui().get('rects', {})
        rows = {k: v for k, v in rects.items() if k.startswith('limits:status:') and sc[1] <= v[1] <= sc[3]}
        over = [(k.split(':')[2], round(v[2])) for k, v in rows.items() if v[2] > sc[2] + 0.5]
        e.shot('limits_end')
        e.check(rows and not over, f'scrolled down, {len(rows)} rows, none under the bar (over: {over})')

sys.exit(1 if e.done() else 0)
