"""The main surfaces at a large interface, by real input: every control a newcomer sees lies inside the window,
and a click on its centre lands on it.

Opens the top bar menus, the mode menu and each mode with its strip, the settings window, and on a new map the
«С чего начать» tiles. A control is a named mark (`ui` → `rects`); one the window does not show whole is cut or
unreachable, unless it sits in a scrolling column and the wheel brings it into sight. Clicks go to the mark's
centre: a menu then opens, a mode becomes current, a settings page comes to the front, a tile starts its tool.

usage: scale_walk.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_SCALE, WF_WINDOW; on a sandbox's map)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map, until

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False})
e.settle(6)
SIZE = os.environ.get('WF_WINDOW', '1600x900')


def win():
    u = e.ui()
    w = u.get('window_size') or u.get('window')
    if w:
        return w[0], w[1]
    pw, ph = (int(x) for x in SIZE.split('x'))
    f = float(os.environ.get('WF_SCALE') or 1.0)
    return pw / f, ph / f


W, H = win()
print(f'window {W:.0f}x{H:.0f} (logical) at {SIZE}', flush=True)


def rects():
    return e.ui().get('rects') or {}


def inside(r, slack=1.0):
    return r[0] >= -slack and r[1] >= -slack and r[2] <= W + slack and r[3] <= H + slack


def esc(n=2):
    for _ in range(n):
        e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)


def wheel_to(name, shown):
    """A menu taller than the window scrolls: the wheel over one of its shown rows brings `name` up."""
    if not shown:
        return False
    for _ in range(12):
        r = rects().get(name)
        if r and inside(r):
            return True
        # marks are not clipped: a row past the scroll's fold still reads as shown, the first one is in sight
        e.inp({'move': centre(shown[0])}, {'wait': 2}, {'wheel': -2}, frames=4)
    return False


def all_inside(where, names, scroll_area=None):
    """Each named control inside the window; one below a scrolling column's fold is brought up by the wheel."""
    rs = rects()
    out = []
    for n in names:
        r = rs.get(n)
        if r is None or r[2] - r[0] < 1 or r[3] - r[1] < 1:
            continue
        if inside(r):
            continue
        if scroll_area and e.reach(n, scroll_area) and inside(rects().get(n)):
            continue
        if not scroll_area and wheel_to(n, [rs[k] for k in names if k in rs and inside(rs[k])]):
            continue
        out.append((n, [round(x) for x in r]))
    e.check(not out, f'{SIZE} {where}: {len(names)} controls inside the {W:.0f}x{H:.0f} window, outside: {out}')
    return out


# ---------------------------------------------------------------- top bar
rs = rects()
top = [k for k in rs if k.startswith('menu:') or k.startswith('top:')]
e.shot('walk_start')
all_inside('top bar', top)
for m in ['menu:Файл', 'menu:Места', 'menu:Слои', 'menu:Вид', 'menu:2D']:
    r = rects().get(m)
    if not e.check(r is not None, f'{SIZE} {m} is on the top bar'):
        continue
    before = set(rects())
    e.click(centre(r), frames=6)
    e.settle(4)
    rs = rects()
    new = [k for k in rs if k not in before]
    e.check(bool(new), f'{SIZE} a click on the centre of {m} opens its menu ({len(new)} new controls)')
    all_inside(f'{m} open', new)
    esc()

# ---------------------------------------------------------------- the mode menu and every mode
codes = []
r = rects().get('top:workmode')
if e.check(r is not None, f'{SIZE} the mode button is on the top bar'):
    e.click(centre(r), frames=6)
    e.settle(4)
    rs = rects()
    codes = [k for k in rs if k.startswith('workmode:')]
    e.shot('walk_workmode')
    all_inside('mode menu', codes)
    esc()
for k in codes:
    e.click(centre(rects()['top:workmode']), frames=6)
    e.settle(4)
    r = e.mark(k)
    if r is None:
        e.check(False, f'{SIZE} {k} in the reopened mode menu')
        esc()
        continue
    e.click(centre(r), frames=6)
    e.settle(8)
    mode = e.ui().get('work_mode')
    code = k.split(':', 1)[1]
    e.check(mode == code, f'{SIZE} a click on the centre of {k} makes it the mode (now {mode})')
    esc(1)
    rs = rects()
    tiles = [n for n in rs if n.startswith('mode:tool:') or n == 'mode:more']
    all_inside(f'mode {code} strip', tiles, scroll_area='strip')
e.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
e.settle(6)

# ---------------------------------------------------------------- settings
e.inp({'key_down': 'Control'}, {'key': 'K'}, {'key_up': 'Control'}, frames=6)
e.settle(4)
e.inp({'text': 'Настройки'}, {'wait': 4}, frames=4)
e.inp({'key': 'Enter'}, frames=8)
e.settle(10)
rs = rects()
w = rs.get('win:settings')
if e.check(w is not None, f'{SIZE} the settings window opens'):
    e.check(inside(w), f'{SIZE} the settings window lies inside the window: {w}')
    secs = [k for k in rs if k.startswith('settings:section:')]
    e.shot('walk_settings')
    all_inside('settings pages', secs)
    for k in secs:
        r = rects().get(k)
        if not r:
            continue
        e.click(centre(r), frames=6)
        e.settle(4)
        rs = rects()
        e.check(f'set:' in ''.join(x for x in rs if x.startswith('set:')) or k.endswith('keys'), f'{SIZE} a click on the centre of {k} shows its page')
        e.check(inside(rs.get('win:settings') or [0, 0, 0, 0]), f'{SIZE} {k}: the settings window stays inside the window')
    ctl = [k for k in rects() if k.startswith('settings:') and not k.startswith('settings:sec:')]
    all_inside('settings bottom row', [k for k in ctl if k.startswith('settings:reset')])
esc(2)

# ---------------------------------------------------------------- «С чего начать» on a new map
new_map(e, 'walk_starter')
e.settle(30)
until(lambda: rects().get('starter:panel'), 20)
rs = rects()
tiles = [k for k in rs if k.startswith('starter:')]
e.shot('walk_starter')
view = e.ui().get('view_rect')
if e.check('starter:panel' in rs, f'{SIZE} «С чего начать» is shown on a new map'):
    p = rs['starter:panel']
    e.check(view is None or (p[0] >= view[0] - 1 and p[2] <= view[2] + 1 and p[3] <= view[3] + 1), f'{SIZE} «С чего начать» lies inside the 3D view: {p}, view {view}')
    all_inside('starter tiles', tiles)
    r = rs.get('starter:terrain')
    if r:
        e.click(centre(r), frames=8)
        e.settle(8)
        mode = e.ui().get('tool_mode')
        e.check(mode == 'sculpt' or 'starter:panel' not in rects(), f'{SIZE} a click on the centre of «Слепить рельеф» starts the tool (mode {mode})')
esc(2)

sys.exit(1 if e.done() else 0)
