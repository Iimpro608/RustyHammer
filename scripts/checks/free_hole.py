"""«Отверстие», through real input.

- A wall picked by a click; «Отверстие…» on its card; a press in the middle of its front face and a drag out
  put down a round hole; the card picks «На глубину» (16 units) and «Вырезать отверстие» cuts it: the wall is
  rebuilt as closed convex pieces whose volumes add up to the wall less the hole, the hole is empty to its
  depth and full behind it, one step of undo.
- A second wall: «Квадрат», «Насквозь»: the square is empty from front to back.
- Saved and opened again the pieces are there; a draft build goes through the compilers with no leak and no
  broken block. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> [WF_CUT_SCALE=1.25] [WF_CUT_MODE=full] python free_hole.py
"""
import math, os
import fixlib as F
import freegeo as G
from fixlib import check

SCALE = os.environ.get('WF_CUT_SCALE', '1.0')
FULL = os.environ.get('WF_CUT_MODE') == 'full'
TAG = 'free_hole' + ('' if SCALE == '1.0' else '_' + SCALE.replace('.', '')) + ('_full' if FULL else '')
# the view left of the card is narrower at the larger scales: the camera stands back so the same things fit
BACK = {'1.0': 0.0, '1.25': 0.6, '1.5': 1.0}.get(SCALE, 0.0)


def cam(e, pos, ang):
    """The camera at `pos` looking along `ang`, stood back at the larger scales and slid sideways so what it
    looks at is in the middle of the view the side panel leaves, not under the panel."""
    p, y = math.radians(ang[0]), math.radians(ang[1])
    fwd = [math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p)]
    right = [math.sin(y), -math.cos(y), 0.0]
    at = [pos[k] - fwd[k] * 800 * BACK for k in range(3)]
    e.call(cmd='camera', pos=at, ang=ang)
    view = e.rect('view')
    if not view or BACK == 0.0:
        return
    # the open tool column stands over the left of the view while a tool is in hand: aim right of it
    rs = (e.call(cmd='ui') or {}).get('rects') or {}
    col = [r for k, r in rs.items() if k.startswith('group:row:')]
    edge = max(r[2] for r in col) + 8 if col else view[0] + 180
    view = [max(view[0], edge), view[1], view[2], view[3]]
    look = [pos[k] + fwd[k] * 700 for k in range(3)]
    a, b, c = e.call(cmd='house', op='screen', pts=[look, [look[k] + right[k] * 100 for k in range(3)], [look[0], look[1], look[2] + 100]])['px']
    if not a or not b or not c or abs(b[0] - a[0]) < 1 or abs(c[1] - a[1]) < 1:
        return
    slide = ((view[0] + view[2]) / 2 - a[0]) / ((b[0] - a[0]) / 100)
    # a little above the middle: the bars over the bottom of a short view stand high at these scales
    lift = (view[1] + (view[3] - view[1]) * 0.4 - a[1]) / ((c[1] - a[1]) / 100)
    e.call(cmd='camera', pos=[at[0] - right[0] * slide, at[1] - right[1] * slide, at[2] - lift], ang=ang)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def still(e, name):
    """The rect of 
ame once it stops moving: a panel scrolled by the wheel glides on for a few frames, and a
    click at a rect read while it glides lands on the button that slid under it."""
    r = e.rect(name)
    for _ in range(20):
        e.settle(2)
        r2 = e.rect(name)
        if r2 == r:
            return r2
        r = r2
    return r

def press(e, name, frames=8):
    """A button of the tool's options or of the card, scrolled into sight with the wheel first, as a hand would:
    at the larger scales they run below the window, and on a short window the options scroll by themselves
    above the selection's card. Rects and input are in interface points."""
    strip = name.startswith(('tool:', 'group:'))
    opts = name.startswith(('hole:', 'shape:', 'measure:', 'block:'))
    for _ in range(14):
        try:
            r = e.wait_rect(name, 4)
        except RuntimeError:
            r = None
        view = e.rect('view') or [0, 40, 1000, 600]
        bottom = view[3] - 4
        for box in ('card:view', 'block:panel') if opts else ():
            b = e.rect(box)
            if not b:
                continue
            # the options stand above the selection's card: what reaches under its top is hidden
            if box == 'card:view':
                bottom = min(bottom, b[1])
            if box == 'block:panel' and name.startswith('block:'):
                bottom = min(bottom, b[3])
        if r and r[1] >= view[1] and r[3] <= bottom:
            break
        down = not r or r[3] > bottom
        x = (r[0] + r[2]) / 2 if r else (view[0] / 2 if strip else view[2] + 40)
        y = bottom - 30 if opts else (view[1] + view[3]) / 2
        e.inp({'move': [x, y]}, {'wait': 2}, {'wheel': -1 if down else 1}, {'wait': 4}, frames=4)
    r = still(e, name) or e.wait_rect(name)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def shape_ui(e):
    return e.call(cmd='ui').get('shape') or {}


def in_poly(p, poly):
    inside = False
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        if (a[1] > p[1]) != (b[1] > p[1]) and p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]):
            inside = not inside
    return inside


def solid_at(texts, p):
    return any(G.inside(t, p) for t in texts)


def hole_in(e, wall, centre, reach):
    """Pick the wall by a click, «Отверстие…», then press at `centre` on its front and drag `reach` along x."""
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (centre[0] + 72, centre[1], centre[2] + 40))
    check(picked(e) == [wall], f'a click picks the wall: {picked(e)}')
    press(e, 'brush:hole', frames=8)
    s = shape_ui(e)
    check(s.get('hole') is True, f'«Отверстие…» opens the hole tool: {s}')
    a, b = px(e, centre, (centre[0] + reach, centre[1], centre[2]))
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    e.settle(6)
    return b


# «Простой» as a fresh install has it is the main pass; WF_CUT_MODE=full runs the same in «Полный»
# the scale comes from WF_SCALE alone (the two multiply); the one-time offer of the game light is taken as read:
# it stands over the middle of a small view, where these checks aim
exe = F.setup({'ui_scale': 1.0, 'simple': not FULL, 'game_view_hint_seen': True, 'daylight_hint_seen': True})
e = F.Ed(exe, TAG, extra_env={'WF_SCALE': SCALE})
try:
    e.new_map('hole', size='small')
    W1 = e.call(cmd='brush', op='box', lo=[-128, -32, 0], hi=[128, 32, 192])['created']
    W2 = e.call(cmd='brush', op='box', lo=[256, -32, 0], hi=[512, 32, 192])['created']
    e.key('Escape')
    whole1, whole2 = G.volume(text(e, W1)), G.volume(text(e, W2))
    e.settle(6)
    if e.rect('daylight:offer_no') is not None:
        e.click('daylight:offer_no', frames=6)
    cam(e, [192, -820, 220], [6, 90])
    e.settle(8)

    # 0. a hole put down and Esc: nothing cut; the «Отверстие» tile is the one lit
    text_w1, text_w2 = text(e, W1), text(e, W2)
    u0 = e.status()['undo']
    hole_in(e, W1, (0, -32, 96), 32)
    e.inp({'release': 'left'}, frames=8)
    e.settle(6)
    ui = e.call(cmd='ui')
    check((ui.get('shape') or {}).get('preview', 0) > 0, f'a hole put down shows its pieces: {(ui.get("shape") or {}).get("preview")}')
    check(ui.get('tool_row') == 'tool.hole', f'the tile lit is «Отверстие»: {ui.get("tool_row")}')
    check((ui.get('keys_now') or {}).get('state') == 'hole', f'the key panel speaks of the hole: {ui.get("keys_now")}')
    # «Своя форма» on the row of ways: the hole put down is set aside, not shown under the other way, and
    # comes back as it was when «Отверстие» is taken again (the block's own buttons are below the cut's
    # settings by then, past the bottom of the panel)
    hole_outline = shape_ui(e).get('outline')
    press(e, 'cutkind:tool.shapecut', frames=8)
    F.until(lambda: e.call(cmd='ui').get('tool_row') == 'tool.shapecut', 5)
    ui = e.call(cmd='ui')
    s = ui.get('shape') or {}
    check(ui.get('tool_row') == 'tool.shapecut' and s.get('hole') is False and s.get('preview', 0) == 0 and s.get('outline') is None and s.get('brush') is None,
          f'«Вырезать форму» starts clean: {ui.get("tool_row")} {s}')
    a, b = px(e, (0, -32, 96), (32, -32, 96))
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=8)
    F.until(lambda: (shape_ui(e).get('preview') or 0) > 0, 5)
    check((shape_ui(e).get('preview') or 0) > 0, f'a shape put down in «Вырезать форму»: {shape_ui(e).get("preview")}')
    press(e, 'cutkind:tool.hole', frames=8)
    F.until(lambda: e.call(cmd='ui').get('tool_row') == 'tool.hole', 5)
    s = shape_ui(e)
    check(s.get('hole') is True and s.get('outline') == hole_outline and s.get('placed') and (s.get('preview') or 0) > 0,
          f'back in «Отверстие» its own hole is there as it was left: {s.get("outline") == hole_outline} {s.get("placed")} {s.get("preview")}')
    press(e, 'cutkind:tool.shapecut', frames=8)
    F.until(lambda: e.call(cmd='ui').get('tool_row') == 'tool.shapecut', 5)
    s = shape_ui(e)
    check(s.get('hole') is False and s.get('placed') and (s.get('preview') or 0) > 0, f'and «Вырезать форму» keeps its own shape too: {s.get("placed")} {s.get("preview")}')
    e.key('Escape', frames=6)
    check(not shape_ui(e).get('outline'), 'Esc drops the shape')
    press(e, 'cutkind:tool.hole', frames=8)
    F.until(lambda: e.call(cmd='ui').get('tool_row') == 'tool.hole', 5)
    check(shape_ui(e).get('outline') == hole_outline, 'and only the shape: the hole is still there')
    check(e.status()['undo'] == u0 and text(e, W1) == text_w1, 'switching cut nothing')
    hole_in(e, W1, (0, -32, 96), 32)
    e.inp({'release': 'left'}, frames=8)
    e.settle(6)
    check((shape_ui(e).get('preview') or 0) > 0, 'a hole put down again for Esc')
    e.key('Escape', frames=6)
    e.settle(4)
    s = shape_ui(e)
    check(s.get('preview', 0) == 0 and e.status()['undo'] == u0 and text(e, W1) == text_w1, f'Esc drops the hole, nothing cut: {s.get("preview")} undo {e.status()["undo"]}')

    # 1. a round hole 16 deep
    b = hole_in(e, W1, (0, -32, 96), 32)
    print(e.shot('1_drag'))
    e.inp({'release': 'left'}, frames=8)
    e.settle(8)
    s = shape_ui(e)
    check(s.get('size') == 64, f'the drag puts down a hole 64 across: {s.get("size")}')
    press(e, 'hole:deep', frames=8)
    e.settle(6)
    s = shape_ui(e)
    check(s.get('depth') == 16 and s.get('preview', 0) > 0, f'«На глубину» takes 16 units and shows the pieces: {s}')
    print(e.shot('1_preview'))
    outline = s.get('outline') or []
    u0 = e.status()['undo']
    press(e, 'hole:go', frames=10)
    e.settle(10)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) > 3 and all(texts), f'the wall is rebuilt as pieces: {len(parts)}')
    for t in texts:
        f = G.fault(t)
        check(f is None, f'round: every piece is a closed convex block: {f}')
    got = sum(G.volume(t) for t in texts)
    # the circle the editor drew is inside the true one; the volume removed lies between it and the square
    removed = whole1 - got
    check(16 * 2.8 * 32 * 32 < removed < 16 * 3.2 * 32 * 32, f'the volumes add up to the wall less a round hole 16 deep: {removed:.1f}')
    check(not solid_at(texts, [0, -24, 96]) and not solid_at(texts, [20, -20, 100]), 'the hole is empty to its depth')
    check(solid_at(texts, [0, -8, 96]) and solid_at(texts, [0, 20, 96]), 'and full behind it')
    check(solid_at(texts, [60, -24, 96]), 'and the wall round it is still there')
    check(e.status()['undo'] == u0 + 1, f'one step of undo: {u0} -> {e.status()["undo"]}')
    check(text(e, W2) == text_w2, 'the wall beside it is untouched')
    # faces toward the front: on the wall's face (y -32) all drawn; at the depth (y -16) drawn only inside the
    # hole (its bottom), covered (nodraw) where the front slab lies on the back one
    front_faces = []
    for t in texts:
        pts, ss, on = G.corners(t)
        for s, face in zip(ss, on):
            if s['n'][1] < -0.999:
                y = -s['w']
                mid = [sum(p[k] for p in face) / len(face) for k in range(3)]
                front_faces.append((round(y, 3), s['material'], in_poly([mid[0], mid[2]], outline)))
    on_wall = [f for f in front_faces if f[0] == -32]
    at_depth = [f for f in front_faces if f[0] == -16]
    check(on_wall and all(f[1] != 'TOOLS/TOOLSNODRAW' for f in on_wall), f'the wall face round the hole is drawn: {len(on_wall)} faces')
    bottom = [f for f in at_depth if f[2]]
    ring = [f for f in at_depth if not f[2]]
    check(bottom and all(f[1] != 'TOOLS/TOOLSNODRAW' for f in bottom), f'the bottom of the hole is drawn: {bottom}')
    check(ring and all(f[1] == 'TOOLS/TOOLSNODRAW' for f in ring), f'the faces between the slabs are covered: {len(ring)}, {set(f[1] for f in ring)}')
    check(len(front_faces) == len(on_wall) + len(at_depth), f'no face toward the front anywhere else: {[f for f in front_faces if f[0] not in (-32, -16)]}')
    e.key('Escape')
    e.key('Escape')
    cam(e, [40, -300, 150], [10, 90])
    e.settle(8)
    print(e.shot('1_cut'))
    cam(e, [192, -820, 220], [6, 90])
    e.settle(8)

    # 2. a square right through
    hole_in(e, W2, (384, -32, 96), 48)
    e.inp({'release': 'left'}, frames=8)
    e.settle(8)
    press(e, 'hole:kind:rect', frames=8)
    press(e, 'hole:through', frames=8)
    e.settle(6)
    s = shape_ui(e)
    check(s.get('depth') == 0 and s.get('kind') == 'rect', f'a square, right through: {s.get("kind")} {s.get("depth")}')
    print(e.shot('2_preview'))
    press(e, 'hole:go', frames=10)
    e.settle(10)
    parts2 = picked(e)
    texts2 = [text(e, i) for i in parts2]
    for t in texts2:
        f = G.fault(t)
        check(f is None, f'square: every piece is a closed convex block: {f}')
    got2 = sum(G.volume(t) for t in texts2)
    check(abs((whole2 - got2) - 96 * 96 * 64) < 1.0, f'the volumes add up to the wall less a 96 square through it: {whole2 - got2}')
    check(not any(solid_at(texts2, [384 + dx, y, 96 + dz]) for dx in (-36, 0, 36) for dz in (-36, 0, 36) for y in (-30, 0, 30)), 'the square is empty from front to back')
    check(solid_at(texts2, [384 + 56, 0, 96]), 'the wall round it is still there')
    e.key('Escape')
    e.key('Escape')
    cam(e, [384, -300, 150], [10, 90])
    e.settle(8)
    print(e.shot('2_cut'))

    # 3. saved, opened again, built
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in parts + parts2), f'the saved map has every piece: {len(parts) + len(parts2)} in {len(saved)}')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    again = sum(G.volume(text(e, i) or '') for i in parts + parts2)
    check(abs(again - (got + got2)) < 0.5, 'opened again: the same pieces')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
