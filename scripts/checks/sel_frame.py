"""Selecting many things with a frame, through real input, on a copy of the big map.

- A drag on empty ground with «Выбор» draws a frame with a live count by it; the count is what the release
  selects. Drawn to the right it takes what lies wholly inside, drawn to the left everything it touches
  (the touching frame takes at least as much).
- Shift+drag adds, Ctrl+drag takes away.
- «Удалить» after a frame is one undo step, and Ctrl+Z brings every thing back.
- A drag that starts on a thing moves that thing and draws no frame.
- «Блоки» mode: a frame over models only selects no model.
- A built house is one thing for the frame: wholly inside or touched, all its blocks are selected.
- The same frame works in the view from above.
- On a map with thousands of things a count takes a few milliseconds.

usage: sel_frame.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_EDITOR_ERR)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False})


def sel_ents():
    return set(e.call(cmd='status').get('selection') or [])


def nents():
    return e.call(cmd='status')['counts']['point_entities']


def sel_brushes():
    return e.call(cmd='brush', op='info').get('selected') or 0


def clear():
    e.reset_input()
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='select', ids=[], clear=True)
    e.call(cmd='brush', op='clear')
    e.settle(4)


def alt(n):
    e.inp({'key_down': 'Alt'}, {'key': str(n)}, {'key_up': 'Alt'}, frames=6)
    e.settle(4)


def frame():
    return e.ui().get('frame')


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


def frame_drag(a, b, mods=(), name=None):
    """Press at a, drag to b, read the live frame before letting go; returns that reading."""
    downs = [{'key_down': m} for m in mods]
    ups = [{'key_up': m} for m in mods]
    e.inp({'move': a}, {'wait': 2}, *downs, {'wait': 1}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': b, 'frames': 14}}, {'wait': 2}, frames=3)
    # the count is redone by the clock: give it a moment before reading
    f = until(lambda: (frame() or {}).get('label') and frame(), 3) or frame()
    time.sleep(0.2)
    f = frame() or f
    if name:
        e.shot(name)
    e.inp({'release': 'left'}, {'wait': 2}, *ups, frames=6)
    e.settle(4)
    return f or {}


e.call(cmd='tool', name='select')
alt(1)
st = e.call(cmd='status')
print('things on the map:', st['counts']['point_entities'], 'props:', st['counts']['props'])

# a field with houses, barrels and trees, from high above
e.call(cmd='camera', pos=[-8176, 12108, 2600], ang=[89, 90])
e.settle(30)
time.sleep(1.5)
vr = e.ui()['view_rect']
z = e.ui().get('zoom') or 1.0
W, H = (vr[2] - vr[0]) * z, (vr[3] - vr[1]) * z
X0, Y0 = vr[0] * z, vr[1] * z


def at(fx, fy):
    return [X0 + W * fx, Y0 + H * fy]


clear()
# ---------------------------------------------------------------- inside, to the right
a = empty_spot(at(0.3, 0.3))
b = at(0.62, 0.7)
f1 = frame_drag(a, b, name='frame_inside')
n1 = f1.get('ents', 0)
e.check(f1.get('over') == 'view' and not f1.get('touch'), f'a drag to the right is a frame of things wholly inside ({f1.get("over")}, touch {f1.get("touch")})')
e.check(n1 > 3, f'the frame counted things while dragged ({n1}; «{(f1.get("label") or [""])[0]}»)')
e.check('выбрано' in (f1.get('label') or [''])[0] and 'целиком' in (f1.get('label') or ['', ''])[1], f'the frame says what it takes and by which rule ({f1.get("label")})')
s1 = sel_ents()
e.check(len(s1) >= n1 > 0 and len(s1) <= n1 + 8, f'the release selects what the count said ({len(s1)} for {n1})')
cost = f1.get('cost_ms', 999)
e.check(cost < 60, f'a count over the big map takes little time ({cost:.1f} ms)')
e.check(frame() is None, 'the frame is gone after the release')

# the selected things lie inside the frame on screen
lo = [min(a[0], b[0]), min(a[1], b[1])]
hi = [max(a[0], b[0]), max(a[1], b[1])]
ids = sorted(s1)[:25]
outside = []
for i in ids:
    o = (e.ent(i) or {}).get('origin')
    if not o:
        continue
    px = e.call(cmd='house', op='screen', pts=[o])['px'][0]
    if px is None or not (lo[0] - 2 <= px[0] * 1 <= hi[0] + 2 and lo[1] - 2 <= px[1] <= hi[1] + 2):
        outside.append((i, px))
e.check(not outside, f'every selected thing stands inside the frame on screen ({outside[:3]})')

# ---------------------------------------------------------------- touching, to the left
clear()
a2 = empty_spot(at(0.62, 0.3))
f2 = frame_drag(a2, at(0.3, 0.7), name='frame_touch')
n2 = f2.get('ents', 0)
e.check(f2.get('touch') and 'задето' in (f2.get('label') or ['', ''])[1], f'a drag to the left is a touching frame and says so ({f2.get("label")})')
e.check(n2 >= n1, f'the touching frame takes at least what the inside one did ({n2} >= {n1})')
s2 = sel_ents()
e.check(len(s2) >= n2 > 0, f'the release selects the touched things ({len(s2)} for {n2})')

# ---------------------------------------------------------------- Shift adds, Ctrl takes away
clear()
frame_drag(a, b)
base = sel_ents()
a3 = empty_spot(at(0.66, 0.15))
f3 = frame_drag(a3, at(0.95, 0.85), mods=('Shift',), name='frame_add')
added = sel_ents()
e.check('добавить' in (f3.get('label') or [''])[0], f'Shift: the frame says it adds ({(f3.get("label") or [""])[0]})')
e.check(base < added and len(added) >= len(base) + f3.get('ents', 0) - 2, f'Shift+drag adds to the selection ({len(base)} -> {len(added)}, frame {f3.get("ents")})')
f4 = frame_drag(a, b, mods=('Control',), name='frame_take')
left = sel_ents()
e.check('убрать' in (f4.get('label') or [''])[0], f'Ctrl: the frame says it takes away ({(f4.get("label") or [""])[0]})')
e.check(not (left & base) and left and left <= added, f'Ctrl+drag takes the first frame back out ({len(added)} -> {len(left)}, still in {len(left & base)})')

# ---------------------------------------------------------------- one undo step for what follows
undo0 = e.call(cmd='status').get('undo') or 0
n_before = nents()
e.inp({'move': at(0.5, 0.95)}, {'key': 'Delete'}, frames=6)
e.settle(10)
gone = n_before - nents()
undo1 = e.call(cmd='status').get('undo') or 0
e.check(gone >= len(left) - 2 and undo1 == undo0 + 1, f'«Удалить» takes all the framed things in one step ({gone} gone of {len(left)}, undo {undo0} -> {undo1})')
e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=8)
e.settle(10)
e.check(nents() == n_before, f'Ctrl+Z brings every one back ({nents()} of {n_before})')

# ---------------------------------------------------------------- a drag from a thing moves it
clear()
thing = None
for i in sorted(s1):
    o = (e.ent(i) or {}).get('origin')
    px = e.call(cmd='house', op='screen', pts=[o])['px'][0] if o else None
    if not px:
        continue
    e.inp({'move': px}, {'wait': 2}, frames=3)
    time.sleep(0.3)
    e.settle(2)
    if i in (e.ui().get('hover_ids') or [])[:1]:
        thing = (i, o, px)
        break
if e.check(thing is not None, 'a thing to press on'):
    i, o, px = thing
    e.inp({'move': px}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': [px[0] + 60, px[1] + 25], 'frames': 12}}, {'wait': 2}, frames=3)
    no_frame = frame() is None
    e.inp({'release': 'left'}, frames=6)
    e.settle(6)
    o2 = e.ent(i)['origin']
    moved = abs(o2[0] - o[0]) + abs(o2[1] - o[1])
    e.check(moved > 8 and no_frame and sel_ents() == {i}, f'a drag that starts on a thing moves it and draws no frame (moved {moved:.0f}, frame {not no_frame}, sel {sorted(sel_ents())[:3]})')
    e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=8)

# ---------------------------------------------------------------- the mode filter
clear()
alt(3)
f5 = frame_drag(a, b, name='frame_blocks_mode')
e.check(not sel_ents(), f'«Блоки»: a frame over models selects no model ({len(sel_ents())})')
e.check(f5.get('ents', 0) == 0, f'«Блоки»: the count has no models in it ({f5.get("ents")})')
alt(1)

# ---------------------------------------------------------------- the view from above
clear()
e.call(cmd='camera', pos=[-8176, 12108, 2600], ang=[89, 90])
e.call(cmd='ui', views=['top'])
e.settle(20)
tr = until(lambda: e.mark('ortho:top'), 4)
if e.check(tr is not None, 'the view from above is open'):
    c = centre(tr)
    w, h = tr[2] - tr[0], tr[3] - tr[1]
    def top_free(p):
        # trees' crowns cover most of the ground from above: look over the left half for a clear spot
        for gy in range(0, 12):
            for gx in range(0, 10):
                q = [tr[0] + 15 + gx * (w * 0.5 / 10), tr[1] + 25 + gy * (h * 0.45 / 12)]
                e.inp({'move': q}, {'wait': 2}, frames=3)
                v = next((x for x in e.ui().get('views') or [] if x.get('view') == 'top'), {})
                if v.get('hover') is None:
                    return q
        return p

    ta = top_free([c[0] - w * 0.3, c[1] - h * 0.3])
    f9 = frame_drag(ta, [ta[0] + w * 0.4, ta[1] + h * 0.45], name='frame_top')
    n9 = f9.get('ents', 0)
    e.check(f9.get('over') == 'top' and n9 > 0, f'the frame above counts too ({f9.get("over")}, {n9})')
    e.check(len(sel_ents()) >= n9 > 0, f'and selects what it counted ({len(sel_ents())} for {n9})')
    e.call(cmd='ui', views=[])

# ---------------------------------------------------------------- a built house is one thing
# on a small flat map of its own: the big map has no level spot near the camera
new_map(e, 'selhouse')
e.settle(20)
e.call(cmd='tool', name='select')
clear()
hx, hy = 0, 0
e.call(cmd='camera', pos=[hx, hy, 1400], ang=[89, 90])
e.settle(20)
r = e.call(cmd='house', op='house', a=[hx, hy])
e.settle(20)
alt(3)
info = e.call(cmd='house', op='info')
walls = [p for p in info.get('parts', [])]
e.check(len(walls) > 3, f'a house was built to frame ({len(walls)} parts)')
pts = []
for p in walls:
    for k in ('a', 'b'):
        if p.get(k):
            pts.append([p[k][0], p[k][1], p.get('top') or p.get('base') or 0])
    for q in p.get('poly') or []:
        z = p.get('z')
        pts.append([q[0], q[1], (z[-1] if isinstance(z, list) else z) or 0])
px = [q for q in e.call(cmd='house', op='screen', pts=pts)['px'] if q]
if e.check(len(px) > 3, 'the house is on screen'):
    hlo = [min(q[0] for q in px), min(q[1] for q in px)]
    hhi = [max(q[0] for q in px), max(q[1] for q in px)]
    pad = 60
    fa = empty_spot([hlo[0] - pad, hlo[1] - pad], step=6)
    f6 = frame_drag(fa, [hhi[0] + pad, hhi[1] + pad], name='frame_house')
    e.check(f6.get('houses') == 1, f'a frame round the house counts one house ({f6.get("houses")}, «{(f6.get("label") or [""])[0]}»)')
    nb = sel_brushes()
    want = sum(p.get('brushes', 0) for p in walls)
    e.check(nb == want, f'the release selects all the house ({nb} blocks of {want})')
    clear()
    mid = [(hlo[0] + hhi[0]) / 2, (hlo[1] + hhi[1]) / 2]
    f7 = frame_drag(fa, mid)
    e.check(f7.get('houses', 0) == 0, f'to the right over half the house: the house is not wholly inside, not taken ({f7.get("houses")})')
    clear()
    fb = empty_spot([hhi[0] + pad, hhi[1] + pad], step=6)
    f8 = frame_drag(fb, mid, name='frame_house_touch')
    e.check(f8.get('houses') == 1 and sel_brushes() == nb, f'to the left over half the house: touched, the whole house is taken ({f8.get("houses")}, {sel_brushes()} of {nb})')
alt(1)

sys.exit(1 if e.done() else 0)
