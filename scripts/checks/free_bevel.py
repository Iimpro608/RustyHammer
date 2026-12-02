"""«Срезать угол», through real input.

- A block picked by a click; «Срезать угол» on its card; the pointer over its top front edge lights it; a press
  there and a drag 32 units across the top cut the corner flat: one new face at 45°, the block less a
  triangular prism 32 by 32, the old faces' materials and texture axes kept, one step of undo.
- A second block, «Скруглить»: the same drag rounds its edge with several faces in one smoothing group; the
  volume taken lies between a flat cut and a true quarter round.
- Saved and opened again the blocks are there; a draft build goes through the compilers with no leak and no
  broken block. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_bevel.py
"""
import math

import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def bev(e):
    return e.call(cmd='ui').get('bevel') or {}


def bevel_edge(e, block, x, name):
    """Pick `block` by a click, «Срезать угол», hover its top front edge at `x`, drag 32 across the top."""
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (x, -64, 64))
    check(picked(e) == [block], f'{name}: a click picks the block: {picked(e)}')
    e.click('brush:bevel', frames=8)
    a, b = px(e, (x, -60, 128), (x, -32, 128))
    e.inp({'move': [a[0] + 4, a[1] - 4]}, {'wait': 3}, {'move': a}, {'wait': 6}, frames=6)
    e.settle(6)
    h = bev(e)
    check(h.get('hover') is not None, f'{name}: the edge under the pointer lights up: {h}')
    print(e.shot(f'{name}_hover'))
    e.inp({'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    e.settle(6)
    print(e.shot(f'{name}_drag'))
    h = bev(e)
    check(h.get('size') == 32, f'{name}: the drag measures 32 across the face: {h.get("size")}')
    e.inp({'release': 'left'}, frames=10)
    e.settle(8)


exe = F.setup()
e = F.Ed(exe, 'free_bevel')
try:
    e.new_map('bevel', size='small')
    A = e.call(cmd='brush', op='box', lo=[-128, -64, 0], hi=[128, 64, 128])['created']
    C = e.call(cmd='brush', op='box', lo=[256, -64, 0], hi=[512, 64, 128])['created']
    e.key('Escape')
    whole = G.volume(text(e, A))
    before = {tuple(round(x, 3) for x in s['n']): s for s in G.sides(text(e, A))}
    e.call(cmd='camera', pos=[192, -700, 520], ang=[34, 90])
    e.settle(8)

    # 0. a drag let go of with Esc first: nothing cut
    text_a, text_c = text(e, A), text(e, C)
    u0 = e.status()['undo']
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (0, -64, 64))
    e.click('brush:bevel', frames=8)
    a, b = px(e, (0, -60, 128), (0, -32, 128))
    e.inp({'move': [a[0] + 4, a[1] - 4]}, {'wait': 3}, {'move': a}, {'wait': 6}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    e.settle(6)
    check(bev(e).get('dragging') and bev(e).get('preview'), f'a drag shows the cut before it is made: {bev(e)}')
    e.key('Escape', frames=6)
    e.inp({'release': 'left'}, frames=8)
    e.settle(6)
    check(text(e, A) == text_a and e.status()['undo'] == u0, f'Esc during the drag: nothing cut, undo {e.status()["undo"]}')

    # 1. flat
    u0 = e.status()['undo']
    bevel_edge(e, A, 0, '1_flat')
    t = text(e, A)
    check(t is not None, 'the block keeps its id')
    f = G.fault(t)
    check(f is None, f'flat: a closed convex block: {f}')
    taken = whole - G.volume(t)
    check(abs(taken - 0.5 * 32 * 32 * 256) < 0.5, f'flat: a 32 by 32 corner taken off: {taken}')
    new = [s for s in G.sides(t) if tuple(round(x, 3) for x in s['n']) not in before]
    check(len(new) == 1 and abs(new[0]['n'][1] + math.sqrt(0.5)) < 1e-3 and abs(new[0]['n'][2] - math.sqrt(0.5)) < 1e-3,
          f'flat: one new face at 45°: {[s["n"] for s in new]}')
    for s in G.sides(t):
        o = before.get(tuple(round(x, 3) for x in s['n']))
        if o:
            check(s['material'] == o['material'] and s['uaxis'] == o['uaxis'] and s['vaxis'] == o['vaxis'], f'flat: an old face keeps its texture: {s["n"]}')
    check(e.status()['undo'] == u0 + 1, f'flat: one step of undo: {u0} -> {e.status()["undo"]}')
    check(text(e, C) == text_c, 'flat: the block beside it is untouched')
    print(e.shot('1_done'))

    # 2. round
    wc = G.volume(text(e, C))
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (384, -64, 64))
    e.click('brush:bevel', frames=8)
    e.click('bevel:round', frames=6)
    check(bev(e).get('round') is True, f'«Скруглить» chosen: {bev(e)}')
    u0 = e.status()['undo']
    # the card keeps «Скруглить» when the tool is taken again from the block card
    bevel_edge(e, C, 384, '2_round')
    t = text(e, C)
    f = G.fault(t)
    check(f is None, f'round: a closed convex block: {f}')
    taken = wc - G.volume(t)
    check((1 - math.pi / 4) * 32 * 32 * 256 - 1 < taken < 0.5 * 32 * 32 * 256, f'round: between a quarter round and a flat cut: {taken:.1f}')
    smooth = [s for s in G.sides(t) if s['smooth'] == '1']
    check(len(smooth) >= 3, f'round: several faces in one smoothing group: {len(smooth)}')
    check(e.status()['undo'] == u0 + 1, f'round: one step of undo: {u0} -> {e.status()["undo"]}')
    e.key('Escape')
    e.key('Escape')
    e.call(cmd='camera', pos=[192, -520, 260], ang=[18, 90])
    e.settle(8)
    print(e.shot('2_done'))
    e.call(cmd='camera', pos=[460, -330, 230], ang=[22, 90])
    e.settle(8)
    print(e.shot('2_round_close'))

    # 3. saved, opened again, built
    vols = (G.volume(text(e, A)), G.volume(text(e, C)))
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    again = (G.volume(text(e, A) or ''), G.volume(text(e, C) or ''))
    check(all(abs(x - y) < 0.05 for x, y in zip(vols, again)), f'opened again: the same blocks {vols} {again}')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
