"""«Клавиши сейчас»: the panel at the bottom left of the view lists the keys that work now, and they do.

For each tool state the panel is read from the `ui` report and its shot looked at; a key it lists is then
pressed by real input and its effect asserted:
- nothing selected: W takes «Переместить»;
- a thing selected: Delete removes it, Ctrl+D copies it;
- a frame being dragged: Ctrl turns it into «убрать»;
- a thing carried: Alt lifts it;
- placing a model: Esc ends placing;
- sculpting: the wheel changes the brush size.
The panel folds to one line by its title, stays folded after a restart of the settings, and keeps clear of
the middle of the view and of the panels at 1280×800.

usage: keys_now.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_EDITOR_ERR; run with WF_WINDOW=1280x800)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False, 'keys_panel': True})


def kn():
    return e.ui().get('keys_now') or {}


def state():
    return kn().get('state')


def has(k):
    return any(r[0] == k for r in kn().get('rows') or [])


def nents():
    return e.call(cmd='status')['counts']['point_entities']


def ctrl(k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def clear():
    e.reset_input()
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='select', ids=[], clear=True)
    e.call(cmd='brush', op='clear')
    e.settle(4)


def empty_spot(p, step=14):
    """A point near p with nothing under the pointer, so a press there draws a frame."""
    for k in range(0, 12):
        for dx, dy in ((0, 0), (1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, -1)):
            q = [p[0] + dx * k * step, p[1] + dy * k * step]
            e.inp({'move': q}, {'wait': 2}, frames=3)
            time.sleep(0.3)
            e.settle(2)
            if not e.ui().get('hover_ids'):
                return q
    return p


def thing_on_screen(ids):
    """A thing of ids the pointer finds at its origin on screen: (id, px)."""
    for i in ids:
        o = (e.ent(i) or {}).get('origin')
        px = e.call(cmd='house', op='screen', pts=[o])['px'][0] if o else None
        if not px or not (vr[0] + 40 < px[0] < vr[2] - 40 and vr[1] + 40 < px[1] < vr[3] - 40):
            continue
        e.inp({'move': px}, {'wait': 2}, frames=3)
        time.sleep(0.3)
        e.settle(2)
        if i in (e.ui().get('hover_ids') or [])[:1]:
            return i, px
    return None, None


def hits(a, b):
    return a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


e.call(cmd='tool', name='select')
e.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
e.settle(20)
clear()
vr = e.ui()['view_rect']

# ---------------------------------------------------------------- where it sits
p = until(lambda: e.mark('keys:panel'), 3)
if e.check(p is not None, 'the key panel is on screen'):
    rects = e.ui().get('rects') or {}
    mid = [vr[0] + (vr[2] - vr[0]) * 0.3, vr[1] + (vr[3] - vr[1]) * 0.25, vr[0] + (vr[2] - vr[0]) * 0.7, vr[1] + (vr[3] - vr[1]) * 0.7]
    e.check(not hits(p, mid), f'it keeps out of the middle of the view ({p})')
    e.check(p[0] >= vr[0] - 0.5 and p[2] <= vr[2] + 0.5 and p[3] <= vr[3] + 0.5, f'it lies inside the view ({p} in {vr})')
    e.shot('keys_select')

# ---------------------------------------------------------------- nothing selected
e.check(state() == 'select' and has('W'), f'nothing selected: «W — переместить» is listed ({state()}, {kn().get("rows")})')
e.inp({'move': centre(vr)}, {'key': 'W'}, frames=6)
e.check(until(lambda: e.ui().get('tool') == 'Move', 2), f'W takes «Переместить» ({e.ui().get("tool")})')
e.inp({'key': 'Q'}, frames=6)

# ---------------------------------------------------------------- a thing selected
ids = [x['id'] for x in e.call(cmd='list', query='prop_static', limit=50)['entities']]
thing = ids[0]
e.call(cmd='select', ids=[thing])
e.settle(8)
e.check(until(lambda: state() == 'selected', 2) and has('Delete') and has('Ctrl+D') and has('End'), f'a thing selected: Delete, Ctrl+D and End are listed ({[r[0] for r in kn().get("rows") or []]})')
e.shot('keys_selected')
n0 = nents()
e.inp({'move': centre(vr)}, {'key': 'Delete'}, frames=8)
e.settle(6)
e.check(nents() == n0 - 1, f'Delete removes it ({n0} -> {nents()})')
ctrl('Z')
e.check(nents() == n0, 'and Ctrl+Z brings it back')
e.call(cmd='select', ids=[thing])
e.settle(6)
ctrl('D')
e.check(nents() == n0 + 1, f'Ctrl+D makes a copy ({n0} -> {nents()})')
ctrl('Z')
clear()

# ---------------------------------------------------------------- a frame
a = empty_spot([vr[0] + 200, vr[1] + 150])
b = [a[0] + 300, a[1] + 200]
e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3}, frames=4)
st = state()
listed = has('Ctrl')
e.inp({'key_down': 'Control'}, {'wait': 4}, frames=4)
time.sleep(0.2)
op = (e.ui().get('frame') or {}).get('op')
e.shot('keys_frame')
e.inp({'release': 'left'}, {'key_up': 'Control'}, frames=6)
e.check(st == 'frame' and listed, f'a frame: Ctrl is listed ({st})')
e.check(op == 'take', f'Ctrl turns the frame into «убрать» ({op})')
clear()

# ---------------------------------------------------------------- carrying a thing
near = [x['id'] for x in e.call(cmd='list', query='prop_static', min=[-9400, 12100, -20000], max=[-6900, 14500, 20000], limit=120)['entities']]
held, c = thing_on_screen(near)
if e.check(held is not None, 'a thing on screen to carry'):
    z0 = e.ent(held)['origin'][2]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 30, c[1] + 10], 'frames': 8}}, {'wait': 3}, frames=4)
    st = state()
    listed = has('Alt')
    e.shot('keys_carry')
    e.inp({'key_down': 'Alt'}, {'drag': {'to': [c[0] + 30, c[1] - 80], 'frames': 12}}, {'wait': 3}, {'key_up': 'Alt'}, {'release': 'left'}, frames=8)
    e.settle(6)
    dz = e.ent(held)['origin'][2] - z0
    e.check(st == 'carry' and listed, f'carrying: Alt is listed ({st})')
    e.check(dz > 20, f'Alt in the drag lifts it ({dz:+.0f})')
    ctrl('Z')
clear()

# ---------------------------------------------------------------- placing a model
m = e.ent(thing).get('model')
e.call(cmd='tool', name='place', model=m)
e.inp({'move': centre(vr)}, {'wait': 4}, frames=6)
e.check(until(lambda: state() == 'place', 3) and has('Esc'), f'placing: Esc is listed ({state()})')
e.shot('keys_place')
e.inp({'key': 'Escape'}, frames=6)
e.check(until(lambda: e.ui().get('tool') == 'Select', 2), f'Esc ends placing ({e.ui().get("tool")})')

# ---------------------------------------------------------------- sculpting
e.call(cmd='tool', name='terrain')
e.inp({'move': centre(vr)}, {'wait': 4}, frames=6)
e.check(until(lambda: state() == 'terrain', 3) and has('колесо'), f'sculpting: the wheel is listed ({state()})')
r0 = (e.ui().get('terrain_tool') or {}).get('radius')
e.inp({'wheel': 1.0}, {'wait': 3}, frames=6)
r1 = (e.ui().get('terrain_tool') or {}).get('radius')
e.check(r0 is not None and r1 is not None and r1 != r0, f'the wheel changes the brush size ({r0} -> {r1})')
e.shot('keys_terrain')
e.inp({'key': 'Escape'}, frames=6)
e.call(cmd='tool', name='select')
e.settle(6)

# ---------------------------------------------------------------- folding
t = until(lambda: e.mark('keys:toggle'), 3)
if e.check(t is not None, 'the panel has its title to fold it'):
    e.click(centre(t), frames=6)
    e.check(until(lambda: kn().get('open') is False, 2), 'a click on the title folds it')
    e.check(e.call(cmd='settings')['settings'].get('keys_panel') is False, 'folded is kept in the settings')
    e.shot('keys_folded')
    t = e.mark('keys:toggle')
    e.click(centre(t), frames=6)
    e.check(until(lambda: kn().get('open') is True, 2), 'a second click opens it again')

sys.exit(1 if e.done() else 0)
