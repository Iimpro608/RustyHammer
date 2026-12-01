"""The view switches on the top bar change what they name, and the «Вид» menu shows the same, through real input.

Each switch (ground grid, snapping, even light, terrain outline, entity icons, 2D view from the top) is
clicked on the bar (or in its folded menu): its state flips, the thing it names follows (lines of the grid,
the 2D view, icons drawn over the view), and in «Полный» the «Вид» menu shows the new state; a click on
the menu's own checkbox flips it back on the bar. Then the ground grid on a new snow map and a new grass
map: shots without and with it; the lines must change a visible share of the view and leave both pixels
well apart from the ground's brightness (the dark band on snow, the light line on grass).

usage: ux_viewbar.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until
from PIL import Image, ImageChops

e = Ed()
e.wait_loaded()
e.settle(20)


def scale():
    try:
        return float(os.environ.get('WF_TAG', '').rsplit('_', 1)[-1])
    except ValueError:
        return 1.0


K = scale()
# «Простой» has no «Вид» menu: there the bar is the only place of these switches
SIMPLE = e.mark('menu:Вид') is None


def bar():
    return e.ui().get('viewbar') or {}


def press(code):
    """A click on the switch, on the bar or in its folded menu."""
    r = e.mark(f'vt:{code}')
    if r is None and e.mark('vt:menu'):
        e.click(centre(e.mark('vt:menu')), frames=6)
        r = until(lambda: e.mark(f'vt:{code}'), 3)
        if r:
            e.click(centre(r), frames=6)
        e.inp({'key': 'Escape'}, frames=4)
        return r is not None
    if r:
        e.click(centre(r), frames=6)
    return r is not None


def named(code, u):
    """What the switch is about, as the editor reports it apart from the switch."""
    if code == 'grid':
        g = u.get('ground_grid') or {}
        return bool(g.get('on')) and g.get('lines', 0) > 0
    if code == 'top':
        return any(v.get('view') == 'top' for v in u.get('views', []))
    if code == 'markers':
        return u.get('markers_drawn', 0) > 0
    return None


def menu_state(code):
    """The «Вид» menu's checkbox for it: 'on', 'off' or None."""
    m = e.mark('menu:Вид')
    if not m:
        return None, None
    e.click(centre(m), frames=6)
    rects = until(lambda: {k: v for k, v in e.ui().get('rects', {}).items() if k.startswith(f'view:{code}:')}, 3) or {}
    if not rects:
        e.inp({'key': 'Escape'}, frames=4)
        return None, None
    k, r = next(iter(rects.items()))
    return k.rsplit(':', 1)[1], r


# a dark map may show the light hint over the view; the camera looks at the ground near the middle
# entity icons need entities in sight: the camera looks at a light of the map
lamp = next((x for x in e.call(cmd='list', query='light', limit=20)['entities'] if x.get('origin')), None)
if lamp:
    o = lamp['origin']
    e.call(cmd='camera', pos=[o[0] - 260, o[1] - 260, o[2] + 160], ang=[25, 45])
else:
    e.call(cmd='camera', pos=[0, -600, 700], ang=[45, 90])
e.settle(10)
for code in ['grid', 'snap', 'even', 'terrain', 'markers', 'top']:
    before = bar().get(code)
    u0 = e.ui()
    n0 = named(code, u0)
    ok = press(code)
    e.check(ok, f'{code}: the switch is on the bar')
    after = until(lambda: bar().get(code) != before, 5) and bar().get(code)
    e.check(before is not None and after == (not before), f'{code}: one click flips it {before} -> {after}')
    if n0 is not None:
        n1 = until(lambda: named(code, e.ui()) != n0, 6)
        n1 = named(code, e.ui())
        e.check(n1 == (not n0), f'{code}: what it names follows: {n0} -> {n1}')
    e.shot(f'vt_{code}')
    if not SIMPLE:
        st, r = menu_state(code)
        want = 'on' if after else 'off'
        e.check(st == want, f'{code}: the «Вид» menu shows the same state ({st}, bar {want})')
        if r:
            e.click(centre(r), frames=6)
            back = until(lambda: bar().get(code) == before, 5) and bar().get(code)
            e.check(back == before, f'{code}: its checkbox in the «Вид» menu flips the bar back ({back})')
        e.inp({'key': 'Escape'}, frames=4)
    else:
        press(code)
    until(lambda: bar().get(code) == before, 5)
    e.check(bar().get(code) == before, f'{code}: back as it was ({bar().get(code)})')


def lum(p):
    return 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]


def grid_pixels(off, on, view):
    a = Image.open(off).convert('RGB')
    b = Image.open(on).convert('RGB')
    box = tuple(int(v * K) for v in (view[0] + 8, view[1] + 60, view[2] - 8, view[3] - 8))
    a, b = a.crop(box), b.crop(box)
    pa, pb = list(a.get_flattened_data()), list(b.get_flattened_data())
    n = len(pa)
    changed = dark = light = 0
    for x, y in zip(pa, pb):
        if max(abs(x[i] - y[i]) for i in range(3)) > 40:
            changed += 1
            d = lum(y) - lum(x)
            if d < -40:
                dark += 1
            elif d > 40:
                light += 1
    ground = tuple(sum(p[i] for p in pa) // max(1, n) for i in range(3))
    return changed / n, dark / n, light / n, ground


for ground in ('snow', 'grass'):
    d = os.path.join(os.path.dirname(os.path.abspath(os.environ.get('WF_SHOTS', '.'))), 'maps', f'grid_{ground}').replace(os.sep, '/')
    e.call(cmd='new_map', name=f'grid_{ground}', size='small', ground=ground, time='day', dir=d, force=True)
    until(lambda: e.call(cmd='status').get('loaded') or e.call(cmd='status').get('state') == 'ready', 300)
    e.settle(10)
    e.call(cmd='camera', pos=[0, -900, 700], ang=[40, 90])
    e.settle(30)
    v = e.ui().get('view_rect')
    if bar().get('grid'):
        press('grid')
    e.settle(10)
    off = e.shot(f'grid_{ground}_off')
    press('grid')
    until(lambda: (e.ui().get('ground_grid') or {}).get('lines', 0) > 0, 5)
    e.settle(10)
    g = e.ui().get('ground_grid') or {}
    on = e.shot(f'grid_{ground}_on')
    e.check(g.get('on') and g.get('lines', 0) >= 4 and g.get('area'), f'{ground}: the grid is drawn: {g.get("lines")} lines every {g.get("spacing_m")} m over the area {g.get("area")}')
    ch, dk, lt, gm = grid_pixels(off, on, v)
    print(f'  {ground}: ground {gm}, changed {ch:.2%}, darker {dk:.2%}, lighter {lt:.2%}')
    e.check(ch >= 0.01, f'{ground}: the lines change {ch:.2%} of the view (>= 1%)')
    # on white snow the dark band carries the line, on grass mostly the light line: what counts is pixels
    # that stand apart from the ground by a clear step, either way
    e.check(dk + lt >= 0.01, f'{ground}: {dk + lt:.2%} of the view stands apart from the ground by more than 40 levels (darker {dk:.2%}, lighter {lt:.2%}; >= 1%)')
    time.sleep(2)
    ms_on = e.call(cmd='status').get('frame_ms')
    press('grid')
    e.settle(4)
    time.sleep(2)
    ms_off = e.call(cmd='status').get('frame_ms')
    print(f'  {ground}: frame {ms_off} ms without the grid, {ms_on} ms with it (hidden window, smoothed)')

sys.exit(1 if e.done() else 0)
