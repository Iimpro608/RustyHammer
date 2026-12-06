"""«Проём / вырез»: the sketch stays until it is cut or cancelled, the ruler keeps its measurements, lines say
their length and angle. Real input through the control port; the results are asserted in the document.

- «Отверстие» on a wall: a hole put down survives a click on another block, a turn of the camera with the right
  button, flying with W, unrelated keys, the ruler taken and «Проём / вырез» taken back from the strip. Dragged
  from inside it moves, from its edge it grows; Enter cuts it: closed convex pieces, the volume taken out is the
  hole's, a ray through its middle passes the wall, one step of undo.
- «Своя форма» by points on a second wall: a point dragged, a point put on a line and taken away with Delete,
  the camera turned; «Вырезать» beside the sketch cuts that very outline. A crossing outline is refused in
  words and nothing is cut; Esc drops a sketch.
- The ruler: a level line says «ровно · ровно по оси», a line up to the wall's top says its slope; both stay
  after another tool is taken and are gone from the saved map; «Убрать» takes one, «Убрать замеры» the rest.
- A fence by points with a right-angle corner says «поворот 90°»; so does the side drawn of «Блок» by points;
  the line of «Резать» says its length and that it is level.
- «Оставить только это» takes on the very first click, made straight from the view with no hover before it.
- Saved and opened again the pieces are there; a draft build goes through with no leak.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> [WF_CUT_SCALE=1.25] python cut_sketch.py
"""
import json, math, os, re
import fixlib as F
import freegeo as G
from fixlib import check

SCALE = os.environ.get('WF_CUT_SCALE', '1.0')
FULL = os.environ.get('WF_CUT_MODE') == 'full'
TAG = 'cut_sketch' + ('' if SCALE == '1.0' else '_' + SCALE.replace('.', '')) + ('_full' if FULL else '')


# the view left of the card is narrower at the larger scales: the camera stands back so the same things fit
BACK = {'1.0': 0.0, '1.25': 0.6, '1.5': 1.0}.get(SCALE, 0.0)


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
    reveal(e, name)
    r = still(e, name) or e.wait_rect(name)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def reveal(e, name):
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

def cam(e, pos, ang, frac=0.4):
    """The camera at `pos` looking along `ang`, stood back at the larger scales and slid sideways so what it
    looks at is in the middle of the view the side panel leaves, not under the panel."""
    p, y = math.radians(ang[0]), math.radians(ang[1])
    fwd = [math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p)]
    right = [math.sin(y), -math.cos(y), 0.0]
    at = [pos[k] - fwd[k] * 800 * BACK for k in range(3)]
    e.call(cmd='camera', pos=at, ang=ang)
    view = e.rect('view')
    # the open tool column stands over the left of the view while a tool is in hand: aim right of it; in
    # «Полный» it runs down most of the view's height even at 1.0
    rs = (e.call(cmd='ui') or {}).get('rects') or {}
    col = [r for k, r in rs.items() if k.startswith('group:row:')]
    if not view or (BACK == 0.0 and not col):
        return
    edge = max(r[2] for r in col) + 8 if col else view[0] + 180
    view = [max(view[0], edge), view[1], view[2], view[3]]
    look = [pos[k] + fwd[k] * 700 for k in range(3)]
    a, b, c = e.call(cmd='house', op='screen', pts=[look, [look[k] + right[k] * 100 for k in range(3)], [look[0], look[1], look[2] + 100]])['px']
    if not a or not b or not c or abs(b[0] - a[0]) < 1 or abs(c[1] - a[1]) < 1:
        return
    slide = ((view[0] + view[2]) / 2 - a[0]) / ((b[0] - a[0]) / 100)
    # a little above the middle: the bars over the bottom of a short view stand high at these scales
    lift = (view[1] + (view[3] - view[1]) * frac - a[1]) / ((c[1] - a[1]) / 100)
    if BACK == 0.0:
        lift = 0.0
    e.call(cmd='camera', pos=[at[0] - right[0] * slide, at[1] - right[1] * slide, at[2] - lift], ang=ang)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8, button='left'):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': button}, frames=frames)
    e.settle(6)


def drag3(e, a, b, frames=14):
    a, b = px(e, a, b)
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=8)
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


def same(a, b):
    return a is not None and b is not None and len(a) == len(b) and all(abs(p[0] - q[0]) < 1e-6 and abs(p[1] - q[1]) < 1e-6 for p, q in zip(a, b))


def centre(o):
    return [sum(p[0] for p in o) / len(o), sum(p[1] for p in o) / len(o)]


def passes(texts, x, z):
    """Nothing solid along the wall's thickness at (x, z), every unit of it."""
    return not any(G.inside(t, [x, y, z]) for t in texts for y in range(-32, 33))


def said(a, b):
    """What the label of a line from a to b must read, worked out here on its own."""
    dx, dy, dz = b[0] - a[0], b[1] - a[1], b[2] - a[2]
    run, n = math.hypot(dx, dy), lambda x, k: f'{x:.{k}f}'.replace('.', ',')
    length = math.hypot(run, dz)
    deg = lambda x: f'{n(abs(x), 1)}°' if abs(x) < 9.95 and abs(abs(x) - round(abs(x))) >= 0.05 else f'{round(abs(x))}°'
    out = [f'{n(length / 52.4934, 2)} м ({round(length)} ед.)']
    second = []
    if run < 1:
        second.append('отвесно')
    else:
        s = math.degrees(math.atan2(dz, run))
        second.append('ровно' if abs(dz) < 0.5 else f'уклон {deg(s)} {"вверх" if s > 0 else "вниз"}')
        h = math.degrees(math.atan2(dy, dx)) % 90
        off = min(h, 90 - h)
        second.append('ровно по оси' if off < 0.05 else f'к оси {deg(off)}')
    return out[0] + '\n' + ' · '.join(second)


def unchanged(e, o0, what):
    s = sk(e)
    check(s.get('placed') and same(s.get('outline'), o0), f'{what}: the sketch is still there with the same points ({s.get("placed")}, {s.get("outline") == o0})')


# «Простой» as a fresh install has it is the main pass; WF_CUT_MODE=full runs the same in «Полный»
# the scale comes from WF_SCALE alone (the two multiply); the one-time offer of the game light is taken as read:
# it stands over the middle of a small view, where these checks aim
exe = F.setup({'ui_scale': 1.0, 'simple': not FULL, 'game_view_hint_seen': True, 'daylight_hint_seen': True})
e = F.Ed(exe, TAG, extra_env={'WF_SCALE': SCALE})
try:
    e.new_map('cut', size='small')
    W1 = e.call(cmd='brush', op='box', lo=[-128, -32, 0], hi=[128, 32, 192])['created']
    W2 = e.call(cmd='brush', op='box', lo=[256, -32, 0], hi=[512, 32, 192])['created']
    e.key('Escape')
    whole1, whole2 = G.volume(text(e, W1)), G.volume(text(e, W2))
    CAM = dict(pos=[192, -820, 220], ang=[6, 90])
    cam(e, **CAM)
    e.settle(8)
    # at the larger scales the offer to show the map's weather lies over the first wall
    if e.rect('daylight:offer_no') is not None:
        e.click('daylight:offer_no', frames=6)

    # ---------------------------------------------------------------- A: «Отверстие» that stays
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (72, -32, 136))
    check(picked(e) == [W1], f'a click picks the first wall: {picked(e)}')
    press(e, 'brush:hole', frames=8)
    drag3(e, (0, -32, 96), (32, -32, 96))
    s = sk(e)
    o0 = s.get('outline')
    check(s.get('placed') and s.get('size') == 64 and s.get('brush') == W1, f'a hole 64 across put down on the first wall: {s.get("placed")} {s.get("size")} {s.get("brush")}')
    check(e.rect('shape:bar:go') is not None and e.rect('shape:bar:cancel') is not None, '«Вырезать» and «Заново» stand beside it')
    check(ui(e).get('tool_row') == 'tool.hole', f'the row in hand is still tool.hole: {ui(e).get("tool_row")}')
    print(e.shot('a0_placed'))
    u0, t1 = e.status()['undo'], text(e, W1)

    click3(e, (384, -32, 96))
    unchanged(e, o0, 'a click on another block')
    check('Набросок ждёт' in (sk(e).get('last') or ''), f'and the pointer says what to do: {sk(e).get("last")}')
    # a free corner of the view: on a small one the sketch's own bar and the hints lie over the wall
    v = e.rect('view')
    q = [v[0] + 16, v[1] + 16] if v and SCALE != '1.0' else px(e, (0, -32, 150))[0]
    cam0 = json.dumps(e.status().get('camera'))
    e.inp({'move': q}, {'wait': 2}, {'press': 'right'}, {'drag': {'to': [q[0] + 120, q[1] + 30], 'frames': 12}}, {'wait': 2}, {'release': 'right'}, frames=6)
    check(json.dumps(e.status().get('camera')) != cam0, 'the right button did turn the camera')
    unchanged(e, o0, 'the camera turned with the right button')
    cam(e, **CAM)
    e.settle(6)
    cam0 = json.dumps(e.status().get('camera'))
    e.inp({'move': q}, {'press': 'right'}, {'key_down': 'W'}, {'sleep': 250}, {'key_up': 'W'}, {'release': 'right'}, frames=6)
    check(json.dumps(e.status().get('camera')) != cam0, 'W did fly the camera')
    unchanged(e, o0, 'flying with W')
    cam(e, **CAM)
    e.settle(6)
    for k in ('Shift', 'Control', 'F7'):
        e.key(k)
    unchanged(e, o0, 'unrelated keys')
    e.key('R', frames=8)
    check(ui(e).get('tool_row') == 'tool.measure', f'R takes the ruler: {ui(e).get("tool_row")}')
    if not e.rect('tool:Проём / вырез'):
        press(e, 'group:build', frames=6)
    # another tool of «Строить» first, so the tile itself has to bring the hole back
    press(e, 'tool:Стена', frames=8)
    check(ui(e).get('tool_row') == 'build.wall', f'«Стена» in hand: {ui(e).get("tool_row")}')
    check(e.rect('tool:Отверстие') == e.rect('tool:Проём / вырез'), 'the old tile name «Отверстие» marks the merged tile')
    press(e, 'tool:Проём / вырез', frames=8)
    check(ui(e).get('tool_row') == 'tool.hole', f'«Проём / вырез» brings back the way used last: {ui(e).get("tool_row")}')
    unchanged(e, o0, 'the ruler taken and the tool taken back')
    check(e.status()['undo'] == u0 and text(e, W1) == t1, 'nothing was cut by any of it')
    print(e.shot('a1_kept'))

    # move it from inside, grow it from its edge
    drag3(e, (0, -32, 96), (-32, -32, 96))
    s = sk(e)
    c0, c1 = centre(o0), centre(s.get('outline') or o0)
    check(abs(math.dist(c0, c1) - 32) < 0.6 and s.get('size') == 64, f'dragged from inside it moves 32 and keeps its size: {math.dist(c0, c1):.2f} {s.get("size")}')
    # its edge, 32 left of the new middle at x -32, pulled out to 48
    drag3(e, (-64, -32, 96), (-80, -32, 96))
    s = sk(e)
    check(s.get('size') == 96 and s.get('why') is None and (s.get('preview') or 0) > 0, f'dragged from its edge it grows to 96 and shows its pieces: {s.get("size")} {s.get("why")}')
    print(e.shot('a2_moved'))
    e.key('Enter', frames=10)
    e.settle(10)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) > 3 and all(texts) and all(G.fault(t) is None for t in texts), f'Enter cuts: the wall is closed convex pieces ({len(parts)})')
    removed = whole1 - sum(G.volume(t) for t in texts)
    check(64 * 2.8 * 48 * 48 < removed < 64 * 3.2 * 48 * 48, f'the volume taken out is a round hole 96 across through 64: {removed:.0f}')
    check(passes(texts, -32, 96) and not passes(texts, 80, 96), 'a line through its middle passes the wall, one beside it does not')
    check(e.status()['undo'] == u0 + 1, f'one step of undo: {u0} -> {e.status()["undo"]}')
    check(not sk(e).get('placed'), 'the sketch is gone once cut')
    print(e.shot('a3_cut'))

    # ---------------------------------------------------------------- A: «Своя форма» by points
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (460, -32, 170))
    check(picked(e) == [W2], f'a click picks the second wall: {picked(e)}')
    press(e, 'brush:shapecut', frames=8)
    press(e, 'shape:kind:points', frames=6)
    P = [(330, -32, 40), (440, -32, 40), (440, -32, 150), (330, -32, 150)]
    for p in P:
        click3(e, p, frames=6)
    click3(e, P[0], frames=8)
    s = sk(e)
    check(s.get('placed') and len(s.get('outline') or []) == 4, f'four corners and a click on the first close the outline: {s.get("placed")} {len(s.get("outline") or [])}')
    drag3(e, (440, -32, 150), (460, -32, 170))
    o = sk(e).get('outline') or []
    check(len(o) == 4 and any(abs(p[0] - 460) < 0.5 or abs(p[1] - 460) < 0.5 for p in o), f'a corner dragged to its new place: {o}')
    o4 = o
    drag3(e, (385, -32, 40), (385, -32, 24))
    o = sk(e).get('outline') or []
    check(len(o) == 5, f'a press on a line puts a fifth point there and drags it: {len(o)}')
    q = px(e, (385, -32, 24))[0]
    e.inp({'move': [q[0] + 3, q[1]]}, {'wait': 3}, {'move': q}, {'wait': 4}, frames=4)
    on_point = (sk(e).get('hot') or '').startswith('point:')
    check(on_point, f'the point is under the mouse: {sk(e).get("hot")}')
    # with no point under the mouse Delete would take the block itself, and the rest would test nothing
    if on_point:
        e.key('Delete', frames=6)
    o5 = sk(e).get('outline') or []
    check(same(o5, o4) and sk(e).get('brush') == W2 and text(e, W2) is not None, f'Delete takes that very point away, not the block: {o5} vs {o4}')
    e.inp({'move': q}, {'press': 'right'}, {'drag': {'to': [q[0] - 100, q[1] + 20], 'frames': 10}}, {'release': 'right'}, frames=6)
    unchanged(e, o5, 'own shape: the camera turned')
    cam(e, **CAM)
    e.settle(8)
    u1, t2 = e.status()['undo'], text(e, W2)
    print(e.shot('a4_points'))
    e.click('shape:bar:go', frames=10)
    e.settle(10)
    parts2 = picked(e)
    texts2 = [text(e, i) for i in parts2]
    check(len(parts2) > 1 and all(G.fault(t) is None for t in texts2), f'«Вырезать» beside the sketch cuts: closed convex pieces ({len(parts2)})')
    removed2 = whole2 - sum(G.volume(t) for t in texts2)
    area = abs(sum(o5[i][0] * o5[(i + 1) % 4][1] - o5[(i + 1) % 4][0] * o5[i][1] for i in range(4))) / 2
    check(abs(removed2 - area * 64) < 1.0, f'the volume taken out is the drawn outline through the wall: {removed2:.0f} vs {area * 64:.0f}')
    check(passes(texts2, 385, 95) and not passes(texts2, 300, 95), 'a line through the outline passes, one beside it does not')
    check(e.status()['undo'] == u1 + 1 and t2 != text(e, W2), 'one step of undo')
    print(e.shot('a5_points_cut'))

    # a crossing outline is refused in words; Esc drops a sketch
    e.key('Escape')
    cam(e, pos=[-200, -700, 150], ang=[5, 90])
    e.settle(8)
    W3 = e.call(cmd='brush', op='box', lo=[-512, -32, 0], hi=[-256, 32, 192])['created']
    e.key('Escape')
    e.call(cmd='tool', name='shapecut')
    e.settle(6)
    # the third wall in the middle of the view: the column of «Полный» stands over its left part
    cam(e, pos=[-384, -700, 150], ang=[5, 90])
    e.settle(6)
    press(e, 'shape:kind:points', frames=6)
    for p in [(-480, -32, 40), (-300, -32, 150), (-300, -32, 40), (-480, -32, 150)]:
        click3(e, p, frames=6)
    e.key('Enter', frames=8)
    s = sk(e)
    u2 = e.status()['undo']
    check(s.get('placed') and 'пересекаются' in (s.get('why') or ''), f'a crossing outline stays drawn and says why: {s.get("why")}')
    e.key('Enter', frames=8)
    check(e.status()['undo'] == u2 and 'Не вырезано' in (sk(e).get('last') or ''), f'Enter on it cuts nothing and says so: {sk(e).get("last")}')
    print(e.shot('a6_refused'))
    e.key('Escape', frames=6)
    check(not sk(e).get('placed') and not sk(e).get('outline') and e.status()['undo'] == u2, 'Esc drops the sketch, nothing cut')

    # ---------------------------------------------------------------- C, D: the ruler
    e.key('Escape')
    e.key('Escape')
    cam(e, pos=[0, -900, 500], ang=[30, 90], frac=0.68)
    e.settle(8)
    Z = 0
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    before = open(path, encoding='utf-8', errors='replace').read()
    e.key('R', frames=6)
    click3(e, (-200, -300, Z))
    click3(e, (56, -300, Z))
    m = ui(e).get('measures') or []
    check(len(m) == 1 and m[0]['text'] == said(m[0]['a'], m[0]['b']) and '\nровно' in m[0]['text'], f'a level line says so: {m and m[0]}')
    click3(e, (-100, -300, Z))
    click3(e, (-100, 0, 192))
    m = ui(e).get('measures') or []
    rise = m[1]['b'][2] - m[1]['a'][2] if len(m) == 2 else 0
    check(len(m) == 2 and rise > 100 and m[1]['text'] == said(m[1]['a'], m[1]['b']) and 'уклон' in m[1]['text'] and 'вверх' in m[1]['text'],
          f'a line up to the top of the wall says its slope: {m and m[-1]}')
    print(e.shot('c0_ruler'))
    e.call(cmd='tool', name='select')
    e.settle(6)
    m = ui(e).get('measures') or []
    check(len(m) == 2 and all(x.get('at') for x in m), f'both measurements stay on the map with «Выбор» in hand: {len(m)}')
    check(e.rect('measure:label:0') is not None and e.rect('measure:label:1') is not None, 'their labels are on screen')
    print(e.shot('c1_ruler_kept'))
    check(not e.status().get('unsaved'), 'measuring does not count as a change to the map')
    e.call(cmd='save')
    after = open(path, encoding='utf-8', errors='replace').read()
    strip = lambda t: re.sub(r'"(mapversion|timestamp)" "[^"]*"', '', t)
    check(strip(after) == strip(before), f'saved with two measurements the map is the same as before them ({len(before)} / {len(after)} bytes)')
    e.key('R', frames=6)
    press(e, 'measure:del:0', frames=6)
    check(len(ui(e).get('measures') or []) == 1, '«Убрать» takes one measurement')
    press(e, 'measure:clear', frames=6)
    check(len(ui(e).get('measures') or []) == 0, '«Убрать замеры» takes the rest')

    # ---------------------------------------------------------------- D: a right-angle turn
    e.key('Escape')
    e.key('Escape')
    # from above, the fence in the middle of the view: the light switch stands over its lower middle
    cam(e, pos=[0, -288, 700], ang=[89, 90])
    e.settle(6)
    e.call(cmd='shape', op='arm', what='fence')
    e.settle(6)
    # clear of the key panel in the lower left corner
    # on the 32 grid: a coarser snap from a camera further back keeps the corner square
    for p in [(-128, -416, Z), (128, -416, Z), (128, -160, Z)]:
        click3(e, p, frames=6)
    i = e.call(cmd='shape', op='info')
    tilts, pts = i.get('tilts') or [], i.get('pts') or []
    turn = None
    if len(pts) >= 3:
        h = [math.atan2(pts[k + 1][1] - pts[k][1], pts[k + 1][0] - pts[k][0]) for k in (0, 1)]
        turn = abs((math.degrees(h[1] - h[0]) + 180) % 360 - 180)
    check(turn is not None and abs(turn - 90) < 1.5, f'the corner clicked is a right angle: {turn}')
    check(len(tilts) >= 2 and f'поворот {round(turn or 0)}°' in tilts[1] and tilts[0].startswith('ровно'), f'a fence corner says its turn: {tilts}')
    lab = e.rect('shape:len:1')
    check(lab is not None, 'the second segment label is on screen')
    print(e.shot('d0_fence'))
    e.key('Escape')
    e.key('Escape')

    # «Резать»: the line to the pointer, level along the third wall
    cam(e, pos=[-200, -700, 150], ang=[5, 90])
    e.settle(8)
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (-400, -32, 170))
    e.call(cmd='tool', name='clip')
    e.settle(6)
    cam(e, pos=[-384, -700, 150], ang=[5, 90])
    e.settle(6)
    click3(e, (-480, -32, 96))
    q = px(e, (-304, -32, 96))[0]
    e.inp({'move': [q[0] + 4, q[1] + 3]}, {'wait': 3}, {'move': q}, {'wait': 6}, frames=6)
    cl = ui(e).get('cutline') or {}
    w = cl.get('words') or ''
    check(cl.get('stage') == 1 and '(176 ед.)' in w and 'ровно · ровно по оси' in w, f'«Резать»: the line says its length and that it is level: {w!r}')
    print(e.shot('d1_clip'))
    e.key('Escape')
    e.key('Escape')

    # «Блок» by points: the side being drawn
    cam(e, pos=[0, -900, 500], ang=[30, 90], frac=0.45)
    e.settle(8)
    e.call(cmd='tool', name='block')
    e.settle(6)
    cam(e, pos=[0, -900, 500], ang=[30, 90], frac=0.45)
    e.settle(6)
    press(e, 'block:shape:outline', frames=6)
    # clear of the offer in the lower right corner too
    click3(e, (-256, -352, Z))
    click3(e, (0, -352, Z))
    q = px(e, (0, -96, Z))[0]
    e.inp({'move': [q[0] + 4, q[1] + 3]}, {'wait': 3}, {'move': q}, {'wait': 6}, frames=6)
    ol = ui(e).get('outline') or {}
    side = ol.get('side') or ''
    pts = ol.get('points') or []
    check(len(pts) == 2 and 'поворот 90°' in side and 'ровно' in side, f'«Блок» by points: the side drawn says its right-angle turn: {side!r}')
    print(e.shot('d2_blockpts'))
    e.key('Escape')
    e.key('Escape')
    e.key('Escape')

    # ---------------------------------------------------------------- the first click on «Оставить только это»
    # straight from the viewport onto the button and pressed at once: it must take on that first click
    cam(e, pos=[-200, -700, 150], ang=[5, 90])
    e.settle(8)
    e.call(cmd='tool', name='shapecut')
    e.settle(6)
    cam(e, pos=[-384, -700, 150], ang=[5, 90])
    e.settle(6)
    press(e, 'shape:kind:points', frames=6)
    K = [(-464, -32, 40), (-304, -32, 40), (-304, -32, 152), (-464, -32, 152)]
    for p in K:
        click3(e, p, frames=6)
    click3(e, K[0], frames=8)
    s = sk(e)
    check(s.get('placed') and s.get('why') is None and s.get('brush') == W3, f'a fresh outline on the third wall: {s.get("placed")} {s.get("why")}')
    whole3, u3 = G.volume(text(e, W3)), e.status()['undo']
    # in sight first, then straight from the view onto it
    reveal(e, 'shape:do:keep')
    q = px(e, K[0])[0]
    e.inp({'move': q}, {'wait': 4}, frames=4)
    kr = e.wait_rect('shape:do:keep')
    e.inp({'move': [(kr[0] + kr[2]) / 2, (kr[1] + kr[3]) / 2]}, {'click': 'left'}, frames=10)
    F.until(lambda: e.status()['undo'] == u3 + 1, 5)
    kept = picked(e)
    ktexts = [text(e, i) for i in kept]
    check(e.status()['undo'] == u3 + 1 and ktexts and all(ktexts), f'the first click on «Оставить только это» cuts: undo {u3} -> {e.status()["undo"]}')
    kvol = sum(G.volume(t) for t in ktexts if t)
    check(abs(kvol - 160 * 112 * 64) < 1.0, f'and only the shape is left of the block: {kvol:.0f} vs {160 * 112 * 64} (whole {whole3:.0f})')
    print(e.shot('e0_keep'))
    e.key('Escape')
    e.key('Escape')

    # ---------------------------------------------------------------- saved, opened again, built
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in parts + parts2), f'the saved map has every piece: {len(parts) + len(parts2)} in {len(saved)}')
    # one measurement left on the map when it is opened again
    cam(e, pos=[0, -900, 500], ang=[30, 90], frac=0.68)
    e.settle(8)
    e.key('R', frames=6)
    click3(e, (-200, -300, Z))
    click3(e, (56, -300, Z))
    check(len(ui(e).get('measures') or []) == 1, 'a measurement on the map before opening it again')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    e.settle(6)
    check(ui(e).get('measures') == [], f'opening a map drops the measurements: {ui(e).get("measures")}')
    again = sum(G.volume(text(e, i) or '') for i in parts + parts2)
    check(abs(again - (whole1 - removed + whole2 - removed2)) < 0.5, 'opened again: the same pieces')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
