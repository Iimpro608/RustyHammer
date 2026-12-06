"""A shape cut out stays live until it is cut: moved, sized by its handles, cut where it was left and that big.
Real input through the control port; the results are asserted in the document.

- «Вырезать форму», a circle on a floor: a click on it leaves it as it was; dragged from inside it moves; its
  rim gives the radius, on the grid, and Ctrl leaves the grid; while the rim is held the pieces are worked out
  again, and a circle dragged off the floor says why it cannot be cut before it is let go. «Готово» cuts it and
  leaves the tool: the hole is where it was left and as big, one step of undo.
- A rectangle: a side dragged moves that side only; the right button takes the sketch away, so do Esc and
  «Заново».
- «Проём»: let go on a wall it waits, uncut; moved from inside, its top dragged up, «Готово» cuts it there
  and that big, through the wall. Esc takes a waiting one away.
- Saved and opened again the pieces are there; a draft build with the game's compilers goes through.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> [WF_CUT_SCALE=1.25] [WF_CUT_MODE=full] python live_shape.py
"""
import math, os
import fixlib as F
import freegeo as G
from fixlib import check

SCALE = os.environ.get('WF_CUT_SCALE', '1.0')
FULL = os.environ.get('WF_CUT_MODE') == 'full'
TAG = 'live_shape' + ('' if SCALE == '1.0' else '_' + SCALE.replace('.', '')) + ('_full' if FULL else '')
BACK = {'1.0': 0.0, '1.25': 0.6}.get(SCALE, 0.0)
GRID = 8


def still(e, name):
    """The rect of `name` once it stops moving: a panel scrolled by the wheel glides on for a few frames."""
    r = e.rect(name)
    for _ in range(20):
        e.settle(2)
        r2 = e.rect(name)
        if r2 == r:
            return r2
        r = r2
    return r


def reveal(e, name):
    """A button of the card scrolled into sight with the wheel first, as a hand would."""
    opts = name.startswith(('hole:', 'shape:', 'cut:', 'cutkind:'))
    for _ in range(14):
        try:
            r = e.wait_rect(name, 4)
        except RuntimeError:
            r = None
        view = e.rect('view') or [0, 40, 1000, 600]
        bottom = view[3] - 4
        b = e.rect('card:view') if opts else None
        if b:
            bottom = min(bottom, b[1])
        # the options scroll under the tabs above them: a chip reported up there is hidden, a click lands on a tab
        tabs = e.rect('tab:world') if opts else None
        top = max(view[1], tabs[3] + 4) if tabs else view[1]
        if r and r[1] >= top and r[3] <= bottom:
            break
        down = not r or r[3] > bottom
        x = (r[0] + r[2]) / 2 if r else view[2] + 40
        y = bottom - 30 if opts else (view[1] + view[3]) / 2
        e.inp({'move': [x, y]}, {'wait': 2}, {'wheel': -1 if down else 1}, {'wait': 4}, frames=4)


def press(e, name, frames=8):
    reveal(e, name)
    r = still(e, name) or e.wait_rect(name)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def cam(e, pos, ang, back=None):
    """The camera at `pos` looking along `ang`, stood back at the larger scales and slid right of the open tool
    column, so what it looks at is in the middle of the view left free."""
    p, y = math.radians(ang[0]), math.radians(ang[1])
    fwd = [math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p)]
    right = [math.sin(y), -math.cos(y), 0.0]
    back = BACK if back is None else back
    at = [pos[k] - fwd[k] * 800 * back for k in range(3)]
    e.call(cmd='camera', pos=at, ang=ang)
    view = e.rect('view')
    rs = (e.call(cmd='ui') or {}).get('rects') or {}
    col = [r for k, r in rs.items() if k.startswith('group:row:')]
    if not view or (BACK == 0.0 and not col):
        return
    # the part of the view the open column leaves: right of it, or below it when it runs down most of the view
    # («Полный» at the larger scales), above the keys panel
    below = None
    if col:
        c = [min(r[0] for r in col), min(r[1] for r in col), max(r[2] for r in col), max(r[3] for r in col)]
        keys = rs.get('keys:panel')
        right_of = [c[2] + 8, view[1], view[2], view[3]]
        below = [view[0], c[3] + 8, view[2], (keys[1] - 4) if keys else view[3]]
        above = [view[0], view[1], view[2], c[1] - 8]
        area = lambda r: max(0, r[2] - r[0]) * max(0, r[3] - r[1])
        free = max((right_of, below, above), key=area)
        below = None if free is right_of else free
    else:
        free = [view[0] + 180, view[1], view[2], view[3]]
    look = [pos[k] + fwd[k] * 700 for k in range(3)]
    a, b, c = e.call(cmd='house', op='screen', pts=[look, [look[k] + right[k] * 100 for k in range(3)], [look[0], look[1], look[2] + 100]])['px']
    if not a or not b or abs(b[0] - a[0]) < 1:
        return
    slide = ((free[0] + free[2]) / 2 - a[0]) / ((b[0] - a[0]) / 100)
    lift = 0.0
    if below and c and abs(c[1] - a[1]) >= 1:
        lift = ((free[1] + free[3]) / 2 - a[1]) / ((c[1] - a[1]) / 100)
    e.call(cmd='camera', pos=[at[0] - right[0] * slide, at[1] - right[1] * slide, at[2] - lift], ang=ang)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8, button='left'):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': button}, frames=frames)
    e.settle(6)


def drag3(e, a, b, frames=14, hold=None):
    """A left drag from `a` to `b` (Source points); `hold` is a key held through it."""
    a, b = px(e, a, b)
    seq = [{'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}]
    if hold:
        seq.append({'key_down': hold})
    seq += [{'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}]
    if hold:
        seq.append({'key_up': hold})
    e.inp(*seq, frames=8)
    e.settle(6)


def held(e, a, b, frames=14):
    """Pressed at `a` and dragged to `b`, still held: the caller looks, then lets go with `let_go`."""
    a, b = px(e, a, b)
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 6}, frames=8)


def let_go(e):
    e.inp({'release': 'left'}, frames=8)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def ui(e):
    return e.call(cmd='ui')


def sk(e):
    return ui(e).get('shape') or {}


def cu(e):
    return ui(e).get('cut') or {}


def solids(e):
    """Every block of the map as saved: {id: text}."""
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    return G.solids_of(open(path, encoding='utf-8', errors='replace').read())


def solid_at(texts, p):
    return any(G.inside(t, p) for t in texts if t)


PICKS = [(-160, 160, 16), (40, 200, 16), (-60, 200, 16), (160, 200, 16), (-100, -100, 16)]
RECTS = [(-160, 160, 16), (-96, 176, 16), (160, 176, 16), (-112, -128, 16), (176, -120, 16)]


def free_spot(e, spots, reach=(0, 0)):
    """The first of spots that shows in the 3D view clear of every panel over it, with room each (units)
    around it: the panels standing over the view differ with the scale and the mode."""
    rs = (ui(e).get('rects') or {})
    view = rs.get('view')
    over = [r for k, r in rs.items() if k.split(':')[0] in ('keys', 'starter', 'daylight', 'card', 'group', 'shape', 'cut', 'hint', 'strip') or k.startswith(('tool:', 'window:'))]
    for s in spots:
        pts = [s, (s[0] - reach[0], s[1] - reach[1], s[2]), (s[0] + reach[0] + 32, s[1] + reach[1], s[2])]
        q = px(e, *pts)
        if all(p and view and view[0] + 8 < p[0] < view[2] - 8 and view[1] + 8 < p[1] < view[3] - 8 and not any(r[0] - 6 <= p[0] <= r[2] + 6 and r[1] - 6 <= p[1] <= r[3] + 6 for r in over) for p in q):
            return s
    return spots[0]


def pick_floor(e):
    """A click on the floor where it shows clear of the panels: the first spot that picks a part of it."""
    for s in [free_spot(e, PICKS)] + PICKS:
        click3(e, s)
        if picked(e):
            return s
        print('  nothing picked at', s, px(e, s))


def uv_of(made):
    return made.get('c') if made else None


# the scale comes from WF_SCALE alone (the two multiply); the one-time offer of the game light is taken as read:
# it stands over the middle of a small view, where these checks aim
exe = F.setup({'ui_scale': 1.0, 'simple': not FULL, 'game_view_hint_seen': True, 'daylight_hint_seen': True})
e = F.Ed(exe, TAG, extra_env={'WF_SCALE': SCALE})
try:
    e.new_map('live', size='small')
    FLOOR = e.call(cmd='brush', op='box', lo=[-256, -256, 0], hi=[256, 256, 16])['created']
    WALL = e.call(cmd='brush', op='box', lo=[384, -32, 16], hi=[704, 32, 208])['created']
    e.key('Escape')
    # a grid coarser than the 1 unit a new map starts with, so keeping to it shows
    e.call(cmd='view', snap=True, grid=GRID)
    # in «Полный» at the larger scales the open column runs down most of the view: the keys panel is folded to
    # its title, as a hand would, so what is left below the column can be worked in
    if FULL and SCALE != '1.0' and e.rect('keys:toggle'):
        e.click('keys:toggle', frames=6)
    whole_floor, whole_wall = G.volume(text(e, FLOOR)), G.volume(text(e, WALL))
    FCAM = dict(pos=[0, -560, 420], ang=[42, 90])
    cam(e, **FCAM)
    e.settle(8)

    # ---------------------------------------------------------------- a circle on the floor
    e.call(cmd='tool', name='select')
    e.settle(4)
    pick_floor(e)
    print(e.shot('a_pick'))
    check(picked(e) == [FLOOR], f'a click picks the floor: {picked(e)}')
    press(e, 'brush:shapecut', frames=8)
    cam(e, **FCAM)
    press(e, 'shape:kind:circle', frames=6)
    u0 = e.status()['undo']
    drag3(e, (0, 0, 16), (48, 0, 16))
    s = sk(e)
    m = s.get('made') or {}
    check(s.get('placed') and s.get('brush') == FLOOR and m.get('r') == 48, f'a circle 48 across its middle put down on the floor: {s.get("placed")} {s.get("brush")} {m}')
    c0 = uv_of(m)
    print(e.shot('a0_circle'))

    o0 = s.get('outline')
    click3(e, (0, 0, 16))
    s = sk(e)
    check(s.get('placed') and s.get('outline') == o0, f'a click on the circle leaves it as it was: {s.get("placed")}')

    drag3(e, (0, 0, 16), (64, 32, 16))
    s = sk(e)
    m = s.get('made') or {}
    c1 = uv_of(m)
    check(c0 and c1 and abs(math.dist(c0, c1) - math.hypot(64, 32)) < 0.6 and m.get('r') == 48, f'dragged from inside it moves by (64, 32) and keeps its size: {c0} -> {c1}, r {m.get("r")}')
    print(e.shot('a1_moved'))

    # the rim, held: the radius on the grid and the pieces worked out before it is let go
    held(e, (64 + 48, 32, 16), (64 + 81, 32, 16))
    s = sk(e)
    m = s.get('made') or {}
    check(s.get('dragging') and m.get('r') == 80 and (s.get('preview') or 0) > 0 and s.get('why') is None, f'the rim held at 81: radius 80 on the grid, pieces shown while held: r {m.get("r")}, pieces {s.get("preview")}, {s.get("why")}')
    print(e.shot('a2_rim_held'))
    let_go(e)
    # with Ctrl the radius is not kept to the grid
    drag3(e, (64 + 80, 32, 16), (64 + 83, 32, 16), hold='Control')
    r = (sk(e).get('made') or {}).get('r') or 0
    check(abs(r - 83) <= 1.5 and r % GRID != 0, f'with Ctrl the radius is off the grid: {r}')
    drag3(e, (64 + r, 32, 16), (64 + 64, 32, 16))
    s = sk(e)
    check((s.get('made') or {}).get('r') == 64 and s.get('placed'), f'back to 64 on the grid: {s.get("made")}')

    # dragged off the floor the reason is said while it is still held; brought back it can be cut again
    held(e, (64, 32, 16), (240, 32, 16))
    s = sk(e)
    check(s.get('dragging') and s.get('why'), f'dragged off the floor it says why it cannot be cut while held: {s.get("why")}')
    print(e.shot('a3_off'))
    let_go(e)
    s = sk(e)
    check(s.get('placed') and s.get('why'), f'let go off the floor it stays, with the reason: {s.get("why")}')
    drag3(e, (240, 32, 16), (64, 32, 16))
    s = sk(e)
    c2 = uv_of(s.get('made'))
    check(s.get('why') is None and (s.get('preview') or 0) > 0 and c2 and math.dist(c1, c2) < 0.6, f'dragged back it can be cut: {s.get("why")} at {c2}')
    check(e.status()['undo'] == u0 and text(e, FLOOR) is not None, 'nothing was cut by any of it')
    print(e.shot('a4_ready'))

    press(e, 'shape:done', frames=10)
    F.until(lambda: e.status()['undo'] == u0 + 1, 8)
    e.settle(8)
    check(ui(e).get('tool') == 'Select', f'«Готово» leaves the tool: {ui(e).get("tool")}')
    check(e.status()['undo'] == u0 + 1, f'one step of undo: {u0} -> {e.status()["undo"]}')
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) > 3 and all(texts) and all(G.fault(t) is None for t in texts), f'the floor is closed convex pieces ({len(parts)})')
    # where it was left: open over (64, 32), solid just past its rim and where it was first drawn
    check(not solid_at(texts, [64, 32, 8]) and not solid_at(texts, [64 + 56, 32, 8]), 'the hole is where the circle was left, 64 across its middle')
    check(solid_at(texts, [64 + 72, 32, 8]) and solid_at(texts, [-40, -40, 8]), 'and no bigger, and not where it was first drawn')
    removed = whole_floor - sum(G.volume(t) for t in texts)
    area16 = 8 * 64 * 64 * math.sin(2 * math.pi / 16)
    check(abs(removed - area16 * 16) < area16 * 16 * 0.05, f'the volume taken out is the circle 128 across through 16: {removed:.0f} vs {area16 * 16:.0f}')
    print(e.shot('a5_cut'))

    # ---------------------------------------------------------------- a rectangle: a side, then taken away
    pick_floor(e)
    press(e, 'brush:shapecut', frames=8)
    cam(e, **FCAM)
    press(e, 'shape:kind:rect', frames=6)
    R = free_spot(e, RECTS, reach=(64, 32))
    # close over it: far off, a rectangle this small has its corners a few pixels from its sides' middles
    cam(e, pos=[R[0], R[1] - 200, 190], ang=[42, 90], back=0.0)
    e.settle(6)
    drag3(e, R, (R[0] + 32, R[1] - 16, 16))
    m = sk(e).get('made') or {}
    lo, hi = m.get('lo'), m.get('hi')
    check(lo and hi and sorted([hi[0] - lo[0], hi[1] - lo[1]]) == [32, 64], f'a rectangle 64 by 32: {m}')
    # its side 32 right of the middle, taken in its middle, pulled out to 64
    drag3(e, (R[0] + 32, R[1], 16), (R[0] + 64, R[1], 16))
    m2 = sk(e).get('made') or {}
    lo2, hi2 = m2.get('lo'), m2.get('hi')
    check(lo2 and hi2 and sorted([hi2[0] - lo2[0], hi2[1] - lo2[1]]) == [32, 96], f'its side dragged: 96 by 32, the other sides stay: {m} -> {m2}')
    print(e.shot('b0_side'))
    v = e.rect('view')
    q = [v[2] - 40, v[1] + 60] if v else px(e, (0, 200, 16))[0]
    e.inp({'move': q}, {'wait': 3}, {'click': 'right'}, frames=8)
    e.settle(4)
    check(not sk(e).get('placed'), 'a click of the right button takes the sketch away')
    drag3(e, R, (R[0] + 32, R[1] - 16, 16))
    check(sk(e).get('placed'), 'drawn again')
    e.key('Escape', frames=6)
    check(not sk(e).get('placed') and ui(e).get('tool') == 'ShapeCut', 'Esc takes it away, the tool stays in hand')
    drag3(e, R, (R[0] + 32, R[1] - 16, 16))
    press(e, 'shape:again', frames=6)
    check(not sk(e).get('placed'), '«Заново» takes it away')
    check(e.status()['undo'] == u0 + 1, 'nothing more was cut')

    # ---------------------------------------------------------------- «Проём» waits on the wall
    WCAM = dict(pos=[544, -720, 120], ang=[4, 90])
    press(e, 'cutkind:tool.cutout', frames=8)
    F.until(lambda: ui(e).get('tool') == 'Cutout', 4)
    print(e.shot('c_card'))
    check(ui(e).get('tool') == 'Cutout', f'«Рамкой» on the card takes the opening: {ui(e).get("tool")}')
    cam(e, **WCAM)
    e.settle(6)
    press(e, 'cut:shape:rect', frames=6)
    u1 = e.status()['undo']
    drag3(e, (480, -32, 64), (544, -32, 144))
    c = cu(e)
    check(c.get('placed') and not c.get('dragging') and e.status()['undo'] == u1, f'let go, the hole waits on the wall uncut: {c.get("placed")} {c.get("rect")}')
    r0 = c.get('rect')
    check(e.rect('cut:bar:go') is not None and e.rect('cut:bar:again') is not None, '«Вырезать» and «Заново» stand beside it')
    print(e.shot('c0_waiting'))
    drag3(e, (512, -32, 104), (544, -32, 104))
    r1 = cu(e).get('rect')
    check(r0 and r1 and abs(abs(r1[0][0] - r0[0][0]) - 32) < 0.5 and abs(r1[0][1] - r0[0][1]) < 0.5 and abs((r1[1][0] - r1[0][0]) - (r0[1][0] - r0[0][0])) < 0.5, f'dragged from inside it moves 32 along the wall, same size: {r0} -> {r1}')
    # its top, taken in the middle at z 144, up to 176
    drag3(e, (544, -32, 144), (544, -32, 176))
    r2 = cu(e).get('rect')
    check(r2 and abs((r2[1][1] - r2[0][1]) - 112) < 0.5 and abs(r2[0][1] - r1[0][1]) < 0.5, f'its top dragged up: 112 high, the bottom stays: {r1} -> {r2}')
    check(e.status()['undo'] == u1, 'still nothing cut')
    print(e.shot('c1_sized'))
    press(e, 'cut:done', frames=10)
    F.until(lambda: e.status()['undo'] == u1 + 1, 8)
    e.settle(8)
    check(ui(e).get('tool') == 'Select', f'«Готово» cuts it and leaves the tool: {ui(e).get("tool")}')
    wtexts = list(solids(e).values())
    check(any(G.inside(t, [400, 0, 40]) for t in wtexts) and all(G.fault(t) is None for t in wtexts), 'the wall is still there, closed convex pieces')
    # the hole: x 512..576, z 64..176 on the wall's face; through the wall at its middle, solid past its top
    check(not any(solid_at(wtexts, [544, y, 120]) for y in range(-30, 31, 6)), 'a line through the hole passes the wall')
    check(solid_at(wtexts, [544, 0, 184]) and solid_at(wtexts, [496, 0, 120]) and solid_at(wtexts, [592, 0, 120]), 'solid just past its top and sides: it is that big and there')
    check(not solid_at(wtexts, [520, 0, 168]), 'open up to the new top')
    print(e.shot('c2_cut'))

    # a waiting hole, then Esc
    e.call(cmd='tool', name='select')
    click3(e, (660, -32, 180))
    press(e, 'brush:shapecut', frames=8)
    press(e, 'cutkind:tool.cutout', frames=8)
    F.until(lambda: ui(e).get('tool') == 'Cutout', 4)
    cam(e, **WCAM)
    drag3(e, (624, -32, 64), (672, -32, 120))
    check(cu(e).get('placed'), 'another hole waits')
    e.key('Escape', frames=6)
    check(not cu(e).get('placed') and ui(e).get('tool') == 'Cutout' and e.status()['undo'] == u1 + 1, 'Esc takes it away uncut, the tool stays')
    e.key('Escape')
    e.key('Escape')

    # ---------------------------------------------------------------- saved, opened again, built
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in parts), f'the saved map has every floor piece: {len(parts)} in {len(saved)}')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    e.settle(6)
    again = sum(G.volume(text(e, i) or '') for i in parts)
    check(abs(again - (whole_floor - removed)) < 0.5, 'opened again: the same floor pieces')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
