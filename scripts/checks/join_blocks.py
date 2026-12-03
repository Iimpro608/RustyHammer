"""«Состыковать», «Дотянуть» and «Полоса вдоль края» on plain blocks, through real input on a fresh map.

1. A world box and a cylinder (func_detail) poking into its side. A click on the box, Shift+click on the
   cylinder: the card offers «Состыковать», the part that comes off is drawn yellow. A click on it: the box
   is byte for byte as it was, the cylinder is one closed convex piece outside the box (shared volume 0), its
   volume is the cylinder's less the shared part, its sides on the cylinder's own planes keep material and
   texture axes, no corner of either lies inside an edge of the other (no t-junction), one undo step;
   Ctrl+Z gives the cylinder back byte for byte, Ctrl+Y the cut.
2. A flat slab and a bent outline block (several pieces) lying into it at the same height: the right-click
   menu's «Состыковать»: every piece of the outline is outside the slab, the outline says it became plain
   blocks; the corners the seam puts on the slab's edge are counted (stated in the report).
3. Two boxes apart: the card says they do not meet, «Состыковать» from the command search is refused with
   plain words; a beam in front of a wall: «Дотянуть» from the command search draws it out to the wall: its
   near end is on the wall's face, its far end and its other sides as they were, nothing inside the wall. A
   beam half off the wall is refused with words.
4. «Полоса вдоль края» on the slab: the card lists its edges, the pointer on a row lights it, «Построить» lays
   a strip along it: outside the slab, its inner corners are the slab's corners on that edge, one step.
5. Saved, opened again, saved again: the two files are the same; a draft build is clean (no leak).

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python join_blocks.py
"""
import os, re

import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, shift=False, frames=8):
    q = px(e, p)[0]
    steps = [{'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}]
    steps += [{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}] if shift else [{'click': 'left'}]
    e.inp(*steps, frames=frames)
    e.settle(6)


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(8)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def info(e):
    return e.call(cmd='brush', op='info')


def palette(e, words, at):
    e.inp({'move': at}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in words:
        e.inp({'text': c}, frames=2)
    e.settle(4)
    e.key('Enter', frames=10)
    e.settle(8)


def shared(a, b):
    """The volume two solids share: the corners of all their planes together."""
    return G.volume(a + '\n' + b)


def look(s):
    return (s['material'], s['uaxis'], s['vaxis'])


def on_seg(p, a, b, eps=0.02):
    """p strictly inside the segment a-b."""
    ab = G.sub(b, a)
    l2 = G.dot(ab, ab)
    if l2 < 1e-6:
        return False
    t = G.dot(G.sub(p, a), ab) / l2
    if t <= 0.001 or t >= 0.999:
        return False
    c = [a[k] + ab[k] * t for k in range(3)]
    d = G.sub(p, c)
    return G.dot(d, d) < eps * eps


def edges_of(t):
    pts, ss, on = G.corners(t)
    out = []
    for i in range(len(pts)):
        for j in range(i + 1, len(pts)):
            if sum(1 for f in on if any(q is pts[i] for q in f) and any(q is pts[j] for q in f)) >= 2:
                out.append((pts[i], pts[j]))
    return out


def tjunctions(xs, ys):
    """Corners of one set lying inside an edge of the other, both ways."""
    n = 0
    for a, b in ((xs, ys), (ys, xs)):
        es = [e for t in b for e in edges_of(t)]
        for t in a:
            for p in G.corners(t)[0]:
                n += sum(1 for e in es if on_seg(p, *e))
    return n


def toast(e):
    u = e.call(cmd='ui')
    return (u.get('toast') or '') + ' ' + ((u.get('mode_note') or {}).get('text') or '')


def bring(e, name):
    """Turns the wheel over the card, as a hand does, until the row is wholly in sight; then clicks it."""
    for _ in range(30):
        r = e.wait_rect(name)
        if r[1] >= 60 and r[3] <= 850:
            break
        e.inp({'move': [1410, 600]}, {'wait': 2}, {'wheel': -2 if r[3] > 850 else 2}, {'wait': 4}, frames=4)
    return e.wait_rect(name)


def press(e, name, frames=10):
    r = bring(e, name)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)
    e.settle(8)


exe = F.setup()
e = F.Ed(exe, 'join_blocks')
try:
    e.new_map('join', size='small')
    e.key('Escape')
    e.call(cmd='camera', pos=[150, -700, 420], ang=[30, 90])
    e.settle(8)

    # 1. a cylinder into the side of a world box
    A = e.call(cmd='brush', op='box', lo=[-128, -64, 0], hi=[128, 64, 128], detail=False, material='DEV/DEV_MEASUREWALL01A')['created']
    B = e.call(cmd='brush', op='box', lo=[64, -40, 24], hi=[288, 40, 104], shape='cylinder', sides=12, material='DEV/DEV_MEASUREGENERIC01B')['created']
    e.call(cmd='brush', op='clear')
    ta, tb = text(e, A), text(e, B)
    vb, vab = G.volume(tb), shared(ta, tb)
    check(vab > 1000, f'the cylinder goes into the box: shared {vab:.0f}')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (0, 0, 128))
    click3(e, (240, 0, 104), shift=True)
    i = info(e)
    check(sorted(i['ids']) == sorted([A, B]), f'the box, then the cylinder with Shift: {i["ids"]}')
    j = i.get('join') or {}
    check(j.get('giver') == [B] and j.get('overlap') and j.get('edges', 0) > 0, f'the cylinder picked last gives way, the part to go is drawn: {j}')
    check(e.rect('brush:join') is not None and e.rect('brush:join_note') is not None, 'the card has «Состыковать» and its note')
    print(e.shot('1_preview'))
    u0 = e.status()['undo']
    press(e, 'brush:join')
    ids = info(e)['ids']
    pieces = [x for x in ids if x != A]
    texts = [text(e, x) for x in pieces]
    check(e.status()['undo'] == u0 + 1, f'one undo step: {u0} -> {e.status()["undo"]}')
    check(text(e, A) == ta, 'the box is byte for byte as it was')
    check(len(pieces) == 1 and all(texts), f'the cylinder is one piece outside the box: {pieces}')
    for t in texts:
        check(G.fault(t) is None, f'a closed convex piece: {G.fault(t)}')
        check(shared(t, ta) < 0.05, f'it does not enter the box: shared {shared(t, ta):.3f}')
    vol = sum(G.volume(t) for t in texts)
    check(abs(vol - (vb - vab)) < 1.0, f'its volume is the cylinder less the shared part: {vol:.1f} vs {vb - vab:.1f}')
    old = {tuple(round(x, 3) for x in s['n']) + (round(s['w'], 2),): s for s in G.sides(tb)}
    kept = 0
    for t in texts:
        for s in G.sides(t):
            k = tuple(round(x, 3) for x in s['n']) + (round(s['w'], 2),)
            if k in old:
                kept += 1
                check(look(s) == look(old[k]), f'a side of the cylinder keeps its look: {look(s)} vs {look(old[k])}')
    total = sum(len(G.sides(t)) for t in texts)
    check(kept == total - len(texts), f'every side but the seam is one of the cylinder\'s own: {kept} of {total}')
    tj = tjunctions([ta], texts)
    check(tj == 0, f'no corner of one inside an edge of the other: {tj}')
    print(e.shot('1_joined'))
    ctrl(e, 'z')
    check(text(e, B) == tb and text(e, A) == ta, 'Ctrl+Z gives the cylinder back byte for byte')
    ctrl(e, 'y')
    check(text(e, B) == texts[0], 'Ctrl+Y makes the cut again')

    # 2. a slab and a bent outline block lying into it at the same height, by the right-click menu
    S = e.call(cmd='brush', op='box', lo=[-512, 300, 0], hi=[512, 492, 8], material='DEV/DEV_MEASUREGENERIC01B')['created']
    r = e.call(cmd='brush', op='outline', **{'from': [[-64, 400, 0], [64, 400, 0], [64, 640, 0], [320, 640, 0], [320, 760, 0], [-64, 760, 0]]}, dist=8, material='DEV/DEV_MEASUREWALL01A')
    L = r['created']
    check(len(L) >= 2, f'the outline block is several pieces: {L}')
    e.call(cmd='brush', op='clear')
    ts = text(e, S)
    tl = {x: text(e, x) for x in L}
    e.call(cmd='camera', pos=[0, 100, 900], ang=[55, 90])
    e.settle(8)
    click3(e, (-300, 350, 8))
    click3(e, (200, 700, 8), shift=True)
    i = info(e)
    check(set(i['ids']) == set([S] + L) and (i.get('join') or {}).get('giver') and set(i['join']['giver']) == set(L), f'the slab, then the whole outline block: {i.get("join")}')
    q = px(e, (0, 600, 8))[0]
    e.inp({'move': q}, {'wait': 3}, {'click': 'right'}, frames=8)
    e.settle(6)
    print(e.shot('2_menu'))
    u0 = e.status()['undo']
    e.click('ctx:Состыковать: последний встанет встык', frames=10)
    e.settle(8)
    i = info(e)
    after = [x for x in i['ids'] if x != S]
    lt = [text(e, x) for x in after]
    check(e.status()['undo'] == u0 + 1, 'one undo step from the menu')
    check(text(e, S) == ts, 'the slab is as it was')
    check(all(t and G.fault(t) is None for t in lt), 'every piece of the outline is a closed convex block')
    check(all(shared(t, ts) < 0.05 for t in lt), f'no piece enters the slab: {[round(shared(t, ts), 2) for t in lt]}')
    check('обычными блоками' in toast(e), f'it says the outline became plain blocks: {toast(e)}')
    tj2 = tjunctions([ts], lt)
    print(f'   seam corners on the slab\'s edges (same-height seam): {tj2}; pieces {len(L)} -> {len(after)}')
    check(tj2 <= 8, f'at most two corners per seam end on the slab\'s edges: {tj2}')
    print(e.shot('2_joined'))

    # 3. apart: refused; a beam drawn out to a wall
    P = e.call(cmd='brush', op='box', lo=[600, -64, 0], hi=[700, 64, 128], material='DEV/DEV_MEASUREWALL01A')['created']
    Q = e.call(cmd='brush', op='box', lo=[760, -16, 32], hi=[900, 16, 64], material='DEV/DEV_MEASUREGENERIC01B')['created']
    e.call(cmd='brush', op='clear')
    tp, tq = text(e, P), text(e, Q)
    e.call(cmd='camera', pos=[750, -600, 300], ang=[22, 90])
    e.settle(8)
    click3(e, (650, -64, 100))
    click3(e, (850, -16, 48), shift=True)
    j = info(e).get('join') or {}
    check(not j.get('overlap') and j.get('reach', 0) == 4, f'apart: nothing to cut, four lines to the wall: {j}')
    check(e.rect('brush:reach') is not None, 'the card offers «Дотянуть»')
    print(e.shot('3_reach_preview'))
    u0 = e.status()['undo']
    palette(e, 'состыковать', px(e, (800, 0, 200))[0])
    check(e.status()['undo'] == u0 and text(e, Q) == tq, 'apart: «Состыковать» changes nothing')
    check('не заходят' in toast(e), f'and says why: {toast(e)}')
    palette(e, 'дотянуть', px(e, (800, 0, 200))[0])
    i = info(e)
    qs = [x for x in i['ids'] if x != P]
    qt = [text(e, x) for x in qs]
    check(e.status()['undo'] == u0 + 1 and len(qt) == 1, f'«Дотянуть»: one step, one beam: {qs}')
    lo, hi = G.bounds(qt[0])
    check(abs(lo[0] - 700) < 0.01 and abs(hi[0] - 900) < 0.01, f'its near end on the wall, its far end where it was: {lo[0]:.2f}..{hi[0]:.2f}')
    check(shared(qt[0], tp) < 0.05 and G.fault(qt[0]) is None, 'a closed block, nothing inside the wall')
    oq = {tuple(round(x, 3) for x in s['n']): s for s in G.sides(tq)}
    for s in G.sides(qt[0]):
        k = tuple(round(x, 3) for x in s['n'])
        if k in oq and k != (-1.0, 0.0, 0.0):
            check(look(s) == look(oq[k]) and abs(s['w'] - oq[k]['w']) < 0.01, f'side {k} stays where it was, as it looked')
    check(text(e, P) == tp, 'the wall is as it was')
    print(e.shot('3_reached'))
    # a beam half off the wall's edge
    R = e.call(cmd='brush', op='box', lo=[760, 40, 32], hi=[900, 100, 64], material='DEV/DEV_MEASUREGENERIC01B')['created']
    e.call(cmd='brush', op='select', ids=[P])
    click3(e, (850, 40, 64), shift=True)
    u0 = e.status()['undo']
    palette(e, 'дотянуть', px(e, (800, 0, 200))[0])
    check(e.status()['undo'] == u0, 'half off the wall: nothing changes')
    check('не целиком' in toast(e), f'and it says so: {toast(e)}')

    # 4. a strip along the slab's long edge
    e.call(cmd='camera', pos=[0, 0, 700], ang=[50, 90])
    e.settle(8)
    click3(e, (-300, 350, 8))
    i = info(e)
    es = i.get('strip_edges') or []
    check(i['ids'] == [S] and len(es) == 4, f'the slab alone: its four edges are listed: {es}')
    # the long edge away from the outline block
    k = next(n for n, x in enumerate(es) if abs(x['length'] - 1024) < 0.5 and abs(x['a'][1] - 300) < 0.5)
    row = bring(e, f'brush:strip_row:{k}')
    e.inp({'move': [row[0] + 10, (row[1] + row[3]) / 2]}, {'wait': 6}, frames=6)
    print(e.shot('4_edge_lit'))
    u0 = e.status()['undo']
    press(e, f'brush:strip:{k}')
    i = info(e)
    st = [text(e, x) for x in i['ids']]
    check(e.status()['undo'] == u0 + 1 and st and all(t and G.fault(t) is None for t in st), f'«Построить»: one step, closed blocks: {len(st)}')
    check(all(shared(t, ts) < 0.05 for t in st), 'the strip stays outside the slab')
    sc = [tuple(round(x, 2) for x in p) for p in G.corners(ts)[0]]
    common = {tuple(round(x, 2) for x in p) for t in st for p in G.corners(t)[0]} & set(sc)
    check(len(common) == 4, f'the strip shares the slab\'s four corners on that edge: {sorted(common)}')
    print(e.shot('4_strip'))

    # 5. save, open, save: the same file; a draft build
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    F.until(lambda: not e.status().get('unsaved'), 30)
    first = open(path, encoding='utf-8', newline='').read()
    world = first.split('\nentity')[0]
    check(f'"id" "{A}"' in world, 'the box stayed a world block')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    two = path[:-4] + '_again.vmf'
    e.call(cmd='save_as', path=two)
    F.until(lambda: os.path.exists(two) and not e.status().get('unsaved'), 30)
    again = open(two, encoding='utf-8', newline='').read()
    check(again == first, 'saved, opened, saved: the same file')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
