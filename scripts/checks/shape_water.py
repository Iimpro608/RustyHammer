"""Water and level ground by points, by real input on a fresh map.
  1. a river: «Река по точкам», five clicks along an S, Enter. The water covers the band (area within a few
     percent), no water shows outside the banks, the bed is under the level all along the line, one undo step;
  2. the river selected: a point dragged, the river rebuilt as one more undo step, the old bed filled back;
     its card's bank and the keys after it; a stretch of the bank painted by hand with «Красить» keeps that paint
     when a point is dragged, with Ctrl+Z and Ctrl+Y, and after saving and reopening; the river's own bank
     paint goes with the river;
  3. a lake: six clicks round, a click on the first point closes it; covered as the river;
  4. a level patch: five corners, Enter; the ground inside within 2 units of one height;
  5. saved, reopened: the same water and records, no bar of block tools over the points of the river or the
     lake, a point of each dragged rebuilds it as one undo step; a draft compile (vbsp++) of the saved map has no
     leak and no editor keys.
Shots from above and from a low camera at the bank. usage: shape_water.py   env TER_EXE, SHAPE_PORT"""
import math
import time, os, re, shutil, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbshape')
os.environ.setdefault('TER_PORT', os.environ.get('SHAPE_PORT', '27893'))
os.environ.setdefault('TER_EXE', SB + '/shapetarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'shape_water'


def info(e):
    return e.call(cmd='shape', op='info')


def steps(e):
    return e.call(cmd='status').get('undo', 0)


def ctrl_to(e, n, key):
    """Ctrl and a key with the mouse left where it is, then the undo count by the clock."""
    e.inp({'key_down': 'Control'}, {'key': key}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 20 and steps(e) != n:
        time.sleep(0.2)
    e.settle(6)
    return steps(e)


def wait_steps(e, n0, want=1, t=20):
    t0 = time.time()
    while time.time() - t0 < t and steps(e) < n0 + want:
        e.settle(3)
    return steps(e) - n0


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            r = e.rect('report:ok')
            if r:
                e.click('report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def grid(bbox, g):
    out = []
    y = bbox[1] - 200
    while y < bbox[3] + 200:
        x = bbox[0] - 200
        while x < bbox[2] + 200:
            out.append([x, y])
            x += g
        y += g
    return out


def cover(e, name):
    """The selected thing's outline against the water and ground found at a grid of points."""
    s = info(e)['sel']
    pr = e.call(cmd='shape', op='probe', at=[[0, 0]])
    bb = pr['bbox']
    pts = grid(bb, 24.0)
    res = []
    for k in range(0, len(pts), 400):
        got = e.call(cmd='shape', op='probe', at=pts[k:k + 400])['at']
        for q, r in zip(pts[k:k + 400], got):
            r['p'] = [round(q[0]), round(q[1])]
        res += got
    level = info(e)['report'].get('level')
    margin = info(e)['report'].get('margin') or 64
    inside = [r for r in res if r['s'] is not None and r['s'] > 12]
    wet = [r for r in inside if r['water'] is not None and r['ground'] is not None and r['ground'] < r['water'] - 0.5]
    # water seen outside: a water top over ground lower than it, further out than the shore's slack
    # only as far as this body's pieces reach under the banks: further out may be another body (the lake)
    near = margin + 48
    res = [r for r in res if r['s'] is None or r['s'] > -near]
    out_seen = [r for r in res if r['s'] is not None and r['s'] < -24 and r['water'] is not None and r['ground'] is not None and r['ground'] < r['water'] - 0.5]
    outside = [r for r in res if r['s'] is not None and r['s'] < -24]
    # the water seen: a water top over lower ground, anywhere
    a_wet = sum(1 for r in res if r['water'] is not None and r['ground'] is not None and r['ground'] < r['water'] - 0.5) * 24 * 24
    if out_seen:
        print('   seen outside, first:', [(r.get('at') or r.get('p'), round(r['s']), round(r['ground'], 1), r['water']) for r in out_seen[:6]], list(out_seen[0].keys()))
    print(f'   {name}: level {level}, margin {margin}, outline area {pr["area"]:.0f}, inside probes {len(inside)} wet {len(wet)}, '
          f'water seen outside {len(out_seen)} of {len(outside)}')
    check(len(inside) > 50 and len(wet) >= 0.97 * len(inside), f'{name}: water covers the outline ({len(wet)}/{len(inside)})')
    check(len(out_seen) <= 0.003 * max(1, len(outside)) + 2, f'{name}: no water shows outside the banks ({len(out_seen)})')
    check(abs(a_wet - pr['area']) <= 0.06 * pr['area'], f'{name}: water seen over {a_wet:.0f}, within a few percent of the outline {pr["area"]:.0f}')
    return s, level


def bed_under(e, s, level, name):
    pts = s['pts']
    line = []
    for a, b in zip(pts, pts[1:]):
        for k in range(1 if a is pts[0] else 0, 12):
            f = k / 12
            line.append([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f])
    r = e.call(cmd='shape', op='probe', at=line)['at']
    dry = [p for p in r if p['ground'] is None or p['ground'] > level - 8]
    check(not dry, f'{name}: the bed is under the water along the whole line ({len(line) - len(dry)}/{len(line)})')


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='реки', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def arm(what):
        e.call(cmd='shape', op='arm', what=what)
        e.settle(4)

    def top(c, h=4200):
        e.call(cmd='camera', pos=[c[0], c[1], h], ang=[89.9, 90])
        e.settle(12)

        def at(sx, sy):
            for _ in range(6):
                e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = info(e).get('cur')
                if p is not None:
                    return p
                e.settle(4)
            raise RuntimeError('no ground under the cursor')
        # below the middle: the drawing card hangs from the top of the view and reaches past it
        a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 120)
        m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 120], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 120]]
        det = m[0][0] * m[1][1] - m[0][1] * m[1][0]
        return lambda p: [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                          cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def clicks(s, pts):
        for p in pts:
            q = s(p)
            e.inp({'move': q}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 550}, frames=3)

    def low(name, c, yaw=0, back=900):
        a = math.radians(yaw)
        e.call(cmd='camera', pos=[c[0] - back * math.cos(a), c[1] - back * math.sin(a), 160], ang=[10, yaw])
        e.settle(20)
        return e.shot(name)

    # 1: a river
    R = [(-1800, -300), (-900, 400), (0, -200), (900, 350), (1700, -100)]
    # the ground's paint across the river's line at its fourth point, before there is a river
    COL = [(R[3][0], y) for y in range(-1400, 1801, 20)]
    PRE = e.call(cmd='heightmap', op='paint', at=[list(q) for q in COL])['paint']
    arm('water')
    # the river's top view a little north of its middle: the drawing card covers the upper third
    RC = (0, 350)
    s = top(RC)
    clicks(s, R + [(1500, 700)])
    check(len(info(e)['pts']) == 6, 'river: a sixth click adds a point')
    e.key('Backspace', frames=6)
    i = info(e)
    check(len(i['pts']) == 5, f'river: five points taken ({len(i["pts"])})')
    check(len(i['labels']) == 4 and all(re.match(r'^\d+(\.\d)? м$', t[1]) for t in i['labels']), f'river: segment lengths shown ({[t[1] for t in i["labels"]]})')
    exp = [math.dist(a, b) for a, b in zip(R, R[1:])]
    check(all(abs(a - b) < 80 for a, b in zip(i['lengths'], exp)), f'river: lengths {[round(x) for x in i["lengths"]]} as clicked {[round(x) for x in exp]}')
    e.shot('river_drawing')
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0) == 1, 'river: Enter makes it as one undo step')
    e.settle(10)
    i = info(e)
    print('   report', {k: (i['report'] or {}).get(k) for k in ('made', 'level', 'margin', 'moved', 'painted', 'area', 'warn')})
    print('   last', i.get('last'))
    check(i['sel'] is not None and (i['report'] or {}).get('made', 0) > 5, f'river: water made and selected ({i["report"].get("made")} pieces)')
    e.shot('river_top')
    sel, level = cover(e, 'river')
    bed_under(e, sel, level, 'river')
    low('river_low', (0, -200), yaw=90, back=1100)
    low('river_low2', (-900, 400), yaw=0, back=900)

    # 2: a point dragged on the selected river
    s = s0 = top(RC)
    u = e.ui().get('rects') or {}
    check(not any(k.startswith('bar:') for k in u), f'river selected: no bar of block tools over its points ({sorted(k for k in u if k.startswith("bar:"))})')
    p2 = sel['pts'][2]
    n0 = steps(e)
    e.inp({'move': s(p2)}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s((p2[0] + 0, p2[1] - 500)), 'ms': 500}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    check(wait_steps(e, n0) == 1, 'river: a dragged point rebuilds it as one undo step')
    e.settle(8)
    i = info(e)
    moved = i['sel'] and abs(i['sel']['pts'][2][1] - (p2[1] - 500)) < 70
    check(bool(moved), f'river: the record keeps the moved point ({i["sel"] and i["sel"]["pts"][2]})')
    old = e.call(cmd='shape', op='probe', at=[[p2[0], p2[1]]])['at'][0]
    check(old['water'] is None and old['ground'] is not None and old['ground'] > level - 2, f'river: the old bed is ground again where the point was ({old})')
    sel, level = cover(e, 'river moved')
    bed_under(e, sel, level, 'river moved')
    e.shot('river_moved_top')
    low('river_moved_low', (0, -500), yaw=90, back=1100)
    # 2b: the river's own card: plain words, its width / depth / bank, «Править точки»
    e.call(cmd='camera', pos=[RC[0], RC[1], 4200], ang=[89.9, 90])
    e.settle(10)
    u = e.ui().get('rects') or {}
    check(all(k in u for k in ('shape:width', 'shape:depth', 'shape:bank:0', 'shape:level', 'shape:points')), f'river card: its own controls ({sorted(k for k in u if k.startswith("shape:"))})')
    bank0 = (info(e).get('sel') or {}).get('bank')
    n0 = steps(e)
    e.click('shape:bank:0', frames=8)
    check(wait_steps(e, n0) == 1, 'river card: «пологий» bank rebuilds as one undo step')
    e.settle(6)
    # the keys right after a card button, the mouse still resting on it
    check(ctrl_to(e, n0, 'z') == n0 and (info(e).get('sel') or {}).get('bank') == bank0, f'river card: Ctrl+Z over «пологий» undoes it (bank {(info(e).get("sel") or {}).get("bank")}, was {bank0})')
    check(ctrl_to(e, n0 + 1, 'y') == n0 + 1 and (info(e).get('sel') or {}).get('bank') == 0, f'river card: Ctrl+Y over «пологий» brings it back (bank {(info(e).get("sel") or {}).get("bank")})')

    # 2c: a stretch of the bank painted by hand keeps that paint when the river rebuilds; the river's own bank
    # paint goes with the river
    paint = lambda pts: e.call(cmd='heightmap', op='paint', at=[list(q[:2]) for q in pts])['paint']
    same_p = lambda a, b: a is not None and b is not None and a[0].lower() == b[0].lower() and abs(a[1] - b[1]) <= 1.5
    water_at = lambda pts: [x['water'] for x in e.call(cmd='shape', op='probe', at=[list(q[:2]) for q in pts])['at']]
    X3 = info(e)['sel']['pts'][3][:2]

    def bank_y(sign):
        """Where the river's own paint ends beside the water on one side, across its fourth point: the farthest
        spot whose blend is not what the ground had before the river (the river also swaps a whole square's
        material, so only the blend tells where its bank is)."""
        pc, wt = paint(COL), water_at(COL)
        out = [COL[k][1] for k in range(len(COL)) if wt[k] is None and pc[k] and PRE[k] and abs(pc[k][1] - PRE[k][1]) > 1.5 and (COL[k][1] - X3[1]) * sign > 0]
        return (max(out) if sign > 0 else min(out)) if out else None, len(out)

    up0, n_up = bank_y(1)
    dn0, n_dn = bank_y(-1)
    check(up0 is not None and dn0 is not None, f'river: its own paint on both banks at point 3 ({n_up} and {n_dn} spots, out to {up0} / {dn0})')
    hb = (X3[0], (up0 or X3[1] + 400) - 40)
    G = [(hb[0] + dx, hb[1] + dy) for dx in range(-160, 161, 40) for dy in (-40, 0, 40)]
    P0 = paint(G)
    e.call(cmd='select', clear=True)
    e.key('Escape', frames=4)
    e.click('tool:Земля', frames=8)
    if not e.rect('tool:Красить') and e.rect('group:more:ground'):
        e.click('group:more:ground', frames=6)
    e.click('tool:Красить', frames=8)
    e.call(cmd='camera', pos=[RC[0], RC[1], 4200], ang=[89.9, 90])
    e.settle(12)
    s = s0
    hand = []
    for sw in ('paint:swatch:1', 'paint:swatch:0', 'paint:swatch:2'):
        if not e.rect(sw):
            continue
        e.click(sw, frames=4)
        for k in range(3):
            a, b = s0((hb[0] - 180, hb[1] + 30 * (k - 1))), s0((hb[0] + 180, hb[1] + 30 * (k - 1)))
            e.inp({'move': a}, {'sleep': 120}, {'press': 'left'},
                  *[x for j in range(1, 13) for x in ({'move': [a[0] + (b[0] - a[0]) * j / 12, a[1] + (b[1] - a[1]) * j / 12]}, {'sleep': 60})],
                  {'release': 'left'}, {'sleep': 250}, frames=4)
        e.settle(6)
        HP = paint(G)
        wt = water_at(G)
        hand = [k for k in range(len(G)) if wt[k] is None and not same_p(HP[k], P0[k])]
        if len(hand) >= 4:
            break
    check(len(hand) >= 4, f'bank painted by hand with «Красить»: {len(hand)} of {len(G)} spots changed')
    e.shot('bank_hand_painted')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
    e.call(cmd='select', clear=True)
    e.settle(4)
    # the river selected by a click on its water, then point 3 dragged away from the painted bank
    e.inp({'move': s0(X3)}, {'sleep': 150}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(8)
    check(info(e)['sel'] is not None and len(info(e)['sel']['pts']) == 5, 'river selected again by a click on its water')

    def hand_kept(name):
        now = paint(G)
        bad = [(G[k], HP[k], now[k]) for k in hand if not same_p(now[k], HP[k])]
        check(hand and not bad, f'{name}: the bank painted by hand keeps its paint ({len(hand) - len(bad)} of {len(hand)}; {bad[:2]})')

    # a square painted by hand is the user's as a whole: the river's own paint is looked at across it further
    # downstream, in squares the brush did not reach
    FCOL = [(X3[0] + 550, y) for y in range(-1400, 1801, 20)]

    if info(e)['sel'] is not None:
        p3 = info(e)['sel']['pts'][3]
        q = (info(e).get('pts_px') or [None] * 5)[3] or s0(p3)
        B, FB = paint(COL), paint(FCOL)
        n0 = steps(e)
        e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s0((p3[0], p3[1] - 250)), 'ms': 500}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        check(wait_steps(e, n0) == 1, 'painted bank: the dragged point rebuilds the river as one undo step')
        e.settle(8)
        hand_kept('river moved')
        M, FM = paint(COL), paint(FCOL)
        moved_p = [FCOL[k][1] for k in range(len(FCOL)) if not same_p(FB[k], FM[k])]
        check(len(moved_p) >= 2, f'river moved: its own paint went with it downstream ({len(moved_p)} spots repainted, {moved_p[:6]})')
        e.shot('bank_hand_moved')
        ctrl_to(e, n0, 'z')
        hand_kept('Ctrl+Z')
        U = paint(COL) + paint(FCOL)
        diff = [k for k in range(len(U)) if not same_p(U[k], (B + FB)[k])]
        check(not diff, f'Ctrl+Z: the paint across the river is back as it was ({len(diff)} spots differ, {[((B + FB)[k], U[k]) for k in diff[:3]]})')
        ctrl_to(e, n0 + 1, 'y')
        hand_kept('Ctrl+Y')
        Y = paint(COL) + paint(FCOL)
        diff = [k for k in range(len(Y)) if not same_p(Y[k], (M + FM)[k])]
        check(not diff, f'Ctrl+Y: the paint across the river is as after the move ({len(diff)} spots differ, {diff[:6]})')
    check((info(e).get('sel') or {}).get('bank') == 0, f'river card: the record keeps the bank ({(info(e).get("sel") or {}).get("bank")})')
    sel, level = cover(e, 'river gentle bank')
    e.shot('river_card')
    e.click('shape:points', frames=10)
    e.settle(10)
    e.shot('river_points_view')
    e.call(cmd='select', clear=True)
    e.inp({'key': 'Escape'}, frames=4)

    # 3: a lake, closed by a click on its first point
    L0 = (200, 1350)
    L = [(L0[0] + 600 * math.cos(a), L0[1] + 420 * math.sin(a)) for a in [k * math.tau / 6 + 0.3 for k in range(6)]]
    arm('water')
    # as for the river: its upper points clear of the drawing card
    s = top((L0[0], L0[1] + 250), 3400)
    n0 = steps(e)
    clicks(s, L + [L[0]])
    check(wait_steps(e, n0) == 1, 'lake: a click on the first point closes and makes it')
    e.settle(8)
    i = info(e)
    check(i['sel'] is not None and i['sel']['closed'], 'lake: closed outline kept')
    e.shot('lake_top')
    cover(e, 'lake')
    low('lake_low', L0, yaw=0, back=1000)
    # «Удалить воду» from the lake's card, then the keys with the mouse left where the button was
    e.call(cmd='camera', pos=[L0[0], L0[1], 3400], ang=[89.9, 90])
    e.settle(10)
    blocks = lambda: e.call(cmd='brush', op='info').get('brushes')
    B0 = blocks()
    n0 = steps(e)
    if e.rect('water:delete'):
        e.click('water:delete', frames=8)
        check(wait_steps(e, n0) == 1 and blocks() < B0, f'lake card: «Удалить воду» is one undo step ({B0 - blocks()} blocks gone)')
        check(ctrl_to(e, n0, 'z') == n0 and blocks() == B0, f'lake card: Ctrl+Z where the button was brings the lake back ({blocks()} of {B0} blocks)')
        check(ctrl_to(e, n0 + 1, 'y') == n0 + 1 and blocks() < B0, 'lake card: Ctrl+Y takes it away again')
        check(ctrl_to(e, n0, 'z') == n0 and blocks() == B0, 'lake card: Ctrl+Z again, the lake back for the rest')
    else:
        check(False, f'lake card: «Удалить воду» shown ({sorted(k for k in (e.ui().get("rects") or {}) if k.startswith(("water:", "shape:")))})')
    e.call(cmd='select', clear=True)

    # 4: a level patch on the slope the river left
    F0 = (-1100, -1300)
    # a hill first, so there is something to level
    e.call(cmd='select', clear=True)
    e.key('Escape', frames=4)
    e.click('tool:Земля', frames=8)
    if e.rect('tool:Лепить'):
        e.click('tool:Лепить', frames=8)
    e.call(cmd='camera', pos=[F0[0], F0[1], 3400], ang=[89.9, 90])
    e.settle(12)
    if e.rect('terrain:brush:raise'):
        e.click('terrain:brush:raise', frames=4)
    for k in range(5):
        e.inp({'move': [cx - 60, cy - 40 + 20 * k]}, {'sleep': 120}, {'press': 'left'},
              *[x for j in range(1, 10) for x in ({'move': [cx - 60 + 14 * j, cy - 40 + 20 * k]}, {'sleep': 100})],
              {'release': 'left'}, {'sleep': 200}, frames=4)
    e.inp({'key': 'Escape'}, frames=4)
    e.inp({'key': 'Escape'}, frames=4)
    F = [(F0[0] - 400, F0[1] - 300), (F0[0] + 350, F0[1] - 350), (F0[0] + 450, F0[1] + 250), (F0[0] - 100, F0[1] + 400), (F0[0] - 450, F0[1] + 100)]
    arm('flat')
    s = top(F0, 3400)
    clicks(s, F)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0) == 1, 'level patch: Enter makes it as one undo step')
    e.settle(6)
    rep = info(e)['report']
    z = rep.get('level')
    inner = [[F0[0] + dx, F0[1] + dy] for dx in range(-250, 260, 50) for dy in range(-200, 210, 50)]
    g = [p['ground'] for p in e.call(cmd='shape', op='probe', at=inner)['at']]
    off = [x for x in g if x is None or abs(x - z) > 2.0]
    check(z is not None and not off, f'level patch: ground inside at {z} (off: {len(off)} of {len(g)})')
    check((rep.get('moved') or 0) > 20, f'level patch: the hill was levelled ({rep.get("moved")} vertices moved)')
    e.shot('flat_top')
    low('flat_low', F0, yaw=45, back=900)

    # 4b: a fence along four points with two corners, finished by a double click
    def fences():
        return [p for p in e.call(cmd='house', op='info')['parts'] if p.get('kind') == 'fence']
    C0 = (1300, -1300)
    K = [(C0[0] - 500, C0[1] - 300), (C0[0] + 100, C0[1] - 350), (C0[0] + 350, C0[1] + 150), (C0[0] - 200, C0[1] + 400)]
    f0 = len(fences())
    arm('fence')
    s = top(C0, 3400)
    clicks(s, K)
    n0 = steps(e)
    q = s(K[-1])
    e.inp({'move': q}, {'sleep': 80}, {'click': 'left'}, {'sleep': 80}, {'click': 'left'}, {'sleep': 300}, frames=6)
    check(wait_steps(e, n0) == 1, 'fence: a double click builds it as one undo step')
    e.settle(6)
    fs = fences()
    check(len(fs) - f0 == 3, f'fence: three runs, one per segment ({len(fs) - f0})')
    ends = [tuple(round(v) for v in x['a']) for x in fs[f0:]] + [tuple(round(v) for v in x['b']) for x in fs[f0:]]
    corner = [k for k in K[1:3] if sum(1 for p in ends if math.dist(p, k) < 40) == 2]
    check(len(corner) == 2, f'fence: the runs meet at both corners ({len(corner)})')
    e.shot('fence_top')
    low('fence_low', C0, yaw=60, back=900)

    # 4b: plants inside an outline (an L, so the cut-out corner must stay empty)
    P0 = (1350, 1300)
    PL = [(P0[0] - 450, P0[1] - 400), (P0[0] + 450, P0[1] - 400), (P0[0] + 450, P0[1]), (P0[0], P0[1]), (P0[0], P0[1] + 400), (P0[0] - 450, P0[1] + 400)]

    def inside(p, poly):
        c = False
        for k in range(len(poly)):
            a, b = poly[k], poly[k - 1]
            if (a[1] > p[1]) != (b[1] > p[1]) and p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]:
                c = not c
        return c
    e.key('Escape', frames=4)
    if not e.rect('tool:Растения'):
        e.click('group:things', frames=6)
    e.click('tool:Растения', frames=8)
    e.click('foliage:populate', frames=8)
    e.click('populate:area:outline', frames=8)
    check(bool(info(e).get('armed')), 'plants: «По точкам» in «Заселить» starts the outline')
    s = top(P0, 3400)
    clicks(s, PL)
    q = s(PL[0])
    e.inp({'move': q}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 400}, frames=6)
    t0 = time.time()
    pv = {}
    while time.time() - t0 < 60:
        pv = e.call(cmd='populate', op='items')
        if pv.get('state') == 'ready' and pv.get('items') is not None:
            break
        e.settle(10)
    its = pv.get('items') or []
    out = [x for x in its if not inside((x[1], x[2]), PL)]
    notch = [x for x in its if x[1] > P0[0] + 40 and x[2] > P0[1] + 40]
    check(len(its) >= 3 and not out and not notch, f'plants: {len(its)} planned, all inside the outline (outside: {len(out)}, in the cut-out: {len(notch)})')
    e.shot('plants_top')
    if e.rect('populate:close'):
        e.click('populate:close', frames=6)

    # 5: save, reopen, compile
    before = e.call(cmd='water', op='info')
    rec_n = open(vmf, encoding='utf-8').read().count('"rh_shape"') if os.path.exists(vmf) else 0
    save(e)
    text = open(vmf, encoding='utf-8').read()
    check(text.count('"rh_shape"') == 2, f'saved: two records in the file ({text.count(chr(34) + "rh_shape" + chr(34))})')
    e.call(cmd='open', path=vmf, force=True)
    e.opened()
    # select the river again by its first piece and check it reads back
    rid = [int(x) for x in re.findall(r'"rh_ids" "(\d+);', text)]
    # as a click on the water does: the whole body
    e.call(cmd='water', op='select', brush=rid[0])
    e.settle(6)
    i = info(e)
    check(i['sel'] is not None and len(i['sel']['pts']) == 5, f'reopened: the river shows its five points ({i["sel"] and len(i["sel"]["pts"])})')
    low('river_reopened_low', (0, -500), yaw=90, back=1100)
    # after reopening the ground under the river is not known any more: a moved point fills the old bed back
    if i['sel']:
        p1 = i['sel']['pts'][1]
        e.call(cmd="camera", pos=[RC[0], RC[1], 4200], ang=[89.9, 90])
        e.settle(12)
        s = s0
        n0 = steps(e)
        e.inp({'move': s(p1)}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s((p1[0], p1[1] + 800)), 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        check(wait_steps(e, n0) == 1, 'reopened: a dragged point rebuilds the river as one undo step')
        e.settle(8)
        was = e.call(cmd='shape', op='probe', at=[[p1[0], p1[1]]])['at'][0]
        check(was['water'] is None and was['ground'] is not None and was['ground'] > -8, f'reopened: the old bed is filled where the point was ({was})')
        hand_kept('reopened and dragged')
        u = e.ui().get('rects') or {}
        check(not any(k.startswith('bar:') for k in u), f'reopened river: no bar of block tools over its points ({sorted(k for k in u if k.startswith("bar:"))})')
        cover(e, 'river after reopening')
        e.shot('river_reopened_moved_top')
    # the lake after reopening: a click on its water takes the lake alone (the moved river may touch it), and a
    # point dragged outwards rebuilds it. The screen mapping is taken while the river is still selected.
    s = top(L0, 3400)
    e.call(cmd='select', clear=True)
    e.settle(6)
    e.inp({'move': s(L0)}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(8)
    i = info(e)
    check(i['sel'] is not None and i['sel']['closed'] and len(i['sel']['pts']) == 6, f'reopened: the lake shows its six points ({i["sel"] and len(i["sel"]["pts"])})')
    if i['sel'] and i['sel']['closed']:
        i = info(e)
        u = e.ui().get('rects') or {}
        check(not any(k.startswith('bar:') for k in u), f'reopened lake: no bar of block tools over its points ({sorted(k for k in u if k.startswith("bar:"))})')
        p0 = i['sel']['pts'][0]
        to = (L0[0] + (p0[0] - L0[0]) * 1.4, L0[1] + (p0[1] - L0[1]) * 1.4)
        q = (i.get('pts_px') or [None])[0] or s(p0)
        n0 = steps(e)
        e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s(to), 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        check(wait_steps(e, n0) == 1, 'reopened lake: a dragged point rebuilds it as one undo step')
        e.settle(8)
        q = (info(e)['sel'] or {}).get('pts', [None])[0]
        check(bool(q) and math.dist(q[:2], to) < 40, f'reopened lake: the record keeps the moved point ({q}, wanted {to})')
        cover(e, 'lake after reopening')
        e.shot('lake_reopened_moved_top')
finally:
    e.stop()

# draft compile of the saved map
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/shape_water.vmf'
# what the editor's build does to the text first: the shape records stay out (shape::strip_records)
src = open(vmf, encoding='utf-8', newline='').read()
blocks = re.split(r'(?m)^(?=entity\r?$)', src)
kept = [b for b in blocks if not (b.startswith('entity') and '"rh_shape"' in re.split(r'(?m)^}\r?$', b, maxsplit=1)[0])]
open(out, 'w', encoding='utf-8', newline='').write(''.join(kept))
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '6', '-game', str(H.HAMMER_GAME), out], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
open(cdir + '/vbsp.txt', 'w', encoding='utf-8').write(log)
bad = [ln.strip() for ln in log.splitlines() if re.search(r'LEAK|leaked|Brush \d+: |invalid|Bad |mixed face|MAX_MAP|outside world|Error', ln)]
check(r.returncode == 0 and os.path.exists(out[:-4] + '.bsp'), f'draft compile: vbsp++ exit {r.returncode}, bsp made')
check(not bad, f'draft compile: no leak or bad brush ({bad[:5]})')
if os.path.exists(out[:-4] + '.bsp'):
    import struct
    b = open(out[:-4] + '.bsp', 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8:16])
    ents = b[ofs:ofs + ln].decode('latin1')
    check('rh_shape' not in ents and 'rh_pts' not in ents, 'draft compile: no editor keys in the map')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
