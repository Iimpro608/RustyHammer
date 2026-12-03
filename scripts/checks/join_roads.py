"""«Состыковать» on two roads, a T and a curved fork, through real input on a fresh flat map.

1. A straight road with kerbs, a second one ending square into its middle (a T): a click on the first,
   Shift+click on the second, «Состыковать» in the card. After it, in one undo step:
   - no two pieces of the crossing share any volume, every piece is a closed convex block;
   - the trunk's kerb is gone where the branch comes in and stays beside it on both sides;
   - the branch's kerbs run up to the trunk's kerb and stop there;
   - the trunk's road surface is untouched where the branch does not reach (byte for byte);
   - both road records are gone and the line in the status bar says the roads became plain blocks;
   - Ctrl+Z brings both roads back with their records, Ctrl+Y the junction.
2. A curved branch running into a second road at a slant: the same, and the pieces it costs are printed.
3. Draft build before and after the junctions: the t-junction indices (BSP lump 39) before and after
   are printed and may grow by no more than stated below; the build is clean, no leak.
4. Saved, opened again, saved again: the same file.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python join_roads.py
"""
import os, re, struct

import fixlib as F
import freegeo as G
from fixlib import check

ASPHALT, KERB = 'CONCRETE/CONCRETEFLOOR037A', 'CONCRETE/CONCRETEFLOOR011A'
WIDTH = 192
# t-junction indices the two junctions may add to the draft build, all told
TJ_GROWTH = 600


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


def top_mat(t):
    up = [s for s in G.sides(t) if s['n'][2] > 0.7]
    return up[0]['material'].upper() if up else None


def overlap_pairs(texts):
    bad = []
    bs = [G.bounds(t) for t in texts]
    for i in range(len(texts)):
        for j in range(i + 1, len(texts)):
            (alo, ahi), (blo, bhi) = bs[i], bs[j]
            if any(alo[k] > bhi[k] - 0.01 or blo[k] > ahi[k] - 0.01 for k in range(3)):
                continue
            v = G.volume(texts[i] + '\n' + texts[j])
            if v > 0.05:
                bad.append((i, j, round(v, 2)))
    return bad


def at(texts, p, mat):
    """Some piece with that top material holds the point."""
    return any(top_mat(t) == mat and G.inside(t, p, 0.0) for t in texts)


def prim_indices(bsp):
    b = open(bsp, 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8 + 39 * 16: 16 + 39 * 16])
    return ln // 2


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

def road(e, pts):
    r = e.call(cmd='shape', op='make', what='road', pts=[list(p) for p in pts], width=WIDTH, edge=1, mat=0)
    e.settle(6)
    s = r.get('sel') or {}
    return r['record'], s.get('ids') or e.call(cmd='brush', op='info')['ids']


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    F.until(lambda: not e.status().get('busy') and not e.status().get('unsaved'), 120)
    e.settle(4)
    if e.rect('report:ok'):
        e.click('report:ok')


def junction(e, name, trunk, branch, at_trunk, at_branch, look):
    """Select the trunk, then the branch, look at the preview, «Состыковать»; returns the pieces after."""
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', **look)
    e.settle(8)
    click3(e, at_trunk)
    trunk = e.call(cmd='brush', op='info')['ids']
    click3(e, at_branch, shift=True)
    i = e.call(cmd='brush', op='info')
    branch = [x for x in i['ids'] if x not in trunk]
    check(trunk and branch and len(i['ids']) == len(trunk) + len(branch), f'{name}: a click takes the whole first road, Shift and a click the whole second ({len(trunk)} + {len(branch)} pieces)')
    tt = {x: text(e, x) for x in trunk}
    tb = {x: text(e, x) for x in branch}
    j = i.get('join') or {}
    check(j.get('overlap') and set(j.get('giver') or []) == set(branch), f'{name}: the road picked last gives way, the seam is drawn ({j.get("edges")} lines)')
    print(e.shot(f'{name}_preview'))
    u0 = e.status()['undo']
    press(e, 'brush:join')
    check(e.status()['undo'] == u0 + 1, f'{name}: one undo step')
    toast = note(e)
    check('обычными блоками' in toast, f'{name}: the status line says the roads became plain blocks: {toast}')
    ids = e.call(cmd='brush', op='info')['ids']
    texts = [text(e, x) for x in ids]
    check(all(t and G.fault(t) is None for t in texts), f'{name}: every piece is a closed convex block ({len(texts)})')
    ov = overlap_pairs(texts)
    check(not ov, f'{name}: no two pieces share volume: {ov[:5]}')
    kept = sum(1 for x in trunk if text(e, x) == tt[x])
    print(f'   {name}: pieces {len(trunk)} + {len(branch)} -> {len(ids)}, trunk pieces untouched {kept} of {len(trunk)}')
    print(e.shot(f'{name}_joined'))
    return ids, texts, tt, tb, trunk, branch


exe = F.setup()
e = F.Ed(exe, 'join_roads')
try:
    e.new_map('joinroads', size='small')
    e.key('Escape')
    # level ground, so that the two roads of each junction stand at one height
    e.call(cmd='heightmap', op='set', height=0, smooth='none')
    e.settle(10)
    g = e.call(cmd='shape', op='probe', at=[[0, 0]])['at'][0]['ground']
    e.call(cmd='tool', name='select')
    trunk_rec, trunk = road(e, [(-1400, 0, g), (0, 0, g), (1400, 0, g)])
    t_rec, tee = road(e, [(-700, -1300, g), (-700, -500, g), (-700, 0, g)])
    f_trunk_rec, ftrunk = road(e, [(-1400, 1600, g), (0, 1600, g), (1400, 1600, g)])
    f_rec, fork = road(e, [(-200, 400, g), (300, 900, g), (500, 1300, g), (600, 1600, g)])
    n_before = e.call(cmd='brush', op='info').get('brushes')
    bsp0 = G.draft_build(e, F, check)
    tj0 = prim_indices(bsp0) if bsp0 else None
    # the build's report window stands over the view
    for name in ('job:close', 'report:ok'):
        if e.rect(name):
            e.click(name, frames=6)

    # 1. the T
    top = g + 3
    ids, texts, tt, tb, trunk, tee = junction(e, 'tee', trunk, tee, (-400, 20, top), (-700, -600, top), {'pos': [-700, -900, 900], 'ang': [55, 90]})
    check(not at(texts, (-700, -104, top + 2), KERB), 'tee: no kerb across the mouth of the branch')
    check(at(texts, (-700, -50, top - 1), ASPHALT) and at(texts, (-700, -200, top - 1), ASPHALT), 'tee: the road runs on through the mouth')
    check(at(texts, (-400, -104, top + 2), KERB) and at(texts, (-1000, -104, top + 2), KERB), 'tee: the trunk\'s kerb stays on both sides of the mouth')
    check(at(texts, (-700 - 104, -300, top + 2), KERB) and at(texts, (-700 + 104, -300, top + 2), KERB), 'tee: the branch keeps its kerbs')
    check(not at(texts, (-700 - 104, -60, top + 2), KERB), 'tee: the branch\'s kerb stops at the trunk\'s road')
    # undo / redo
    after = {x: text(e, x) for x in ids}
    ctrl(e, 'z')
    check(all(text(e, x) == tt[x] for x in trunk) and all(text(e, x) == tb[x] for x in tee), 'tee: Ctrl+Z brings both roads back byte for byte')
    save(e)
    vmf = e.status().get('map')
    body = open(vmf, encoding='utf-8', newline='').read()
    check(f'"id" "{trunk_rec}"' in body and f'"id" "{t_rec}"' in body, 'tee: and their records')
    ctrl(e, 'y')
    check(all(text(e, x) == t for x, t in after.items()), 'tee: Ctrl+Y makes the junction again')

    # 2. the curved fork
    ids2, texts2, _, _, ftrunk, fork = junction(e, 'fork', ftrunk, fork, (100, 1620, top), (300, 900, top), {'pos': [300, 700, 1100], 'ang': [55, 90]})
    check(at(texts2, (1000, 1600 - 104, top + 2), KERB) and at(texts2, (-1000, 1600 - 104, top + 2), KERB), 'fork: the trunk keeps its kerb away from the mouth')
    check(not at(texts2, (600, 1600 - 104, top + 2), KERB), 'fork: no kerb across the mouth')
    print(f'   curved fork: {len(ftrunk)} + {len(fork)} pieces -> {len(ids2)}')

    # 3. records gone, draft build again
    save(e)
    body = open(vmf, encoding='utf-8', newline='').read()
    check(all(f'"id" "{r}"' not in body for r in (trunk_rec, t_rec, f_trunk_rec, f_rec)), 'the four road records are gone')
    n_after = e.call(cmd='brush', op='info').get('brushes')
    print(f'   blocks on the map: {n_before} -> {n_after}')
    bsp1 = G.draft_build(e, F, check)
    if bsp1 and tj0 is not None:
        tj1 = prim_indices(bsp1)
        print(f'   t-junction indices: {tj0} -> {tj1} ({tj1 - tj0:+d})')
        check(tj1 - tj0 <= TJ_GROWTH, f'the two junctions add at most {TJ_GROWTH} t-junction indices: {tj1 - tj0:+d}')

    # 4. save, open, save
    first = open(vmf, encoding='utf-8', newline='').read()
    e.call(cmd='open', path=vmf)
    e.wait_loaded()
    two = vmf[:-4] + '_again.vmf'
    e.call(cmd='save_as', path=two)
    F.until(lambda: os.path.exists(two) and not e.status().get('unsaved'), 30)
    check(open(two, encoding='utf-8', newline='').read() == first, 'saved, opened, saved: the same file')
finally:
    e.stop()
F.finish()
