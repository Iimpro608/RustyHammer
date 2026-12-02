"""«Блок» → «Купол», through real input. Every step waits on the editor's state, not on a count of frames.

- The panel offers the height (as half the width by default), the wall, «Сторон» and «Колец»; a drag over
  the ground shows the dome's ghost and makes it on release: a solid dome of four rings, as high as half
  its width, closed convex pieces, its volume near the half ball's, the joints between rings hidden face to
  face, the curved faces smoothed; one step of undo; a click on one piece picks the whole dome.
- A dome 16 wide with 8 rings is refused by the pointer with the rings that would fit; nothing is made.
- Its card is one «Купол»: «Толщина стенки» typed makes it hollow (12 × 4 curved tiles), «Колец» and
  «Высота» rebuild it, each one step; 24 sides and 8 rings make it heavy and the card says so by the
  editor's limits; Ctrl+Z goes back step by step.
- Turned 30° and made lower on the card every corner stays on its half ball.
- A second dome with its own height by Alt and the mouse stands that tall; it is turned 30° and kept so.
- Saved and opened again its pieces (corners off the grid) read back
  byte for byte and it is still a dome; a draft build goes through the compilers clean with every brush in
  the BSP; in the baked light of that build it reads round. One piece deleted, the rest is an ordinary build and the card says so; Ctrl+Z brings it back.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_dome.py
"""
import fixlib as F
import freegeo as G
from fixlib import check
from free_pipe_lib import *  # noqa: F401,F403
import math


def on_dome(e, name, deg):
    """Every corner of the picked dome on its outer or inner half ball, and its frame turned `deg`."""
    rc = recipe(e)
    along = rc.get('along') or [1, 0, 0]
    check(abs(along[0] - math.cos(math.radians(deg))) < 1e-6 and abs(along[1] - math.sin(math.radians(deg))) < 1e-6, f"{name}: the frame of the dome turned {deg}°: {along}")
    o, r, h, t = rc['centre'], rc['r'][0], rc['h'], rc['wall']
    bad = []
    for i in picked(e):
        for c in G.corners(text(e, i))[0]:
            rho, z = math.hypot(c[0] - o[0], c[1] - o[1]), c[2] - o[2]
            ok = any(abs((rho / rr) ** 2 + (z / hh) ** 2 - 1) < 0.02 for rr, hh in ((r, h), (r - t, h - t)) if rr > 0) or z < 1e-3
            if not ok:
                bad.append([round(x, 2) for x in c])
    check(not bad, f'{name}: every corner on the outer or inner half ball: {bad[:3]}')

exe = F.setup()
e = F.Ed(exe, 'free_dome')
try:
    e.new_map('dome', size='small')
    e.call(cmd='camera', pos=[0, -900, 560], ang=[30, 90])
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    until(lambda: e.rect('block:shape:dome') is not None)
    e.click('block:shape:dome', frames=2)
    until(lambda: block(e).get('shape') == 'dome')
    check(all(e.rect(k) for k in ('block:dome_tall', 'block:wall', 'block:rings', 'block:round_sides:12')) and e.rect('block:arc:180') is None,
          'the panel offers the height, the wall, «Сторон» and «Колец», no «Отрезок»')
    check((block(e).get('round') or {}).get('dome_tall') is True and (block(e).get('round') or {}).get('dome_wall') == 0, 'a solid dome as high as half its width to start with')
    print(e.shot('0_panel'))
    u0 = undo_n(e)

    # 1. the dome by a drag
    drag(e, (-192, -192, 0), (192, 192, 0))
    check((block(e).get('round') or {}).get('why') is None, f'the drag shows a dome that can be made: {block(e)}')
    print(e.shot('1_ghost'))
    release(e)
    until(lambda: undo_n(e) == u0 + 1 and len(picked(e)) >= 2)
    parts = sorted(picked(e))
    texts = [text(e, i) for i in parts]
    rc = recipe(e)
    check(len(parts) == 4 and rc.get('rings') == 4 and rc.get('wall') == 0, f'a solid dome of four rings: {len(parts)} {rc}')
    proper('dome', texts)
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    check(abs(lo[2]) < 0.01 and abs(hi[2] - 192) < 0.01 and abs(rc.get('h', 0) - 192) < 0.01, f'on the ground, as high as half its width: {lo} {hi}')
    vol = sum(G.volume(t) for t in texts)
    check(0.8 * rc['volume'] < vol < rc['volume'], f'the volume near the half ball: {vol:.0f} of {rc["volume"]:.0f}')
    check(G.hidden_uncovered(texts) == [], f'the rings meet face to face: {G.hidden_uncovered(texts)[:3]}')
    nd, sm, _ = look(texts)
    check(nd == 6 and sm == 48, f'three joints hidden on both sides, every curved face smoothed: nodraw {nd}, smoothed {sm}')
    check(undo_n(e) == u0 + 1 and card(e).get('title') == 'Купол' and rnd(e).get('editable') is True, f'one step; the card: one «Купол»: {card(e).get("title")}')
    check(all(e.rect(k) for k in ('brush:wall', 'brush:round_rings', 'brush:round_sides:16', 'brush:height')) and e.rect('brush:round_arc:180') is None and e.rect('brush:round_heavy') is None,
          'the card offers its numbers, not heavy')
    print(e.shot('1_card'))

    # 1b. a dome too low for its rings: the reason by the pointer says how many fit, nothing is made
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    type_into(e, 'block:rings', 8)
    until(lambda: (block(e).get('round') or {}).get('rings') == 8)
    u1 = undo_n(e)
    drag(e, (400, -8, 0), (416, 8, 0))
    why = (block(e).get('round') or {}).get('why') or ''
    check('колец' in why and 'не больше' in why and e.rect('lift:hint') is not None, f'a dome 16 wide with 8 rings: refused, and the reason names the rings that fit: {why!r}')
    print(e.shot('1b_too_low'))
    release(e)
    F.until(lambda: undo_n(e) != u1, 1.0, 0.05)
    check(undo_n(e) == u1, 'and nothing is made')
    type_into(e, 'block:rings', 4)
    until(lambda: (block(e).get('round') or {}).get('rings') == 4)
    TOP = (0, -60, 180)
    parts = whole(e, TOP, 'made', 4)

    # 2. the card's numbers
    n0 = undo_n(e)
    type_into(e, 'brush:wall', 0.3)
    until(lambda: undo_n(e) == n0 + 1 and len(picked(e)) == 48)
    tt = [text(e, i) for i in picked(e)]
    rc = recipe(e)
    proper('hollow', tt)
    vol = sum(G.volume(t) for t in tt)
    check(rc.get('wall') == 16 and len(tt) == 48 and 0.8 * rc['volume'] < vol < 1.02 * rc['volume'], f'«Толщина стенки» 0.3 m: hollow, 12 × 4 tiles, one step: {rc.get("wall")} {vol:.0f} of {rc["volume"]:.0f}')
    check(G.hidden_uncovered(tt) == [], f'every tile meets its neighbours face to face: {G.hidden_uncovered(tt)[:3]}')
    check(not any(G.inside(t, [0, 0, 100]) for t in tt), 'the inside is empty')
    e.call(cmd='camera', pos=[0, -560, 60], ang=[2, 90])
    until(lambda: True, 0.3)
    print(e.shot('2_hollow'))
    e.call(cmd='camera', pos=[0, -900, 560], ang=[30, 90])
    e.settle(6)
    n0 = undo_n(e)
    type_into(e, 'brush:round_rings', 6)
    until(lambda: undo_n(e) == n0 + 1 and len(picked(e)) == 72)
    tt = [text(e, i) for i in picked(e)]
    proper('six rings', tt)
    check(recipe(e).get('rings') == 6 and G.hidden_uncovered(tt) == [], f'«Колец» 6: 72 tiles, one step: {len(tt)} {recipe(e)}')
    n0 = undo_n(e)
    type_into(e, 'brush:height', 3)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: recipe(e).get('h') == round(3 * M))
    tt = [text(e, i) for i in picked(e)]
    proper('lower', tt)
    check(abs(max(G.bounds(t)[1][2] for t in tt) - round(3 * M)) < 0.01, f'«Высота» 3 m: the top at {round(3 * M)}')
    n0 = undo_n(e)
    e.click('brush:round_sides:24', frames=2)
    until(lambda: undo_n(e) == n0 + 1 and len(picked(e)) == 144)
    type_into(e, 'brush:round_rings', 8)
    until(lambda: undo_n(e) == n0 + 2 and len(picked(e)) == 192)
    until(lambda: e.rect('brush:round_heavy') is not None)
    heavy = recipe(e).get('heavy') or ''
    check(e.rect('brush:round_heavy') is not None and '192' in heavy and '21' in heavy, f'24 sides, 8 rings: the card says it is heavy by the limits: {heavy}')
    print(e.shot('2_heavy'))
    for k in range(5):
        n1 = undo_n(e)
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n1 - 1)
    parts = whole(e, TOP, 'five steps back', 4)
    check(recipe(e).get('wall') == 0 and recipe(e).get('rings') == 4 and recipe(e).get('sides') == 12, f'Ctrl+Z step by step: the first dome: {recipe(e)}')
    type_into(e, 'brush:wall', 0.3)
    until(lambda: len(picked(e)) == 48)
    parts = sorted(picked(e))
    on_dome(e, 'hollow', 0)
    n0 = undo_n(e)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is True and len(picked(e)) == 48, f'turned 30°: still a dome with its numbers: {rnd(e).get("editable")}')
    on_dome(e, 'turned 30°', 30)
    type_into(e, 'brush:height', 3)
    until(lambda: undo_n(e) == n0 + 2)
    until(lambda: recipe(e).get('h') == round(3 * M))
    tt = [text(e, i) for i in picked(e)]
    proper('turned, then 3 m', tt)
    check(len(tt) == 48 and G.hidden_uncovered(tt) == [], 'turned 30°, then «Высота» 3 m: one step, the tiles meet face to face')
    on_dome(e, 'turned 30°, then 3 m', 30)
    for k in (2, 1):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0 + k - 1)
    parts = whole(e, TOP, 'turned back', 48)

    # 3. a second dome, its own height by Alt
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    u1 = undo_n(e)
    drag(e, (320, -128, 0), (576, 128, 0), alt_px=-60)
    hgt = block(e).get('height')
    check((block(e).get('round') or {}).get('dome_tall') is False, f'Alt gives the dome a height of its own: {hgt}')
    print(e.shot('3_alt'))
    release(e, alt=True)
    until(lambda: undo_n(e) == u1 + 1 and len(picked(e)) == 4)
    second = sorted(picked(e))
    st = [text(e, i) for i in second]
    proper('second', st)
    check(abs(max(G.bounds(t)[1][2] for t in st) - round(hgt)) < 0.01 and round(hgt) != 128, f'it stands as tall as set: {max(G.bounds(t)[1][2] for t in st)} {hgt}')
    e.click('block:dome_tall', frames=2)
    e.call(cmd='tool', name='select')
    until(lambda: e.call(cmd='ui').get('tool') == 'Select')
    e.call(cmd='brush', op='select', ids=second)
    until(lambda: sorted(picked(e)) == second)
    until(lambda: rnd(e).get('editable') is not None)
    n0 = undo_n(e)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: rnd(e).get('editable') is not None)
    second = sorted(picked(e))
    proper('second turned', [text(e, i) for i in second])
    on_dome(e, 'the second dome turned 30°', 30)

    # 5. saved, opened again, built
    e.call(cmd='camera', pos=[0, -900, 560], ang=[30, 90])
    keep = {i: text(e, i) for i in parts + second}
    check(any(abs(x - round(x)) > 1e-3 for t in keep.values() for c in G.corners(t)[0] for x in c), 'the dome has corners off the grid')
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    check(all(text(e, i) == t for i, t in keep.items()), 'opened again: every piece reads back byte for byte')
    parts = whole(e, TOP, 'opened again', 48)
    check(rnd(e).get('editable') is True and recipe(e).get('wall') == 16, f'and is still a dome: {rnd(e)}')
    bsp = G.draft_build(e, F, check)
    if bsp:
        # displacements go into the BSP as terrain, not as brushes
        solids = sum(1 for s in G.solids_of(open(path, encoding='utf-8', errors='replace').read()).values() if 'dispinfo' not in s)
        nb = G.bsp_brushes(bsp)
        check(nb == solids, f'every block is a brush in the BSP: {nb} brushes for {solids} blocks')
    lit_shot(e, '4_lit', dict(pos=[-80, -720, 260], ang=[14, 90]))
    e.call(cmd='camera', pos=[0, -900, 560], ang=[30, 90])

    # 6. one piece deleted: an ordinary build
    parts = whole(e, TOP, 'before the delete', 48)
    e.call(cmd='brush', op='select', ids=[parts[0]])
    until(lambda: picked(e) == [parts[0]])
    n0 = undo_n(e)
    keys(e, 'Delete')
    until(lambda: text(e, parts[0]) is None)
    e.call(cmd='brush', op='select', ids=parts[1:])
    until(lambda: sorted(picked(e)) == parts[1:])
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is False and e.rect('brush:outline_plain') is not None and e.rect('brush:wall') is None, f'the rest is an ordinary build, the card says so: {rnd(e)}')
    print(e.shot('6_plain'))
    keys(e, 'z', ctrl=True)
    until(lambda: text(e, parts[0]) is not None)
    e.call(cmd='brush', op='select', ids=parts)
    until(lambda: sorted(picked(e)) == parts)
    until(lambda: rnd(e).get('editable') is True)
    check(rnd(e).get('editable') is True and undo_n(e) == n0, 'Ctrl+Z: the dome again')
finally:
    e.stop()
F.finish()
