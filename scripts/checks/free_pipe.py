"""«Блок» → «Труба», through real input. Every step waits on the editor's state, not on a count of frames.

- The panel offers the wall, «Отрезок» and «Сторон»; a drag over the ground shows the pipe's ghost and makes
  it on release: twelve closed convex wedges on whole units, one step of undo, their volume near the true
  ring's, every hidden joint face to face with its neighbour (no gap), the curved faces smoothed and the
  joints nodraw. A click on one wedge picks the whole pipe; Ctrl+Z takes it all away, Ctrl+Y brings it back.
- A wall too thick for the circle draws the ghost red with the reason by the pointer and makes nothing;
  a good pipe made straight after leaves no old reason behind.
- Its card is one «Труба»: «Толщина стенки» typed rebuilds it in one step and the painted outside keeps its
  paint, «Сторон» 16 and «Отрезок» half rebuild it (an open pipe shows its ends), each one step.
- Turned 30° every corner is where the turned pipe puts it, and so after «Высота» on the card;
  mirrored and moved it stays a pipe with its numbers; Ctrl+D copies it as one thing, Del takes the
  copy away whole.
- A quarter pipe with the height set by Alt and the mouse stands that tall.
- A copy turned 30° with a thicker wall keeps its turned corners; saved and opened again all pieces read back byte for
  byte and are still pipes; a draft build goes through the compilers clean with every brush in the BSP; in the baked light of that build the curved faces read round.
- «Отрезать по линии» across the pipe makes it an ordinary build, the card says so; Ctrl+Z brings the pipe back.
- A copy of the map whose pipes' recipes were broken by hand (0 sides) opens, and the pipes are ordinary builds.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_pipe.py
"""
import time

from free_pipe_lib import *  # noqa: F401,F403

exe = F.setup()
e = F.Ed(exe, 'free_pipe')
try:
    e.new_map('pipe', size='small')
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    until(lambda: e.rect('block:shape:pipe') is not None)
    e.click('block:shape:pipe', frames=2)
    until(lambda: block(e).get('shape') == 'pipe')
    check(all(e.rect(k) for k in ('block:wall', 'block:arc:360', 'block:arc:180', 'block:arc:90', 'block:round_sides:12', 'block:height')),
          'the panel offers the wall, «Отрезок», «Сторон» and the height')
    print(e.shot('0_panel'))
    height = block(e).get('height')
    u0 = undo_n(e)

    # 1. the pipe by a drag
    drag(e, (-128, -128, 0), (128, 128, 0))
    check(block(e).get('box') is not None and (block(e).get('round') or {}).get('why') is None, f'the drag shows a pipe that can be made: {block(e)}')
    print(e.shot('1_ghost'))
    release(e)
    until(lambda: undo_n(e) == u0 + 1 and len(picked(e)) >= 2)
    parts = sorted(picked(e))
    texts = [text(e, i) for i in parts]
    check(len(parts) == 12 and all(texts), f'twelve wedges: {len(parts)}')
    proper('pipe', texts)
    check(all(abs(x - round(x)) < 1e-6 for t in texts for c in G.corners(t)[0] for x in c), 'every corner on whole units')
    rc = recipe(e)
    vol = sum(G.volume(t) for t in texts)
    check(rc.get('volume') and 0.93 * rc['volume'] < vol < rc['volume'], f'the volume near the true ring: {vol:.0f} of {rc.get("volume")}')
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    check(round(lo[2]) == 0 and round(hi[2]) == round(height) and -129 <= lo[0] <= -120 and 120 <= hi[0] <= 129, f'on the ground, the circle dragged, the height of the panel: {lo} {hi}')
    check(G.hidden_uncovered(texts) == [], f'every hidden joint sits face to face on its neighbour: {G.hidden_uncovered(texts)[:3]}')
    nd, sm, outside = look(texts)
    check(nd == 24 and sm == 24, f'twelve joints hidden on both sides, outside and inside smoothed: nodraw {nd}, smoothed {sm}')
    check(undo_n(e) == u0 + 1, 'one step of undo')
    check(card(e).get('title') == 'Труба' and rnd(e).get('editable') is True and rc.get('pieces') == 12, f'the card: one «Труба»: {card(e).get("title")} {rnd(e)}')
    check(all(e.rect(k) for k in ('brush:wall', 'brush:round_sides:16', 'brush:round_arc:180', 'brush:height', 'brush:turn')) and e.rect('brush:merge') is None,
          'the card offers its numbers, not «Слить в один»')
    print(e.shot('1_card'))
    keys(e, 'z', ctrl=True)
    until(lambda: all(text(e, i) is None for i in parts))
    check(all(text(e, i) is None for i in parts), 'one Ctrl+Z takes the whole pipe away')
    keys(e, 'y', ctrl=True)
    until(lambda: all(text(e, i) for i in parts))
    check(all(text(e, i) for i in parts), 'Ctrl+Y brings it back')
    FRONT = (0, -123, 64)
    parts = whole(e, FRONT, 'made', 12)

    # 1b. a wall too thick: red with the reason, nothing made
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    type_into(e, 'block:wall', '120 ед.')
    until(lambda: (block(e).get('round') or {}).get('pipe_wall') == 120)
    u1 = undo_n(e)
    drag(e, (256, -96, 0), (448, 96, 0))
    why = (block(e).get('round') or {}).get('why')
    check(why and 'Стенка' in why and e.rect('lift:hint') is not None, f'a wall too thick: the reason by the pointer: {why}')
    print(e.shot('1b_red'))
    release(e)
    F.until(lambda: undo_n(e) != u1, 1.0, 0.05)
    check(undo_n(e) == u1, 'and nothing is made')
    until(lambda: (block(e).get('round') or {}).get('refused'))
    refused = (block(e).get('round') or {}).get('refused') or ''
    check('Стенка' in refused and e.rect('lift:hint') is not None and e.rect('toast') is None, f'after the release the reason stays by the pointer, no toast across the panels: {refused!r} toast {e.rect("toast")}')
    print(e.shot('1b_refused'))
    t_refused = time.monotonic()
    type_into(e, 'block:wall', '16 ед.')
    until(lambda: (block(e).get('round') or {}).get('pipe_wall') == 16)
    # a good pipe straight after: the old reason must not come back by the pointer
    u2 = undo_n(e)
    drag(e, (256, -96, 0), (448, 96, 0))
    check((block(e).get('round') or {}).get('refused') is None, f'a new drag forgets the refusal: {block(e).get("round")}')
    release(e)
    until(lambda: undo_n(e) == u2 + 1)
    late = time.monotonic() - t_refused
    check(late < 4.0 and undo_n(e) == u2 + 1 and (block(e).get('round') or {}).get('refused') is None,
          f'made within {late:.1f} s of the refusal, and no old reason left: {block(e).get("round")}')
    print(e.shot('1b_after'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u2)

    # 2. the card's numbers; the outside painted first, to see it kept
    parts = whole(e, FRONT, 'the card', 12)
    centre = recipe(e).get('centre')
    for i, k in outer_sides({i: text(e, i) for i in parts}, centre):
        e.call(cmd='face', op='select', brush=i, side=k, add=True)
    e.call(cmd='face', op='material', material=PAINT)
    e.call(cmd='face', op='clear')
    check(set(look([text(e, i) for i in parts])[2]) == {PAINT}, 'the outside of the pipe painted')
    n0 = undo_n(e)
    type_into(e, 'brush:wall', 0.5)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: recipe(e).get('wall') == 26)
    tt = [text(e, i) for i in picked(e)]
    proper('wall 0.5 m', tt)
    rc = recipe(e)
    check(rc.get('wall') == 26 and len(tt) == 12 and 0.93 * rc['volume'] < sum(G.volume(t) for t in tt) < rc['volume'], f'«Толщина стенки» 0.5 m: 26 units, one step: {rc.get("wall")} {len(tt)}')
    check(set(look(tt)[2]) == {PAINT}, f'the painted outside keeps its paint: {set(look(tt)[2])}')
    inner = [s['material'] for t in tt for s in G.sides(t) if s['smooth'] == '1' and s['w'] < 0]
    check(inner and PAINT not in inner, f'the inside is in the block material: {set(inner)}')
    n0 = undo_n(e)
    e.click('brush:round_sides:16', frames=2)
    until(lambda: undo_n(e) == n0 + 1 and len(picked(e)) == 16)
    tt = [text(e, i) for i in picked(e)]
    proper('16 sides', tt)
    check(len(tt) == 16 and recipe(e).get('sides') == 16 and G.hidden_uncovered(tt) == [], f'«Сторон» 16: sixteen wedges, one step: {len(tt)}')
    n0 = undo_n(e)
    e.click('brush:round_arc:180', frames=2)
    until(lambda: undo_n(e) == n0 + 1 and len(picked(e)) == 8)
    tt = [text(e, i) for i in picked(e)]
    proper('half', tt)
    nd, sm, _ = look(tt)
    check(len(tt) == 8 and nd == 14 and recipe(e).get('arc') == 180, f'«Отрезок» half: eight wedges, its two ends show: {len(tt)} nodraw {nd}')
    e.call(cmd='camera', pos=[0, 600, 420], ang=[30, -90])
    until(lambda: True, 0.3)
    print(e.shot('2_half'))
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    for _ in range(3):
        n0 = undo_n(e)
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0 - 1)
    parts = whole(e, FRONT, 'all three undone', 12)
    check(recipe(e).get('wall') == 16 and recipe(e).get('sides') == 12 and recipe(e).get('arc') == 360, f'three Ctrl+Z: the first pipe again: {recipe(e)}')

    # 3. turned, mirrored, moved: still a pipe
    n0 = undo_n(e)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is True and len(picked(e)) == 12, f'turned 30°: still a pipe with its numbers: {rnd(e).get("editable")}')
    proper('turned', [text(e, i) for i in picked(e)])
    turned_right(e, 'turned 30°', 30)
    type_into(e, 'brush:height', 3)
    until(lambda: undo_n(e) == n0 + 2)
    until(lambda: recipe(e).get('h') == round(3 * M))
    tt = [text(e, i) for i in picked(e)]
    proper('turned, then 3 m', tt)
    check(rnd(e).get('editable') is True and abs(max(G.bounds(t)[1][2] for t in tt) - round(3 * M)) < 0.01, f'turned 30°, then «Высота» 3 m: one step, as tall: {recipe(e).get("h")}')
    turned_right(e, 'turned 30°, then 3 m', 30)
    for k in (2, 1):
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0 + k - 1)
    parts = whole(e, FRONT, 'turned back', 12)
    n0 = undo_n(e)
    e.click('bar:arrange', frames=6)
    e.click('arrange:sel.mirror_x', frames=6)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is True, f'mirrored: still a pipe: {rnd(e)}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    parts = whole(e, FRONT, 'mirrored back', 12)
    n0 = undo_n(e)
    type_into(e, 'brush:place_x', 2)
    until(lambda: undo_n(e) == n0 + 1)
    until(lambda: (recipe(e).get('centre') or [0])[0] != 0)
    check(rnd(e).get('editable') is True and abs(recipe(e)['centre'][0] - round(2 * M)) < 1.0, f'moved 2 m: the pipe and its middle go along: {recipe(e).get("centre")}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == n0)
    parts = whole(e, FRONT, 'moved back', 12)
    n0 = undo_n(e)
    keys(e, 'd', ctrl=True)
    until(lambda: undo_n(e) == n0 + 1 and set(picked(e)).isdisjoint(parts))
    copy = sorted(picked(e))
    until(lambda: rnd(e).get('editable') is not None)
    check(len(copy) == 12 and len({owner(e, i) for i in copy}) == 1 and owner(e, copy[0]) != owner(e, parts[0]) and rnd(e).get('editable') is True,
          f'Ctrl+D: a pipe of its own: {len(copy)} {rnd(e)}')
    keys(e, 'Delete')
    until(lambda: all(text(e, i) is None for i in copy))
    check(all(text(e, i) is None for i in copy) and all(text(e, i) for i in parts) and undo_n(e) == n0 + 2, 'Del takes the copy away whole in one step')

    # 4. a quarter pipe, its height by Alt and the mouse
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    e.click('block:arc:90', frames=2)
    until(lambda: (block(e).get('round') or {}).get('arc') == 90)
    u1 = undo_n(e)
    drag(e, (192, -128, 0), (448, 128, 0), alt_px=70)
    hgt = block(e).get('height')
    check(hgt > height and (e.call(cmd='ui').get('lift') or {}).get('holding'), f'Alt and the mouse up: taller: {hgt}')
    print(e.shot('4_alt'))
    release(e, alt=True)
    until(lambda: undo_n(e) == u1 + 1 and len(picked(e)) == 3)
    quarter = sorted(picked(e))
    qt = [text(e, i) for i in quarter]
    proper('quarter', qt)
    top = max(G.bounds(t)[1][2] for t in qt)
    check(len(quarter) == 3 and abs(top - round(hgt)) < 0.5 and recipe(e).get('arc') == 90, f'a quarter pipe, as tall as set: {len(quarter)} {top} {hgt}')
    e.click('block:arc:360', frames=2)

    # 6. a copy turned 30° and made taller, then all saved, opened again, built
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    parts = whole(e, FRONT, 'before the copy', 12)
    n0 = undo_n(e)
    keys(e, 'd', ctrl=True)
    until(lambda: undo_n(e) == n0 + 1 and set(picked(e)).isdisjoint(parts))
    odd = sorted(picked(e))
    type_into(e, 'brush:place_x', -6)
    until(lambda: undo_n(e) == n0 + 2)
    type_into(e, 'brush:turn', 30)
    until(lambda: undo_n(e) == n0 + 3)
    type_into(e, 'brush:wall', 0.5)
    until(lambda: undo_n(e) == n0 + 4)
    until(lambda: recipe(e).get('wall') == 26)
    proper('the turned copy', [text(e, i) for i in odd])
    turned_right(e, 'the copy turned 30°, wall 0.5 m', 30)
    check(sorted(picked(e)) == odd and rnd(e).get('editable') is True, f'the turned copy rebuilt is still one pipe: {len(picked(e))}')
    odd = sorted(picked(e))
    keep = {i: text(e, i) for i in parts + quarter + odd}
    check(any(abs(x - round(x)) > 1e-3 for i in odd for c in G.corners(keep[i])[0] for x in c), 'the turned copy has corners off the grid')
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    check(all(text(e, i) == t for i, t in keep.items()), 'opened again: every piece reads back byte for byte')
    parts = whole(e, FRONT, 'opened again', 12)
    check(rnd(e).get('editable') is True and recipe(e).get('sides') == 12, f'and is still a pipe: {rnd(e)}')
    e.call(cmd='brush', op='select', ids=odd)
    until(lambda: sorted(picked(e)) == odd)
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is True and recipe(e).get('wall') == 26, f'the turned copy opened again is still a pipe: {rnd(e)}')
    turned_right(e, 'the turned copy opened again', 30)
    bsp = G.draft_build(e, F, check)
    if bsp:
        # displacements go into the BSP as terrain, not as brushes
        solids = sum(1 for s in G.solids_of(open(path, encoding='utf-8', errors='replace').read()).values() if 'dispinfo' not in s)
        nb = G.bsp_brushes(bsp)
        check(nb == solids, f'every block is a brush in the BSP: {nb} brushes for {solids} blocks')
    lit_shot(e, '5_lit', dict(pos=[-40, -380, 170], ang=[14, 90]))
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])

    # 7. a cut through one wedge: an ordinary build
    parts = whole(e, FRONT, 'before the cut', 12)
    e.call(cmd='camera', pos=[0, -330, 520], ang=[70, 90])
    until(lambda: True, 0.3)
    e.click('brush:clip', frames=2)
    until(lambda: e.call(cmd='ui').get('tool') == 'Clip')
    u1 = undo_n(e)
    for p in [(0, -122, height), (0, -110, height)]:
        q = px(e, p)[0]
        stage = (e.call(cmd='ui').get('cutline') or {}).get('stage')
        send(e, {'move': [q[0] + 6, q[1] + 4]})
        send(e, {'move': q})
        send(e, {'click': 'left'})
        until(lambda: (e.call(cmd='ui').get('cutline') or {}).get('stage') != stage)
    c = e.call(cmd='ui').get('cutline') or {}
    check(c.get('stage') == 2 and c.get('pieces', 0) >= 1, f'the line crosses the pipe: {c}')
    cut = c.get('pieces', 0)
    keys(e, 'Enter')
    until(lambda: undo_n(e) == u1 + 1)
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    got = whole(e, (-60, -110, 64), 'after the cut', 12 + cut)
    check(rnd(e).get('editable') is False and e.rect('brush:outline_plain') is not None and e.rect('brush:wall') is None and card(e).get('title') != 'Труба',
          f'the card says it is an ordinary build now: {card(e).get("title")} {rnd(e)}')
    print(e.shot('7_plain'))
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u1)
    parts = whole(e, FRONT, 'cut undone', 12)
    check(rnd(e).get('editable') is True, 'Ctrl+Z: a pipe again')

    # 8. a file damaged by hand: every pipe's recipe says 0 sides; the map opens, the pipes are plain
    import os
    import re
    e.call(cmd='save')
    damaged = os.path.join(os.path.dirname(path), 'damaged.vmf')
    src = open(path, encoding='utf-8').read()
    bad, n = re.subn(r'("rh_round" "round1 [^"]*? n=)\d+ ', r'\g<1>0 ', src)
    check(n >= 3, f'the saved map keeps the recipes of the pipes: {n}')
    with open(damaged, 'w', encoding='utf-8', newline='') as f:
        f.write(bad)
    e.call(cmd='open', path=damaged)
    e.wait_loaded()
    check((e.status().get('map') or '').endswith('damaged.vmf'), f'the damaged map opens: {e.status().get("map")}')
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    until(lambda: px(e, FRONT)[0] is not None)
    whole(e, FRONT, 'in the damaged map', 12)
    until(lambda: rnd(e).get('editable') is not None)
    check(rnd(e).get('editable') is False, f'the pipe with the broken recipe is an ordinary build: {rnd(e)}')
    print(e.shot('8_damaged'))
finally:
    e.stop()
F.finish()
