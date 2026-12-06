"""The big windows in the look of «Собрать карту», by real input where a person would use it, at 1280×800 and
WF_SCALE 1.0 or 1.25:
- «Настройки» (Ctrl+,): every section's page starts with its own title, icon and name, inside the window;
- «Проверка карты»: the hole test framed with its own button, the list framed under its own title, «Собрать
  карту…» the filled main button under them; a click on it opens «Собрать карту»;
- «Лимиты движка»: where the numbers come from framed above, the list of limits framed under its own title.
Nothing runs out of its window, the framed parts do not cover each other.

usage: ux_bigwins.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_SCALE; any open map)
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


inside = lambda a, b: bool(a) and bool(b) and b[0] - 1 <= a[0] and a[2] <= b[2] + 1 and b[1] - 1 <= a[1] and a[3] <= b[3] + 1
crossed = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]

# «Настройки»
e.inp({'key_down': 'Control'}, {'key': ','}, {'key_up': 'Control'}, frames=8)
win = until(lambda: rects().get('win:settings'), 10)
if e.check(bool(win), f'{SIZE}: Ctrl+, opens «Настройки»'):
    e.settle(6)
    e.shot('settings')
    secs = sorted(k for k in rects() if k.startswith('settings:section:'))
    e.check(len(secs) >= 5, f'{SIZE}: the sections are listed ({len(secs)})')
    for k in secs:
        e.click(centre(rects()[k]), frames=6)
        t = until(lambda: rects().get('settings:title'), 3)
        rs = rects()
        e.check(inside(t, rs.get('settings:scroll') or rs.get('win:settings')), f'{SIZE}: «{k[17:]}» starts with its title inside the page: {t}')
    e.key('Escape', frames=6)

# «Проверка карты»
e.call(cmd='ready', op='open')
box = until(lambda: rects().get('ready:list_box'), 10)
e.settle(6)
rs = rects()
e.shot('ready')
holes, again, go = rs.get('ready:holes_box'), rs.get('ready:again') or rs.get('ready:stop'), rs.get('ready:build')
e.check(bool(holes) and inside(again, holes), f'{SIZE}: the hole test is framed with its own button: {holes} {again}')
# the list's scroll area names the most it may take; what it shows starts inside the box, as wide as it
lst_r = rs.get('ready:list')
e.check(bool(box and lst_r) and box[0] <= lst_r[0] and lst_r[2] <= box[2] and box[1] <= lst_r[1] < box[3], f'{SIZE}: the list stands in the framed «Что мешает»: {lst_r} in {box}')
e.check(bool(holes and box) and not crossed(holes, box), f'{SIZE}: the two framed parts do not cover each other')
e.check(bool(go) and go[2] - go[0] >= 120 and go[3] - go[1] >= 28 and box and go[1] >= box[3] - 1, f'{SIZE}: «Собрать карту…» is the big button under the list: {go}')
if go:
    e.click(centre(go), frames=8)
    e.check(bool(until(lambda: rects().get('build:go'), 10)), f'{SIZE}: a click on «Собрать карту…» opens «Собрать карту»')
    e.key('Escape', frames=6)

# «Лимиты движка»
e.call(cmd='limits', open=True)
# a resizable window takes a few frames to settle on its size
until(lambda: (lambda r: r.get('limits:list_box') and inside(r.get('limits:scroll'), r['limits:list_box']))(rects()), 10)
e.settle(6)
lst = rects().get('limits:list_box')
rs = rects()
e.shot('limits')
about = rs.get('limits:about')
e.check(bool(about) and inside(rs.get('limits:intro'), about), f'{SIZE}: where the numbers come from is framed: {about}')
e.check(bool(lst) and inside(rs.get('limits:scroll'), lst), f'{SIZE}: the limits stand in their framed list: {lst}')
e.check(bool(about and lst) and not crossed(about, lst), f'{SIZE}: the two framed parts do not cover each other')
view = e.ui().get('window_size') or e.ui().get('window')
if view and lst:
    e.check(lst[3] <= view[1] and lst[2] <= view[0], f'{SIZE}: the list is inside the window: {lst} in {view}')
sys.exit(1 if e.done() else 0)
