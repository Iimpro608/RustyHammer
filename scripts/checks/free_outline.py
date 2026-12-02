"""«Блок» → «По точкам», through real input. Every step waits on the editor's state (the input consumed, the
corner counted, the block changed), not on a count of frames.

- Two corners clicked and Esc: nothing made, the corners gone.
- An L clicked corner by corner on the ground (one wrong corner taken back with Backspace), the ghost
  follows the pointer, a click on the first corner closes it: the L stands as closed convex pieces whose
  volumes add up to the L's area times the card's height, from the ground up, one step of undo; a click on
  one piece picks them all; Ctrl+Z takes the whole L away, Ctrl+Y brings it back.
- The L stays one thing: dragged, all pieces move together in one step; Ctrl+D copies it as one thing,
  Del takes the copy away whole; «Отрезать по линии» across one piece cuts that piece only and the parts
  stay with the L; «Отверстие» through one piece the same. Each is one step of undo.
- Saved and opened again the pieces are there; a draft build goes through the compilers with no leak and
  no broken block. Frames are kept for looking at.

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

    # 3. Ctrl+D: the copy is one thing too; Del takes it away whole
    whole(e, (-200, 0, height), known, 'before the copy')
    u1 = undo_n(e)
    keys(e, 'd', ctrl=True)
    until(lambda: undo_n(e) == u1 + 1 and set(picked(e)).isdisjoint(parts))
    copy = picked(e)
    check(len(copy) == len(parts) and set(copy).isdisjoint(parts), f'Ctrl+D copies all the pieces: {copy}')
    check(len({owner(e, i) for i in copy}) == 1 and {owner(e, i) for i in copy}.isdisjoint({owner(e, i) for i in parts}), 'the copy has an owner of its own, one for all its pieces')
    check(abs(sum(G.volume(text(e, i)) for i in copy) - vol) < 1.0, 'the copy is the same block')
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

    # 6. saved, opened again, built
    vols = {i: G.volume(text(e, i)) for i in known}
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in known), f'the saved map has every piece: {sorted(known)} in {len(saved)}')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    check(all(text(e, i) and abs(G.volume(text(e, i)) - v) < 0.05 for i, v in vols.items()), 'opened again: the same pieces')
    whole(e, (-200, 0, height), known, 'opened again')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
