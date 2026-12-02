"""«Блок» → «По точкам», through real input. Every step waits on the editor's state (the input consumed, the
corner counted, the block changed), not on a count of frames.

- Two corners clicked and Esc: nothing made, the corners gone.
- An L clicked corner by corner on the ground (one wrong corner taken back with Backspace), the ghost
  follows the pointer, a click on the first corner closes it: the L stands as closed convex pieces whose
  volumes add up to the L's area times the card's height, from the ground up, one step of undo; a click on
  one piece picks them all; Ctrl+Z takes the whole L away, Ctrl+Y brings it back.
- On the card it is one block: «Блок по контуру» with its size, height and material, no «Слить в один» or
  «Вычесть», no piece drawn red; «Высота» typed in metres makes every piece that tall in one step.
- «Править углы»: a corner dragged moves; a side pressed grabs a new corner, let go without moving it
  changes nothing and makes no step, dragged out it is a corner of the block; Delete takes it away, a drag
  that would cross the sides shows red with the reason and is refused; each change one step; the painted
  front keeps its paint through the rebuild; Esc ends the editing.
- A second block: the button held on its first corner and Alt with the mouse up sets its height with the
  line and the words by the pointer; Esc puts the height back and makes nothing; done again, the block
  stands that tall.
- On a wall: the pointer on an upright wall takes its face; seven corners clicked on it lie on the wall on
  the grid; held on the first corner with Alt the mouse sets the thickness (the line runs out of the wall);
  the arrow sign stands out of the wall by that much, every corner whole, one step; its card is one block
  with the wall's normal and says thickness; its corners edited in the wall; «Толщина» typed rebuilds it;
  turned and mirrored it keeps the plane. On the slope of a wedge a buttress clicked the same way stands
  on the slope, closed convex pieces. Both read back byte for byte after the file and keep their corners.
- The L stays one thing: dragged by the arrow or turned on the card, all pieces move together in one step
  and its corners go along; «Зеркально по высоте» keeps its corners and their editing; Ctrl+D copies it as one thing with its own corners, Del takes the copy away
  whole; «Отрезать по линии» across one piece cuts that piece only, the parts stay with the L and the card
  says its corners are no longer edited; «Отверстие» through one piece the same.
- Saved and opened again the pieces are there, the second block still has its corners and takes a new
  height; a draft build goes through the compilers with no leak and no broken block. One of its pieces
  deleted, the rest is an ordinary build with the outline dropped; Ctrl+Z brings both back. Frames are kept
  for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_outline.py
"""
import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def send(e, *steps):
    """Real input, waited for until the editor has taken all of it."""
    e.call(cmd='input', steps=list(steps))
    F.until(lambda: not e.status()['input_pending'], 10, 0.02)


def until(f, secs=5.0):
    return F.until(f, secs, 0.05)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def owner(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r.get('owner') if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def oui(e):
    return e.call(cmd='ui').get('outline') or {}


def corners(e):
    return len(oui(e).get('points') or [])


def undo_n(e):
    return e.status()['undo']


def hover(e, p, want=None):
    """The pointer onto the ground point `p`; with `want`, waited for until the editor says so."""
    q = px(e, p)[0]
    send(e, {'move': [q[0] + 6, q[1] + 4]})
    send(e, {'move': q})
    if want:
        until(want)
    return q


def corner(e, p):
    """A click on the ground at `p` that puts a corner, waited for by the corner count."""
    n = corners(e)
    hover(e, p, lambda: (oui(e).get('pointer') or [None])[:2] == [float(p[0]), float(p[1])] or oui(e).get('closing'))
    send(e, {'click': 'left'})
    until(lambda: corners(e) != n)


def pick(e, p):
    """A click with «Выбор» on the block at `p`, waited for until something is picked."""
    q = px(e, p)[0]
    send(e, {'move': [q[0] + 6, q[1] + 4]})
    send(e, {'move': q})
    send(e, {'click': 'left'})
    until(lambda: picked(e))
    return picked(e)


def keys(e, *ks, ctrl=False):
    steps = [{'key_down': 'Control'}] if ctrl else []
    steps += [{'key': k} for k in ks]
    if ctrl:
        steps.append({'key_up': 'Control'})
    send(e, *steps)


def block_of(e, ids):
    """Every piece that shares the owner of `ids`, among those known."""
    o = {owner(e, i) for i in ids if text(e, i)}
    return o


def whole(e, p, known, name):
    """A click on one piece picks every piece of its owner, and only those."""
    e.call(cmd='tool', name='select')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    keys(e, 'Escape')
    got = pick(e, p)
    o = {owner(e, i) for i in got}
    same = sorted(i for i in known if text(e, i) and owner(e, i) in o)
    check(len(o) == 1 and sorted(got) == same and len(got) >= 2, f'{name}: a click picks the whole block: {sorted(got)} of {same}')
    return got


def proper(name, texts):
    for t in texts:
        f = G.fault(t)
        check(f is None, f'{name}: every piece is a closed convex block: {f}')


def card(e):
    return e.call(cmd='ui').get('brush_card') or {}


def card_outline(e):
    return card(e).get('outline') or {}


def edit_ui(e):
    return oui(e).get('edit') or {}


def type_into(e, mark, value):
    e.click(mark, frames=2)
    send(e, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'})


def area(poly):
    return abs(sum(poly[i][0] * poly[(i + 1) % len(poly)][1] - poly[(i + 1) % len(poly)][0] * poly[i][1] for i in range(len(poly)))) / 2


def pts2(ps):
    return [[float(p[0]), float(p[1])] for p in ps]


def tops(texts):
    return sorted({round(G.bounds(t)[0][2]) for t in texts}), sorted({round(G.bounds(t)[1][2]) for t in texts})


def front_mats(texts, y):
    """Materials of the sides facing -y that lie at `y`."""
    return [s['material'] for t in texts for s in G.sides(t) if s['n'][1] < -0.99 and abs(s['w'] + y) < 0.5]


M = 52.4934
PAINT = 'DEV/DEV_MEASUREGENERIC01B'
SLOPE_CAM = dict(pos=[480, -250, 210], ang=[12, 90])


L = [(-256, -256, 0), (128, -256, 0), (128, -128, 0), (-128, -128, 0), (-128, 128, 0), (-256, 128, 0)]
AREA = 384 * 128 + 128 * 256

exe = F.setup()
e = F.Ed(exe, 'free_outline')
try:
    e.new_map('outline', size='small')
    e.call(cmd='camera', pos=[-60, -1000, 900], ang=[42, 90])
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    e.click('block:shape:outline', frames=2)
    until(lambda: e.call(cmd='ui').get('outline') is not None)
    ui = e.call(cmd='ui')
    check(ui.get('outline') is not None, f'«По точкам» takes the outline: {ui.get("outline")}')
    check((ui.get('keys_now') or {}).get('state') == 'block_points', f'the key panel speaks of corners: {(ui.get("keys_now") or {}).get("rows")}')
    height = oui(e).get('height')
    u0 = undo_n(e)

    # 0. two corners and Esc
    corner(e, L[0])
    corner(e, L[1])
    check(corners(e) == 2, f'two corners put: {oui(e).get("points")}')
    keys(e, 'Escape')
    until(lambda: corners(e) == 0)
    check(corners(e) == 0 and undo_n(e) == u0, f'Esc drops them, nothing made: {oui(e).get("points")}')

    # 1. the L
    for p in L[:4]:
        corner(e, p)
    corner(e, (0, 0, 0))
    check(corners(e) == 5, f'a wrong corner too: {corners(e)}')
    keys(e, 'Backspace')
    until(lambda: corners(e) == 4)
    check(corners(e) == 4, f'Backspace takes it back: {corners(e)}')
    corner(e, L[4])
    hover(e, L[5], lambda: (oui(e).get('pointer') or [None])[:2] == [float(L[5][0]), float(L[5][1])])
    o = oui(e)
    check(o.get('pointer') is not None and [round(x) for x in o['pointer'][:2]] == list(L[5][:2]), f'the ghost corner follows the pointer: {o.get("pointer")}')
    print(e.shot('1_ghost'))
    corner(e, L[5])
    hover(e, L[0], lambda: oui(e).get('closing') is True)
    check(oui(e).get('closing') is True, f'over the first corner it offers to close: {oui(e)}')
    print(e.shot('1_close'))
    send(e, {'click': 'left'})
    until(lambda: undo_n(e) == u0 + 1 and len(picked(e)) >= 2)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) >= 2 and all(texts), f'the L stands as pieces: {parts}')
    proper('L', texts)
    vol = sum(G.volume(t) for t in texts)
    check(abs(vol - AREA * height) < 1.0, f'the volumes add up to the L times the height: {vol} vs {AREA * height}')
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    check([round(x) for x in lo] == [-256, -256, 0] and [round(x) for x in hi] == [128, 128, round(height)], f'from the ground up, corner to corner: {lo} {hi}')
    check(not any(G.inside(t, [0, 0, 64]) for t in texts), 'the inner corner of the L stays empty')
    check(undo_n(e) == u0 + 1, f'one step of undo: {u0} -> {undo_n(e)}')
    check(corners(e) == 0, 'the tool is ready for the next outline')
    known = list(parts)
    whole(e, (-200, 0, height), known, 'made')
    e.call(cmd='camera', pos=[-60, -800, 500], ang=[30, 90])
    until(lambda: True, 0.3)
    print(e.shot('1_done'))
    u1 = undo_n(e)
    keys(e, 'z', ctrl=True)
    until(lambda: all(text(e, i) is None for i in parts))
    check(all(text(e, i) is None for i in parts) and undo_n(e) == u1 - 1, 'one Ctrl+Z takes the whole L away')
    keys(e, 'y', ctrl=True)
    until(lambda: all(text(e, i) for i in parts))
    check(all(text(e, i) for i in parts), 'Ctrl+Y brings it back')

    # 1b. on the card it is one block
    whole(e, (-200, 0, height), known, 'the card')
    until(lambda: card(e).get('title') == 'Блок по контуру')
    bc = card(e)
    check(bc.get('title') == 'Блок по контуру', f'the card calls it one block: {bc.get("title")}')
    check(card_outline(e).get('editable') is True and card_outline(e).get('points') == pts2(L), f'the card knows its corners: {card_outline(e)}')
    check(all(e.rect(k) is None for k in ('brush:merge', 'brush:subtract', 'brush:cutter_swap', 'brush:cutter_note')), 'no «Слить в один», «Вычесть» or red piece on it')
    check(e.call(cmd='brush', op='info').get('cutter') is None, 'no piece is drawn red to be cut out')
    check(all(e.rect(k) for k in ('brush:outline_edit', 'brush:height', 'brush:turn', 'brush:above', 'brush:place_x', 'brush:place_y')), 'it offers «Править углы», height, turn and place')
    print(e.shot('1b_card'))
    n0 = undo_n(e)
    type_into(e, 'brush:height', 3)
    H3 = round(3 * M)
    until(lambda: undo_n(e) == n0 + 1)
    texts = [text(e, i) for i in picked(e)]
    check(tops(texts) == ([0], [H3]) and abs(sum(G.volume(t) for t in texts) - AREA * H3) < 1.0, f'«Высота» 3 m: every piece from 0 to {H3}: {tops(texts)}')
    check(undo_n(e) == n0 + 1 and card_outline(e).get('z') == [0.0, float(H3)], f'one step, and the card knows it: {card_outline(e).get("z")}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    whole(e, (-200, 0, height), known, 'after the undo')
    texts = [text(e, i) for i in picked(e)]
    check(tops(texts) == ([0], [round(height)]) and card_outline(e).get('z') == [0.0, float(height)], f'Ctrl+Z: the old height on every piece: {tops(texts)}')

    # 1c. the corners edited after closing; the front painted first, to see it kept through the rebuild
    for i in picked(e):
        for k, s in enumerate(G.sides(text(e, i))):
            if s['n'][1] < -0.99 and abs(s['w'] - 256) < 0.5:
                e.call(cmd='face', op='select', brush=i, side=k, add=True)
    e.call(cmd='face', op='material', material=PAINT)
    e.call(cmd='face', op='clear')
    check(set(front_mats([text(e, i) for i in picked(e)], -256)) == {PAINT}, 'the front of the L painted')
    e.click('brush:outline_edit', frames=2)
    until(lambda: len(edit_ui(e).get('points') or []) == 6)
    ui = e.call(cmd='ui')
    check(edit_ui(e).get('points') == pts2(L) and (ui.get('keys_now') or {}).get('state') == 'outline_edit', f'«Править углы» brings the corners back: {edit_ui(e)} {(ui.get("keys_now") or {}).get("state")}')
    print(e.shot('1c_handles'))
    n0 = undo_n(e)
    hover(e, (128, -128, height), lambda: edit_ui(e).get('hover') == 2)
    check(edit_ui(e).get('hover') == 2, f'the pointer takes the corner: {edit_ui(e).get("hover")}')
    b = px(e, (192, -128, height))[0]
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3})
    until(lambda: [192.0, -128.0] in (edit_ui(e).get('points') or []))
    print(e.shot('1c_drag'))
    send(e, {'release': 'left'})
    until(lambda: undo_n(e) == n0 + 1)
    P2 = [(-256, -256), (128, -256), (192, -128), (-128, -128), (-128, 128), (-256, 128)]
    until(lambda: edit_ui(e).get('points') == pts2(P2))
    texts = [text(e, i) for i in picked(e)]
    proper('corner moved', texts)
    check(edit_ui(e).get('points') == pts2(P2) and abs(sum(G.volume(t) for t in texts) - area(P2) * height) < 1.0, f'a corner dragged: the block follows, {sum(G.volume(t) for t in texts):.0f} vs {area(P2) * height:.0f}')
    check(undo_n(e) == n0 + 1, 'one step')
    fm = front_mats(texts, -256)
    check(fm and set(fm) == {PAINT}, f'the painted front keeps its paint: {fm}')
    slant = [s['material'] for t in texts for s in G.sides(t) if s['n'][0] > 0.5 and s['n'][1] < -0.2]
    check(slant and PAINT not in slant, f'the new slanted side is in the block material: {slant}')
    # a side pressed grabs a new corner under the mouse; let go where it was, nothing changes
    rows = str((e.call(cmd='ui').get('keys_now') or {}).get('rows'))
    check('за сторону' in rows and 'новый угол' in rows, f'the key panel says a side is dragged for a new corner: {rows}')
    n0 = undo_n(e)
    hover(e, (-64, -256, height), lambda: edit_ui(e).get('side') == 0)
    check(edit_ui(e).get('side') == 0, f'the pointer is on the front side: {edit_ui(e)}')
    send(e, {'press': 'left'})
    until(lambda: len(edit_ui(e).get('points') or []) == 7 and edit_ui(e).get('drag') is not None)
    check(len(edit_ui(e).get('points') or []) == 7 and edit_ui(e).get('drag') is not None, f'pressed on a side: a new corner, held: {edit_ui(e)}')
    send(e, {'wait': 3}, {'release': 'left'})
    until(lambda: edit_ui(e).get('drag') is None and edit_ui(e).get('points') == pts2(P2))
    F.until(lambda: undo_n(e) != n0, 1.0, 0.05)
    check(edit_ui(e).get('points') == pts2(P2) and card_outline(e).get('points') == pts2(P2) and undo_n(e) == n0, f'let go without moving: no corner, no step: {edit_ui(e).get("points")} undo {n0} -> {undo_n(e)}')
    # pressed and dragged out: the new corner, one step
    hover(e, (-64, -256, height), lambda: edit_ui(e).get('side') == 0)
    b = px(e, (-64, -320, height))[0]
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3}, {'release': 'left'})
    until(lambda: undo_n(e) == n0 + 1)
    F.until(lambda: undo_n(e) > n0 + 1, 1.0, 0.05)
    check(undo_n(e) == n0 + 1, f'a side dragged out is one step: {n0} -> {undo_n(e)}')
    P3 = P2[:1] + [(-64, -320)] + P2[1:]
    until(lambda: edit_ui(e).get('points') == pts2(P3))
    texts = [text(e, i) for i in picked(e)]
    proper('corner added', texts)
    check(edit_ui(e).get('points') == pts2(P3) and abs(sum(G.volume(t) for t in texts) - area(P3) * height) < 1.0, f'dragged out it is a corner of the block: {edit_ui(e).get("points")}')
    print(e.shot('1c_added'))
    # Delete on that corner takes it away, not the block
    n0 = undo_n(e)
    hover(e, (-64, -320, height), lambda: edit_ui(e).get('hover') == 1)
    keys(e, 'Delete')
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: edit_ui(e).get('points') == pts2(P2))
    texts = [text(e, i) for i in picked(e)]
    check(edit_ui(e).get('points') == pts2(P2) and texts and all(texts) and abs(sum(G.volume(t) for t in texts) - area(P2) * height) < 1.0, f'Delete takes the corner away, the block stays: {edit_ui(e).get("points")}')
    # a drag that would cross the sides: red with the reason, and refused
    n0 = undo_n(e)
    hover(e, (-128, 128, height), lambda: edit_ui(e).get('hover') == 4)
    b = px(e, (64, -320, height))[0]
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3})
    until(lambda: oui(e).get('why'))
    check(bool(oui(e).get('why')), f'crossing the sides shows why: {oui(e).get("why")}')
    print(e.shot('1c_red'))
    send(e, {'release': 'left'})
    until(lambda: (oui(e).get('last') or '').startswith('Так нельзя'))
    check(undo_n(e) == n0 and edit_ui(e).get('points') == pts2(P2) and (oui(e).get('last') or '').startswith('Так нельзя'), f'and is refused: {oui(e).get("last")}')
    keys(e, 'Escape')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    check(e.call(cmd='ui').get('tool') == 'Select' and len(picked(e)) >= 2, 'Esc ends the editing, the block stays picked')
    keys(e, 'z', ctrl=True)
    until(lambda: card_outline(e).get('points') == pts2(P3))
    check(card_outline(e).get('points') == pts2(P3), f'Ctrl+Z brings the taken corner back: {card_outline(e).get("points")}')
    keys(e, 'y', ctrl=True)
    until(lambda: card_outline(e).get('points') == pts2(P2))
    parts = picked(e)
    known = list(parts)
    AREA = area(P2)
    vol = AREA * height

    # 1d. a second block, its height set with Alt while the button is held on the first corner
    T = [(224, 96, 0), (384, 96, 0), (384, 256, 0), (304, 176, 0), (224, 256, 0)]
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    if not oui(e):
        e.click('block:shape:outline', frames=2)
        until(lambda: e.call(cmd='ui').get('outline') is not None)
    h0 = oui(e).get('height')
    u1 = undo_n(e)
    for p in T:
        corner(e, p)
    q = hover(e, T[0], lambda: oui(e).get('closing') is True)
    send(e, {'press': 'left'})
    until(lambda: oui(e).get('armed') is True)
    send(e, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [q[0], q[1] - 90], 'frames': 16}}, {'wait': 3})
    until(lambda: (e.call(cmd='ui').get('lift') or {}).get('holding') and oui(e).get('height') != h0)
    lift = e.call(cmd='ui').get('lift') or {}
    hgt = oui(e).get('height')
    line = lift.get('line') or [[0, 0, 0], [0, 0, 0]]
    check(lift.get('holding') and hgt > h0 and abs((line[1][2] - line[0][2]) - hgt) < 0.6, f'Alt and the mouse up: taller, the line from bottom to top: {hgt} {line}')
    check(e.rect('lift:hint') is not None, 'the height is said by the pointer')
    print(e.shot('1d_alt'))
    keys(e, 'Escape')
    until(lambda: not (e.call(cmd='ui').get('lift') or {}).get('holding') and not oui(e).get('armed'))
    check(oui(e).get('height') == h0 and corners(e) == len(T) and undo_n(e) == u1, f'Esc: the height back, the corners kept, nothing made: {oui(e).get("height")}')
    send(e, {'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'})
    check(undo_n(e) == u1 and corners(e) == len(T), 'letting go after Esc makes nothing')
    q = hover(e, T[0], lambda: oui(e).get('closing') is True)
    send(e, {'press': 'left'})
    until(lambda: oui(e).get('armed') is True)
    send(e, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [q[0], q[1] - 90], 'frames': 16}}, {'wait': 3})
    until(lambda: oui(e).get('height') != h0)
    hgt = oui(e).get('height')
    send(e, {'release': 'left'})
    until(lambda: undo_n(e) == u1 + 1)
    send(e, {'key_up': 'Alt'})
    tparts = picked(e)
    ttexts = [text(e, i) for i in tparts]
    proper('second block', ttexts)
    check(tops(ttexts) == ([0], [round(hgt)]) and abs(sum(G.volume(t) for t in ttexts) - area(T) * hgt) < 1.0, f'let go: the block stands {hgt} tall: {tops(ttexts)}')
    check(undo_n(e) == u1 + 1, 'one step')
    print(e.shot('1d_made'))
    TP = pts2(T)
    keys(e, 'Escape')

    # 1e. on a wall: a sign board clicked corner by corner on its face grows out of it by the thickness
    e.call(cmd='brush', op='box', lo=[-256, 400, 0], hi=[256, 432, 256], material='DEV/DEV_MEASUREWALL01A')
    e.call(cmd='brush', op='box', lo=[320, 400, 0], hi=[640, 656, 256], shape='wedge', material='DEV/DEV_MEASUREWALL01A')
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', pos=[120, -300, 150], ang=[6, 90])
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    if not oui(e):
        e.click('block:shape:outline', frames=2)
        until(lambda: e.call(cmd='ui').get('outline') is not None)
    S = [(-128, 96), (64, 96), (64, 64), (160, 128), (64, 192), (64, 160), (-128, 160)]
    w = lambda p, y=400: (p[0], y, p[1])
    hover(e, w(S[0]), lambda: oui(e).get('face') is not None)
    check([round(x, 3) for x in (oui(e).get('face') or [0, 0, 0])] == [0, -1, 0], f'the pointer on the wall: its face is taken: {oui(e).get("face")}')
    check('стен' in str((e.call(cmd='ui').get('keys_now') or {}).get('rows')), 'the key panel says corners go on a wall too')
    print(e.shot('1e_wall_face'))
    u1 = undo_n(e)
    for p in S:
        n = corners(e)
        hover(e, w(p), lambda: oui(e).get('pointer') == [float(p[0]), 400.0, float(p[1])])
        check(oui(e).get('pointer') == [float(p[0]), 400.0, float(p[1])], f'the corner sits on the wall on the grid: {oui(e).get("pointer")}')
        send(e, {'click': 'left'})
        until(lambda: corners(e) != n)
    check([round(x, 3) for x in (oui(e).get('normal') or [0, 0, 0])] == [0, -1, 0] and corners(e) == len(S), f'the outline lies on the wall: {oui(e).get("normal")}')
    print(e.shot('1e_sign_ghost'))
    h0 = oui(e).get('height')
    q = hover(e, w(S[0]), lambda: oui(e).get('closing') is True)
    send(e, {'press': 'left'})
    until(lambda: oui(e).get('armed') is True)
    send(e, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [q[0], q[1] + 60], 'frames': 16}}, {'wait': 3})
    until(lambda: (e.call(cmd='ui').get('lift') or {}).get('holding') and oui(e).get('height') != h0)
    thick = oui(e).get('height')
    line = (e.call(cmd='ui').get('lift') or {}).get('line') or [[0, 0, 0], [0, 0, 0]]
    check(thick < h0 and abs(abs(line[1][1] - line[0][1]) - thick) < 0.6, f'Alt and the mouse down: thinner, the line runs out of the wall: {thick} {line}')
    print(e.shot('1e_sign_alt'))
    send(e, {'release': 'left'})
    until(lambda: undo_n(e) == u1 + 1)
    send(e, {'key_up': 'Alt'})
    sign = picked(e)
    st = [text(e, i) for i in sign]
    proper('sign', st)
    ys = sorted({round(c[1], 3) for t in st for c in G.corners(t)[0]})
    check(ys == [400 - round(thick), 400.0], f'the sign stands out of the wall by its thickness: {ys}')
    check(all(abs(x - round(x)) < 1e-6 for t in st for c in G.corners(t)[0] for x in c), 'on an upright wall every corner is whole')
    check(abs(sum(G.volume(t) for t in st) - area(S) * round(thick)) < 1.0 and undo_n(e) == u1 + 1, 'the volume is the outline times the thickness, one step')
    keys(e, 'Escape')
    whole(e, (-64, 400 - round(thick), 128), sign, 'the sign')
    co = card_outline(e)
    check(co.get('editable') is True and co.get('points') == pts2(S) and co.get('normal') == [0.0, -1.0, 0.0], f'the card: one block on the wall: {co}')
    check(e.call(cmd='brush', op='info').get('height') is None, 'a block on a wall is not said to hang over the ground')
    print(e.shot('1e_sign_card'))
    # its corners edited on the wall
    n0 = undo_n(e)
    e.click('brush:outline_edit', frames=2)
    until(lambda: (e.call(cmd='ui').get('keys_now') or {}).get('state') == 'outline_edit' and edit_ui(e).get('points'))
    check(edit_ui(e).get('normal') == [0.0, -1.0, 0.0], f'the handles are in the wall: {edit_ui(e)}')
    front = 400 - round(thick)
    hover(e, (160, front, 128), lambda: edit_ui(e).get('hover') == 3)
    b = px(e, (192, front, 128))[0]
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3}, {'release': 'left'})
    until(lambda: undo_n(e) == n0 + 1)
    S2 = S[:3] + [(192, 128)] + S[4:]
    until(lambda: edit_ui(e).get('points') == pts2(S2))
    st = [text(e, i) for i in picked(e)]
    check(edit_ui(e).get('points') == pts2(S2) and abs(sum(G.volume(t) for t in st) - area(S2) * round(thick)) < 1.0, f'the arrow tip dragged along the wall: {edit_ui(e).get("points")}')
    print(e.shot('1e_sign_edited'))
    keys(e, 'Escape')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    # «Толщина» on the card
    whole(e, (-64, front, 128), sign, 'the sign before «Толщина»')
    n0 = undo_n(e)
    type_into(e, 'brush:height', 0.3)
    until(lambda: undo_n(e) == n0 + 1)
    st = [text(e, i) for i in picked(e)]
    ys = sorted({round(c[1], 3) for t in st for c in G.corners(t)[0]})
    check(ys == [384.0, 400.0] and undo_n(e) == n0 + 1, f'«Толщина» 0.3 m: 16 out of the wall, one step: {ys}')
    sign = picked(e)
    # turned and mirrored it stays one block with its corners
    n0 = undo_n(e)
    type_into(e, 'brush:turn', 90)
    until(lambda: undo_n(e) == n0 + 1)
    co = card_outline(e)
    check(co.get('editable') is True and co.get('normal') and abs(abs(co['normal'][0]) - 1) < 1e-6, f'turned 90°: the plane goes along, corners still edited: {co}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    whole(e, (-64, 384, 128), sign, 'the sign turned back')
    e.click('bar:arrange', frames=6)
    e.click('arrange:sel.mirror_x', frames=6)
    until(lambda: undo_n(e) == n0 + 1)
    co = card_outline(e)
    check(co.get('editable') is True and co.get('normal') == [0.0, -1.0, 0.0], f'mirrored: still one block on the wall: {co}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    whole(e, (-64, 384, 128), sign, 'the sign mirrored back')
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 1)
    type_into(e, 'brush:height', 0.5)
    until(lambda: undo_n(e) == n0 + 2)
    co = card_outline(e)
    st = [text(e, i) for i in picked(e)]
    nrm = co.get('normal') or [0, 0, 0]
    check(co.get('editable') is True and abs(nrm[0] - 0.5) < 1e-6 and abs(nrm[1] + 0.866025) < 1e-5 and co.get('points') == pts2(S2) and abs(sum(G.volume(t) for t in st) - area(S2) * round(0.5 * M)) < area(S2) * round(0.5 * M) * 1e-4,
          f'the sign turned 30°, then «Толщина» 0.5 m: its plane turned, the same corners, that thick: {co} volume {sum(G.volume(t) for t in st):.1f} of {area(S2) * round(0.5 * M)}')
    for k in (2, 1):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0 + k - 1)
    # on the slope of a wedge: a buttress
    e.call(cmd='camera', **SLOPE_CAM)
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    if not oui(e):
        e.click('block:shape:outline', frames=2)
        until(lambda: e.call(cmd='ui').get('outline') is not None)
    u1 = undo_n(e)
    for k, (x, s) in enumerate([(352, 48), (608, 48), (608, 112), (512, 112), (512, 176), (448, 176), (448, 112), (352, 112)]):
        n = corners(e)
        hover(e, (x, 400 + s, s), lambda: oui(e).get('pointer') is not None and (k > 0 or oui(e).get('face') is not None))
        send(e, {'click': 'left'})
        until(lambda: corners(e) != n)
        check(corners(e) == n + 1, f'a corner on the slope: {oui(e).get("pointer")}')
    nrm = oui(e).get('normal') or [0, 0, 0]
    check(abs(nrm[1] + 0.7071) < 1e-3 and abs(nrm[2] - 0.7071) < 1e-3, f'the outline lies on the slope: {nrm}')
    slope_h = oui(e).get('height')
    hover(e, tuple(oui(e)['points'][0]), lambda: oui(e).get('closing') is True)
    send(e, {'click': 'left'})
    until(lambda: undo_n(e) == u1 + 1)
    slope = picked(e)
    sl = [text(e, i) for i in slope]
    proper('buttress', sl)
    co = card_outline(e)
    check(co.get('editable') is True and abs(sum(G.volume(t) for t in sl) - area(co.get('points') or []) * slope_h) < 1.0 + 0.002 * area(co.get('points') or []) * slope_h, f'a buttress on the slope, the volume its outline times the thickness: {co}')
    print(e.shot('1e_buttress'))
    keys(e, 'Escape')
    e.call(cmd='camera', pos=[-60, -1000, 900], ang=[42, 90])
    until(lambda: True, 0.3)


    # 2. moved by a drag: every piece goes along, by the same step
    whole(e, (-200, 0, height), known, 'before the drag')
    before = {i: G.bounds(text(e, i)) for i in parts}
    u1 = undo_n(e)
    # the move arrow, dragged 256 along x
    if e.rect('tool:Двигать'):
        e.click('tool:Двигать', frames=2)
    else:
        e.call(cmd='tool', name='move')
    until(lambda: e.call(cmd='ui').get('tool') == 'Move')
    until(lambda: ((e.call(cmd='ui').get('handles') or {}).get('tips') or [None])[0] is not None)
    print(e.shot('2_arrows'))
    h = e.call(cmd='ui').get('handles') or {}
    tip, piv = h['tips'][0], h['pivot']
    a, b = px(e, piv, (piv[0] + 256, piv[1], piv[2]))
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    send(e, {'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 8}},
         {'drag': {'to': end, 'frames': 8}}, {'wait': 3}, {'release': 'left'})
    until(lambda: undo_n(e) == u1 + 1)
    moved = {i: [round(G.bounds(text(e, i))[0][k] - before[i][0][k], 3) for k in range(3)] for i in parts}
    steps = {tuple(v) for v in moved.values()}
    check(len(steps) == 1 and next(iter(steps))[0] != 0 and next(iter(steps))[2] == 0, f'a drag moves every piece by the same step along the ground: {moved}')
    check(undo_n(e) == u1 + 1, f'the move is one step of undo: {u1} -> {undo_n(e)}')
    keys(e, 'z', ctrl=True)
    until(lambda: all(text(e, i) and G.bounds(text(e, i)) == before[i] for i in parts))
    check(all(text(e, i) and G.bounds(text(e, i)) == before[i] for i in parts), 'Ctrl+Z puts every piece back')
    whole(e, (-200, 0, height), known, 'after the move')
    check(card_outline(e).get('points') == pts2(P2), f'and its corners: {card_outline(e).get("points")}')
    u1 = undo_n(e)
    type_into(e, 'brush:turn', 90)
    until(lambda: undo_n(e) == u1 + 1)
    turned = card_outline(e)
    tt = [text(e, i) for i in picked(e)]
    check(turned.get('editable') is True and abs(area(turned.get('points') or [[0, 0]]) - AREA) < 1 and abs(sum(G.volume(t) for t in tt) - vol) < 1.0, f'turned 90° on the card: the corners go along, still one block: {turned}')
    print(e.shot('2_turned'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u1)
    whole(e, (-200, 0, height), known, 'turned back')
    check(card_outline(e).get('points') == pts2(P2), 'Ctrl+Z turns it back')
    # by an odd angle, then a new height: the same outline turned, as tall as typed
    u1 = undo_n(e)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == u1 + 1)
    co = card_outline(e)
    tt = [text(e, i) for i in picked(e)]
    # a free turn writes the planes to a thousandth: the volume within a ten-thousandth
    v30 = sum(G.volume(t) for t in tt)
    check(co.get('editable') is True and abs(area(co.get('points') or [[0, 0]]) - AREA) < 1 and abs(v30 - vol) < vol * 1e-4, f'turned 30° on the card: still one block, the same outline: area {area(co.get("points") or [[0, 0]]):.1f} of {AREA}, volume {v30:.1f} of {vol}')
    type_into(e, 'brush:height', 4)
    until(lambda: undo_n(e) == u1 + 2)
    tt = [text(e, i) for i in picked(e)]
    proper('turned 30°, 4 m', tt)
    co = card_outline(e)
    v4, w4 = sum(G.volume(t) for t in tt), AREA * (round(4 * M) - tops(tt)[0][0])
    check(co.get('editable') is True and tops(tt)[1] == [round(4 * M)] and abs(v4 - w4) < w4 * 1e-4,
          f'turned 30°, then «Высота» 4 m: the turned outline that tall, one step: {tops(tt)} volume {v4:.1f} of {w4}')
    for k in (2, 1):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == u1 + k - 1)
    whole(e, (-200, 0, height), known, 'turned 30° back')
    check(card_outline(e).get('points') == pts2(P2), 'two Ctrl+Z: the block as it was')
    # «Зеркально по высоте»: upside down in place it is still the same block, its corners still edited
    u1 = undo_n(e)
    e.click('bar:arrange', frames=6)
    e.click('arrange:sel.mirror_z', frames=6)
    until(lambda: undo_n(e) == u1 + 1)
    fl = card_outline(e)
    ft = [text(e, i) for i in picked(e)]
    check(fl.get('editable') is True and fl.get('points') == pts2(P2) and fl.get('z') == [0.0, float(height)] and tops(ft) == ([0], [round(height)]),
          f'mirrored by height: the same corners and levels, still «Править углы»: {fl} {tops(ft)}')
    check(e.rect('brush:outline_edit') is not None and e.rect('brush:outline_plain') is None, 'the card still offers «Править углы»')
    print(e.shot('2_mirrored'))
    e.click('brush:outline_edit', frames=2)
    until(lambda: (e.call(cmd='ui').get('keys_now') or {}).get('state') == 'outline_edit' and edit_ui(e).get('points'))
    hover(e, (-128, 128, height), lambda: edit_ui(e).get('hover') == 4)
    b = px(e, (-96, 128, height))[0]
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 3}, {'release': 'left'})
    until(lambda: undo_n(e) == u1 + 2)
    mt = [text(e, i) for i in picked(e)]
    moved_pts = edit_ui(e).get('points') or []
    check(undo_n(e) == u1 + 2 and [-96.0, 128.0] in moved_pts and abs(sum(G.volume(t) for t in mt) - area(moved_pts) * height) < 1.0,
          f'after the mirror a corner drags as before, one step: {moved_pts}')
    keys(e, 'Escape')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u1 + 1)
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u1)
    whole(e, (-200, 0, height), known, 'mirrored back')
    check(card_outline(e).get('points') == pts2(P2), 'Ctrl+Z twice: back as it was')

    # 3. Ctrl+D: the copy is one thing too; Del takes it away whole
    whole(e, (-200, 0, height), known, 'before the copy')
    u1 = undo_n(e)
    keys(e, 'd', ctrl=True)
    until(lambda: undo_n(e) == u1 + 1 and set(picked(e)).isdisjoint(parts))
    copy = picked(e)
    check(len(copy) == len(parts) and set(copy).isdisjoint(parts), f'Ctrl+D copies all the pieces: {copy}')
    check(len({owner(e, i) for i in copy}) == 1 and {owner(e, i) for i in copy}.isdisjoint({owner(e, i) for i in parts}), 'the copy has an owner of its own, one for all its pieces')
    check(abs(sum(G.volume(text(e, i)) for i in copy) - vol) < 1.0, 'the copy is the same block')
    co = card_outline(e)
    off = [round(G.bounds(text(e, copy[0]))[0][k] - G.bounds(text(e, parts[0]))[0][k]) for k in range(2)]
    check(co.get('editable') is True and co.get('points') == [[p[0] + off[0], p[1] + off[1]] for p in pts2(P2)], f'the copy has its own corners where it stands: {co.get("points")} (moved by {off})')
    u1 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: all(text(e, i) is None for i in copy))
    check(all(text(e, i) is None for i in copy) and all(text(e, i) for i in parts) and undo_n(e) == u1 + 1, 'Del takes the whole copy away in one step, the L stays')

    # 4. «Отрезать по линии» across one piece: that piece is cut, its parts stay with the L
    whole(e, (-200, 0, height), known, 'before the cut')
    e.click('brush:clip', frames=2)
    until(lambda: e.call(cmd='ui').get('tool') == 'Clip')
    u1 = undo_n(e)
    for p in [(32, -240, height), (32, -144, height)]:
        q = px(e, p)[0]
        stage = (e.call(cmd='ui').get('cutline') or {}).get('stage')
        send(e, {'move': [q[0] + 6, q[1] + 4]})
        send(e, {'move': q})
        send(e, {'click': 'left'})
        until(lambda: (e.call(cmd='ui').get('cutline') or {}).get('stage') != stage)
    c = e.call(cmd='ui').get('cutline') or {}
    check(c.get('stage') == 2 and c.get('pieces') == 1, f'the line crosses one piece of the L: {c}')
    keys(e, 'Enter')
    until(lambda: undo_n(e) == u1 + 1)
    after = [i for i in set(known) | set(picked(e)) if text(e, i)]
    check(len(after) == len(parts) + 1, f'one piece more: {sorted(after)}')
    proper('cut', [text(e, i) for i in after])
    check(abs(sum(G.volume(text(e, i)) for i in after) - vol) < 1.0, 'the cut keeps the volume')
    check(undo_n(e) == u1 + 1, 'the cut is one step of undo')
    known = after
    whole(e, (-200, 0, height), known, 'after the cut')
    check(e.rect('brush:outline_plain') is not None and e.rect('brush:outline_edit') is None and card_outline(e).get('editable') is False, f'the card says its corners are no longer edited: {card_outline(e)}')
    print(e.shot('4_plain'))

    # 5. «Отверстие» right through one piece, from the front
    e.call(cmd='camera', pos=[-60, -900, 160], ang=[4, 90])
    until(lambda: px(e, (-100, -256, 64))[0] is not None)
    whole(e, (-200, -256, 64), known, 'before the hole')
    e.click('brush:hole', frames=2)
    until(lambda: (e.call(cmd='ui').get('shape') or {}).get('hole') is True)
    u1 = undo_n(e)
    a, b = px(e, (-100, -256, 64), (-68, -256, 64))
    send(e, {'move': [a[0] + 5, a[1] + 5]})
    send(e, {'move': a})
    send(e, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}})
    send(e, {'release': 'left'})
    until(lambda: ((e.call(cmd='ui').get('shape') or {}).get('preview') or 0) > 0)
    e.click('hole:through', frames=2)
    until(lambda: (e.call(cmd='ui').get('shape') or {}).get('depth') == 0)
    print(e.shot('5_hole_preview'))
    e.click('hole:go', frames=2)
    until(lambda: undo_n(e) == u1 + 1)
    after = [i for i in set(known) | set(picked(e)) if text(e, i)]
    proper('hole', [text(e, i) for i in after])
    left = sum(G.volume(text(e, i)) for i in after)
    check(0 < vol - left < 64 * 64 * 128, f'the hole takes out less than its square through the piece: {vol - left:.0f}')
    check(not any(G.inside(text(e, i), [-100, -200, 64]) for i in after), 'the hole goes through')
    check(undo_n(e) == u1 + 1, 'the hole is one step of undo')
    known = after
    keys(e, 'Escape')
    whole(e, (-200, 0, height), known, 'after the hole')
    e.call(cmd='camera', pos=[-60, -700, 300], ang=[16, 90])
    until(lambda: True, 0.3)
    keys(e, 'Escape')
    print(e.shot('5_done'))

    # 6. a copy of the sign set far back and turned 30°, then all saved, opened again, built
    whole(e, (-64, 384, 128), sign, 'the sign before the copy')
    n0 = undo_n(e)
    keys(e, 'd', ctrl=True)
    until(lambda: undo_n(e) == n0 + 1 and set(picked(e)).isdisjoint(sign))
    odd = sorted(picked(e))
    type_into(e, 'brush:place_y', 12)
    until(lambda: undo_n(e) == n0 + 2)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 3)
    until(lambda: card_outline(e).get('editable') is not None)
    check(card_outline(e).get('editable') is True and sorted(picked(e)) == odd, f'the turned copy of the sign is one block with its corners: {card_outline(e)}')
    vols = {i: G.volume(text(e, i)) for i in known}
    wall_texts = {i: text(e, i) for i in list(sign) + list(slope) + odd}
    check(any(abs(x - round(x)) > 1e-3 for i in odd for c in G.corners(wall_texts[i])[0] for x in c), 'the turned copy has corners off the grid')
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in known), f'the saved map has every piece: {sorted(known)} in {len(saved)}')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    check(all(text(e, i) and abs(G.volume(text(e, i)) - v) < 0.05 for i, v in vols.items()), 'opened again: the same pieces')
    whole(e, (-200, 0, height), known, 'opened again')
    whole(e, (300, 130, hgt), tparts, 'the second block opened again')
    check(card_outline(e).get('editable') is True and card_outline(e).get('points') == TP, f'the second block keeps its corners through the file: {card_outline(e)}')
    n0 = undo_n(e)
    type_into(e, 'brush:height', 2)
    until(lambda: undo_n(e) == n0 + 1)
    tt = [text(e, i) for i in picked(e)]
    check(tops(tt) == ([0], [round(2 * M)]), f'and takes a new height: {tops(tt)}')
    tnew = sorted(picked(e))
    check(all(text(e, i) == t for i, t in wall_texts.items()), 'the sign, its turned copy and the buttress read back byte for byte (off-grid corners too)')
    e.call(cmd='brush', op='select', ids=odd)
    until(lambda: sorted(picked(e)) == odd)
    until(lambda: card_outline(e).get('editable') is not None)
    check(card_outline(e).get('editable') is True and card_outline(e).get('points') == pts2(S2), f'the turned copy keeps its corners through the file: {card_outline(e)}')
    whole(e, (-64, 384, 128), sign, 'the sign opened again')
    co = card_outline(e)
    check(co.get('editable') is True and co.get('normal') == [0.0, -1.0, 0.0] and co.get('points') == pts2(S2), f'the sign keeps its wall and corners through the file: {co}')
    e.call(cmd='camera', **SLOPE_CAM)
    until(lambda: True, 0.3)
    bc = G.corners(wall_texts[slope[0]])[0]
    whole(e, tuple(sum(c[k] for c in bc) / len(bc) for k in range(3)), slope, 'the buttress opened again')
    check(card_outline(e).get('editable') is True, f'the buttress keeps its slope through the file: {card_outline(e)}')
    G.draft_build(e, F, check)

    # 7. one piece of the second block deleted: what stays is an ordinary build, its outline dropped
    e.call(cmd='brush', op='select', ids=tnew)
    until(lambda: sorted(picked(e)) == tnew)
    tnow = sorted(picked(e))
    check(len(tnow) >= 2, f'the second block has pieces to lose one of: {tnow}')
    e.call(cmd='brush', op='select', ids=[tnow[0]])
    until(lambda: picked(e) == [tnow[0]])
    n0 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: text(e, tnow[0]) is None)
    check(text(e, tnow[0]) is None and all(text(e, i) for i in tnow[1:]) and undo_n(e) == n0 + 1, 'Del takes the one piece away, one step')
    e.call(cmd='brush', op='select', ids=tnow[1:])
    until(lambda: sorted(picked(e)) == tnow[1:])
    co = card_outline(e)
    check(co.get('editable') is False and not co.get('points') and e.rect('brush:outline_plain') is not None and e.rect('brush:outline_edit') is None,
          f'the rest is an ordinary build because its outline is dropped: {co}')
    print(e.shot('7_piece_deleted'))
    keys(e, 'z', ctrl=True)
    until(lambda: text(e, tnow[0]) is not None)
    e.call(cmd='brush', op='select', ids=tnow)
    until(lambda: sorted(picked(e)) == tnow)
    check(card_outline(e).get('editable') is True, f'Ctrl+Z: the piece and the corners are back: {card_outline(e)}')
finally:
    e.stop()
F.finish()
