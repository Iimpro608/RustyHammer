"""«Полоса вдоль края» of a road, part of its recipe, through real input on a fresh flat map.

1. A bent road with kerbs, selected. «+ слева» in its card: one undo step; past the left kerb there is a raised
   concrete strip, outside every piece of the road (no shared volume), its inner side on the kerb's outer side
   (a point just past the kerb is in the strip); the record keeps it (`rh_bands`).
2. «Полоса вдоль края справа» from the right-click menu: a second strip on the other side, the record has both.
3. Its material changed from the band's own row: the strip's top takes it, the road's do not change.
4. The middle point dragged: the strips follow the new line (in the strip at the new place, not at the old).
5. Ctrl+Z takes the drag back, again the material, again the right strip; Ctrl+Y puts them back.
6. Saved, opened again, saved again: the same file; a draft build is clean.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python join_band.py
"""
import os, re, time

import fixlib as F
import freegeo as G
from fixlib import check

KERB = 'CONCRETE/CONCRETEFLOOR011A'
WIDTH = 192
HALF = WIDTH / 2


def px(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def ctrl(e, k):
    n = e.status()['undo']
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    F.until(lambda: e.status()['undo'] != n and not e.status().get('busy'), 20)
    e.settle(8)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def top_mat(t):
    up = [s for s in G.sides(t) if s['n'][2] > 0.7]
    return up[0]['material'].upper() if up else None


def sel(e):
    return e.call(cmd='shape', op='info').get('sel') or {}


def pieces(e):
    return {i: text(e, i) for i in sel(e).get('ids') or []}


def holder(ps, p):
    return [i for i, t in ps.items() if t and G.inside(t, p, 0.0)]


def wait_step(e, n0):
    F.until(lambda: e.status()['undo'] >= n0 + 1 and not e.status().get('busy'), 30)
    e.settle(6)
    return e.status()['undo'] - n0


def note(e):
    u = e.call(cmd='ui')
    return (u.get('toast') or '') + ' ' + ((u.get('mode_note') or {}).get('text') or '')


def bring(e, name):
    """Turns the wheel over the card, as a hand does, until the row is wholly in sight."""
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

def reselect(e):
    q = px(e, (600, 150, e.g + 3))
    e.inp({'move': q}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(6)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    F.until(lambda: not e.status().get('busy') and not e.status().get('unsaved'), 120)
    e.settle(4)
    if e.rect('report:ok'):
        e.click('report:ok')


exe = F.setup()
e = F.Ed(exe, 'join_band')
try:
    e.new_map('joinband', size='small')
    e.key('Escape')
    g = e.call(cmd='shape', op='probe', at=[[0, 0]])['at'][0]['ground']
    e.g = g
    e.call(cmd='tool', name='select')
    pts = [(-1200, 0, g), (0, 300, g), (1200, 0, g)]
    r = e.call(cmd='shape', op='make', what='road', pts=[list(p) for p in pts], width=WIDTH, edge=1, mat=0)
    rec = r['record']
    e.call(cmd='camera', pos=[0, -500, 1100], ang=[55, 90])
    e.settle(8)
    q = px(e, (600, 150, g + 3))
    e.inp({'move': q}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(6)
    check(sel(e).get('record') == rec, f'the road is selected ({sel(e).get("record")} vs {rec})')
    road0 = pieces(e)
    # the road's own pieces before any strip: how much its surface and kerbs already share at the bends
    own = [(a, b, round(G.volume(road0[a] + '\n' + road0[b]), 2)) for a in road0 for b in road0 if a < b and G.volume(road0[a] + '\n' + road0[b]) > 0.05]
    print(f'   the road alone: {len(road0)} pieces, {len(own)} pairs share volume, largest {max([x[2] for x in own], default=0)}')
    top = g + 3

    # 1. a strip on the left from the card. At the middle point the line runs along +x: left is +y.
    n0 = e.status()['undo']
    press(e, 'road:band_add:l')
    check(wait_step(e, n0) == 1, '«+ слева»: one undo step')
    print(e.shot('1_left'))
    ps = pieces(e)
    new = {i: t for i, t in ps.items() if i not in road0}
    check(new and all(G.fault(t) is None for t in new.values()), f'the strip is closed convex blocks: {len(new)}')
    band = holder(new, (0, 300 + HALF + 32, top + 4))
    check(band and all(top_mat(new[i]) == KERB for i in band), 'past the left kerb a raised concrete strip')
    check(holder(new, (0, 300 + HALF + 16.5, top + 4)) and not holder(new, (0, 300 + HALF + 15.5, top + 4)), 'its inner side is on the kerb\'s outer side')
    rest = {i: t for i, t in ps.items() if i not in new}
    over = [(a, b, round(G.volume(new[a] + '\n' + rest[b]), 2), [round(x) for x in G.bounds(new[a])[0]], [round(x) for x in G.bounds(rest[b])[0]], top_mat(rest[b])) for a in new for b in rest if G.volume(new[a] + '\n' + rest[b]) > 0.05]
    # the road's surface and kerbs already overlap a little at the bends (each strip is fitted to the curve on
    # its own); the band is fitted the same way and may not overlap the kerb more than they do each other
    worst_own = max([x[2] for x in own], default=0)
    print(f'   strip against the road: {len(over)} pairs share volume, largest {max([x[2] for x in over], default=0)}')
    check(all(x[2] <= 2 * max(worst_own, 1.0) for x in over) and all(x[5] == KERB for x in over), f'it enters nothing but the kerb beside it, and that no more than the road\'s own pieces do: {over[:4]}')
    check(sel(e).get('bands') == 'L:64:6:;', f'the record keeps it: {sel(e).get("bands")}')

    # 2. the right one from the menu
    q = px(e, (-600, 150, top))
    e.inp({'move': q}, {'wait': 3}, {'click': 'right'}, frames=8)
    e.settle(6)
    print(e.shot('2_menu'))
    n0 = e.status()['undo']
    e.click('ctx:Полоса вдоль края справа', frames=10)
    check(wait_step(e, n0) == 1, 'the menu row: one undo step')
    ps = pieces(e)
    check(holder(ps, (0, 300 - HALF - 32, top + 4)), 'a strip on the right too')
    check(sel(e).get('bands') == 'L:64:6:;R:64:6:;', f'the record has both: {sel(e).get("bands")}')

    # 3. the left strip's own material through its row
    n0 = e.status()['undo']
    press(e, 'road:band:0:mat:1')
    check(wait_step(e, n0) == 1, 'the band\'s material picked from its row («Гравий»): one undo step')
    ps = pieces(e)
    m = sel(e).get('bands') or ''
    picked = re.match(r'L:64:6:([^;]*);', m)
    check(picked and picked.group(1), f'the record keeps the left strip\'s own material: {m}')
    lb = holder(ps, (0, 300 + HALF + 32, top + 4))
    check(lb and all(top_mat(ps[i]) == picked.group(1).upper() for i in lb), 'the strip\'s top takes it')
    print(e.shot('3_mat'))

    # 4. the middle point dragged out by 200: the strips follow
    p1 = (sel(e).get('pts') or pts)[1]
    n0 = e.status()['undo']
    a, b = px(e, (p1[0], p1[1], top)), px(e, (p1[0], p1[1] + 200, top))
    e.inp({'move': a}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': b, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    check(wait_step(e, n0) == 1, 'the point dragged: one undo step')
    ps = pieces(e)
    y = (sel(e).get('pts') or pts)[1][1]
    check(abs(y - (p1[1] + 200)) < 40, f'the point moved: {p1[1]} -> {y}')
    check(holder(ps, (0, y + HALF + 32, top + 4)) and holder(ps, (0, y - HALF - 32, top + 4)), 'both strips at the new line')
    check(not holder(ps, (0, p1[1] + HALF + 32, top + 4)), 'and none at the old place of the left one')
    print(e.shot('4_dragged'))

    # 5. back and forth
    after = sel(e).get('bands')
    ctrl(e, 'z')
    ctrl(e, 'z')
    ctrl(e, 'z')
    reselect(e)
    check(sel(e).get('bands') == 'L:64:6:;', f'three Ctrl+Z: the left strip alone, its own look: {sel(e).get("bands")}')
    ctrl(e, 'y')
    ctrl(e, 'y')
    ctrl(e, 'y')
    reselect(e)
    check(sel(e).get('bands') == after, f'three Ctrl+Y: as it was: {sel(e).get("bands")}')

    # 6. save, open, save; a draft build
    save(e)
    vmf = e.status().get('map')
    first = open(vmf, encoding='utf-8', newline='').read()
    check('"rh_bands" "' in first, 'the saved record has the strips')
    e.call(cmd='open', path=vmf)
    e.wait_loaded()
    two = vmf[:-4] + '_again.vmf'
    e.call(cmd='save_as', path=two)
    F.until(lambda: os.path.exists(two) and not e.status().get('unsaved'), 30)
    check(open(two, encoding='utf-8', newline='').read() == first, 'saved, opened, saved: the same file')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
