"""«Штамп», «Площадка», «Размыть» and «Склон» through real input on an open field of Вдовье поле: each a single
undo step that only moves existing vertices; the stamp is seen before the click and turns with R; undoing it all
gives the file back byte for byte. Heights are read back from the saved map."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't7s'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
C = (7968.0, -4950.0)
P1, P2, P3, P4, P5 = (7700.0, -5300.0), (8250.0, -5300.0), (7700.0, -4600.0), (8250.0, -4600.0), (8750.0, -4600.0)
B = (7250.0, -5300.0)


def verts(path):
    """[(x, y, z)] of every terrain vertex, and per face its grid, for roughness."""
    text = open(path, encoding='utf-8').read()
    grids = []
    for m in re.finditer(r'\n\t\tside\n\t\t\{\n(.*?)\n\t\t\}\n', text, re.S):
        s = m.group(1)
        if 'dispinfo' in s:
            p = T.Patch(s)
            grids.append((p.n, [v for row in p.pos for v in row]))
    return grids


def near(grids, x, y, r):
    return [v for n, vs in grids for v in vs if math.hypot(v[0] - x, v[1] - y) < r]


def rough(grids, x, y, r):
    out = []
    for n, vs in grids:
        for k, v in enumerate(vs):
            i, j = divmod(k, n)
            if 0 < i < n - 1 and 0 < j < n - 1 and math.hypot(v[0] - x, v[1] - y) < r:
                m = sum(vs[(i + a) * n + j + b][2] for a in (-1, 0, 1) for b in (-1, 0, 1)) / 9
                out.append(abs(v[2] - m))
    return sum(out) / max(len(out), 1)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    v = e.rect('view') or [88, 38, 1228, 873]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    tr = T.Terrain(VMF)
    disp0 = open(VMF, encoding='utf-8').read().count('dispinfo')
    e.call(cmd='camera', pos=[C[0], C[1], tr.height(*C) + 2300], ang=[89.9, 90])
    e.settle(20)
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)

    def at(sx, sy):
        e.inp({'move': [sx + 1, sy]}, {'move': [sx, sy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    # screen <-> map from three hovers (the camera looks straight down)
    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        dx, dy = p[0] - a0[0], p[1] - a0[1]
        return [cx + (m[1][1] * dx - m[0][1] * dy) / det, cy + (-m[1][0] * dx + m[0][0] * dy) / det]

    def hover(p):
        s = scr(p)
        got = at(*s)
        assert got and math.hypot(got[0] - p[0], got[1] - p[1]) < 24, (p, got)
        return got

    def click(p):
        s = scr(p)
        u0 = e.call(cmd='status')['undo']
        e.call(cmd='input', steps=[{'move': s}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'release': 'left'}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(8)
        return e.call(cmd='status')['undo'] - u0

    def stroke(pts, hold=2):
        steps = [{'move': scr(pts[0])}, {'wait': 2}, {'press': 'left'}, {'sleep': hold * 1000 // 60}]
        for a, b in zip(pts, pts[1:]):
            for k in range(1, 13):
                f = k / 12
                steps += [{'move': scr((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f))}, {'sleep': hold * 1000 // 60}]
        steps += [{'release': 'left'}]
        u0 = e.call(cmd='status')['undo']
        e.call(cmd='input', steps=steps)
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(8)
        return e.call(cmd='status')['undo'] - u0

    def low(name, p, yaw=0, dist=900, up=220, pitch=10):
        z = tr.height(*p)
        e.call(cmd='camera', pos=[p[0] - dist * math.cos(math.radians(yaw)), p[1] - dist * math.sin(math.radians(yaw)), z + up], ang=[pitch, yaw])
        e.settle(25)
        print(e.shot(name))
        e.call(cmd='camera', pos=[C[0], C[1], tr.height(*C) + 2300], ang=[89.9, 90])
        e.settle(15)

    # «Штамп»: a hill, seen before the click, turned with R
    e.click('terrain:brush:stamp')
    rects = e.ui()['rects']
    check(all(f'terrain:stamp:{s}' in rects for s in ('hill', 'mound', 'pit', 'crater', 'ditch')), 'five stamp shapes on the card')
    g0 = verts(VMF)
    hover(P1)
    e.key('r')
    tt = e.ui()['terrain_tool']
    check(tt['stamp'] == 'hill' and tt['stamp_yaw'] == 45 and e.ui().get('tool') == 'Terrain', f'R turns the stamp ({tt["stamp_yaw"]}°) and does not open the ruler')
    hover(P1)
    print(e.shot('stamp_ghost'))
    r, h = tt['radius'], tt['radius'] * 0.35 * tt['strength'] / 35
    z1 = tr.height(*P1)
    # a barrel on the hill's flank rides up with it, in the same undo step
    barrel = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[P1[0] + 60, P1[1], z1 + 60], ground=True)['id']
    bz0 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    check(click(P1) == 1, 'hill: one undo step, the barrel on it included')
    bz1 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    check(bz1 > bz0 + 10, f'the barrel rode up with the hill: {bz0:.1f} -> {bz1:.1f}')
    sh = e.call(cmd='disp', op='shapes')
    check(sh['stamps'] == 1 and sh['moved'] > 20, f'hill moved {sh["moved"]} vertices')

    # a ditch turned a quarter (R once more), and a crater
    e.click('terrain:stamp:ditch')
    hover(P2)
    e.key('r')
    check(e.ui()['terrain_tool']['stamp_yaw'] == 90, 'R again: 90°')
    hover(P2)
    print(e.shot('ditch_ghost'))
    check(click(P2) == 1, 'ditch: one undo step')
    e.click('terrain:stamp:crater')
    check(click(P3) == 1, 'crater: one undo step')
    save(e)
    g1 = verts(VMF)
    tr = T.Terrain(VMF)
    top = near(g1, *P1, 40)
    check(top and all(abs(v[2] - (z1 + h)) < 0.12 * h for v in top), f'hill top raised by about {h:.0f}: {[round(v[2] - z1) for v in top[:4]]}')
    far = [(v, w) for v, w in zip([v for _, vs in g0 for v in vs], [v for _, vs in g1 for v in vs]) if r * 1.05 < math.hypot(v[0] - P1[0], v[1] - P1[1]) < r * 1.6 and math.hypot(v[0] - P2[0], v[1] - P2[1]) > r * 1.05 and math.hypot(v[0] - P3[0], v[1] - P3[1]) > r * 1.05]
    check(far and all(abs(a[2] - b[2]) < 0.01 for a, b in far), f'ground past the stamps is as it was ({len(far)} vertices)')
    z2 = tr.height(P2[0] + 300, P2[1])
    along = [v for v in near(g1, P2[0], P2[1] + 0.5 * r, 24)]
    across = [v for v in near(g1, P2[0] + 0.5 * r, P2[1], 24)]
    base0 = {(round(v[0]), round(v[1])): v[2] for _, vs in g0 for v in vs}
    check(along and all(base0[(round(v[0]), round(v[1]))] - v[2] > 0.4 * h for v in along), 'the ditch runs north-south (turned 90°): dug along its axis')
    check(across and all(abs(base0[(round(v[0]), round(v[1]))] - v[2]) < 1 for v in across), 'and not across it')
    mid = near(g1, *P3, 40)
    rim = [v for v in near(g1, *P3, 0.86 * r) if math.hypot(v[0] - P3[0], v[1] - P3[1]) > 0.7 * r]
    check(mid and rim and all(base0[(round(v[0]), round(v[1]))] - v[2] > 0.6 * h for v in mid) and sum(v[2] - base0[(round(v[0]), round(v[1]))] for v in rim) / len(rim) > 0.15 * h, 'crater: a bowl with a raised rim')
    low('stamps_low', ((P1[0] + P2[0]) / 2, (P1[1] + P3[1]) / 2), yaw=90, dist=1300, up=420, pitch=16)

    # «Площадка»: from the hill's flank across its top; the ground there comes level with the flank
    e.click('terrain:brush:plateau')
    e.inp({'move': scr(P1)}, frames=2)
    e.inp({'wheel': -2}, frames=4)
    flank = (P1[0] + 0.45 * r, P1[1])
    fz = hover(flank)[2]
    check(stroke([flank, (P1[0] - 80, P1[1])]) == 1, 'plateau: one stroke, one undo step')
    save(e)
    g2 = verts(VMF)
    pr = e.ui()['terrain_tool']['radius']
    on = [v for v in near(g2, P1[0] + 0.45 * r / 2 - 40, P1[1], 400) if abs(v[1] - P1[1]) < pr * 0.45 and P1[0] - 80 <= v[0] <= flank[0]]
    check(len(on) > 10 and all(abs(v[2] - fz) < 2 for v in on), f'plateau: {len(on)} vertices level at {fz:.0f} (spread {max(v[2] for v in on) - min(v[2] for v in on):.2f})')
    low('plateau_low', P1, yaw=90)

    # «Размыть» against «Сгладить»: two hills made rough with a small «Шум», one blurred, one smoothed by the same
    # stroke; both lose the bumps, the blurred one keeps more of its height
    def rough_hill(p):
        e.click('terrain:brush:stamp')
        e.click('terrain:stamp:hill')
        e.inp({'move': scr(p)}, frames=2)
        click(p)
        save(e)
        top = sum(v[2] for v in near(verts(VMF), *p, 64)) / len(near(verts(VMF), *p, 64))
        e.click('terrain:brush:noise')
        e.inp({'move': scr(p)}, frames=2)
        e.inp({'wheel': -10}, frames=4)
        for dy in (-90, -30, 30, 90):
            stroke([(p[0] - 140, p[1] + dy), (p[0] + 140, p[1] + dy)], hold=4)
        e.inp({'move': scr(p)}, frames=2)
        e.inp({'wheel': 10}, frames=4)
        save(e)
        return top, rough(verts(VMF), *p, 150)

    def wear(p, brush):
        top, r0 = rough_hill(p)
        e.click(f'terrain:brush:{brush}')
        # 24 steps of 200 ms: a stroke of about five seconds, whatever the frame rate
        n = stroke([(p[0] - 40, p[1]), (p[0] + 40, p[1]), (p[0] - 40, p[1])], hold=12)
        save(e)
        g = verts(VMF)
        return n, r0, rough(g, *p, 150), top, sum(v[2] for v in near(g, *p, 64)) / len(near(g, *p, 64))

    e.click('terrain:brush:stamp')
    e.inp({'move': scr(P4)}, frames=2)
    e.inp({'wheel': 2}, frames=4)
    nb, rb0, rb1, tb0, tb1 = wear(P4, 'blur')
    ns, rs0, rs1, ts0, ts1 = wear(P5, 'smooth')
    print(f'blur: rough {rb0:.2f} -> {rb1:.2f}, top {tb0:.0f} -> {tb1:.0f}; smooth: rough {rs0:.2f} -> {rs1:.2f}, top {ts0:.0f} -> {ts1:.0f}')
    check(nb == 1, 'blur: one stroke, one undo step')
    check(rb1 < 0.6 * rb0, f'blur takes the bumps off: roughness {rb0:.2f} -> {rb1:.2f}')
    check(tb0 - tb1 < 0.7 * (ts0 - ts1), f'blur wears the hill less than smoothing: {tb0 - tb1:.0f} against {ts0 - ts1:.0f}')
    low('blur_low', P4, yaw=0)

    # «Склон»: Esc drops the first point; two clicks lay the ramp from the plateau down to the field
    e.click('terrain:brush:ramp')
    g4 = verts(VMF)
    e.settle(4)
    rects = e.ui()['rects']
    check('terrain:ramp:width' in rects and 'terrain:radius' not in rects, 'ramp card: width instead of radius')
    e.inp({'move': scr(P1)}, frames=2)
    e.inp({'wheel': 2}, frames=4)
    width = e.ui()['terrain_tool']['ramp_width']
    check(width == round(192 * 1.15 ** 2 / 8) * 8, f'wheel sets the ramp width: {width:.0f}')
    check(click(P1) == 0 and e.ui()['terrain_tool']['ramp_a'], 'first click: the start, nothing written')
    e.key('Escape')
    check(e.ui()['terrain_tool']['ramp_a'] is None and e.ui().get('tool') == 'Terrain', 'Esc drops the start and keeps the tool')
    za = hover(P1)[2]
    click(P1)
    zb = hover(B)[2]
    print(e.shot('ramp_preview'))
    check(click(B) == 1, 'second click: the ramp, one undo step')
    save(e)
    g5 = verts(VMF)
    base4 = {(round(v[0]), round(v[1])): v[2] for _, vs in g4 for v in vs}
    errs, outside = [], []
    L = math.hypot(B[0] - P1[0], B[1] - P1[1])
    for _, vs in g5:
        for v in vs:
            along = ((v[0] - P1[0]) * (B[0] - P1[0]) + (v[1] - P1[1]) * (B[1] - P1[1])) / L
            side = abs((v[0] - P1[0]) * (B[1] - P1[1]) - (v[1] - P1[1]) * (B[0] - P1[0])) / L
            if 0 <= along <= L and side < 0.4 * width:
                errs.append(abs(v[2] - (za + (zb - za) * along / L)))
            elif side > width / 2 + max(width / 2, 64) + 8 and along > -L and along < 2 * L and math.hypot(v[0] - P1[0], v[1] - P1[1]) < 1200:
                outside.append(abs(v[2] - base4[(round(v[0]), round(v[1]))]))
    check(len(errs) > 20 and max(errs) < 3, f'ramp: {len(errs)} vertices on an even slope {za:.0f} -> {zb:.0f} (worst {max(errs):.2f})')
    check(outside and max(outside) < 0.01, f'ramp: ground past its shoulders as it was ({len(outside)} vertices)')
    low('ramp_low', ((P1[0] + B[0]) / 2, P1[1]), yaw=90, dist=700, up=90, pitch=4)

    check(open(VMF, encoding='utf-8').read().count('dispinfo') == disp0, f'no displacement added ({disp0})')
    shutil.copy2(VMF, W + '/shaped.vmf')
    while e.call(cmd='status')['undo'] > 0:
        e.call(cmd='undo')
    save(e)
    check(open(VMF, 'rb').read() == orig, 'everything undone: the saved file byte for byte the original')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
