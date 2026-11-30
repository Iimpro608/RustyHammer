"""«Тропа» through real input on an open field of Вдовье поле: points clicked, one dragged, one taken back with
Backspace, all dropped with Esc; Enter lays the path over the flank of a stamped hill: level across, smooth along,
its texture down the middle, ground beside it untouched, one undo step and no new displacement. A second path
with a texture chosen on the card. Undoing it all gives the file back byte for byte."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't8p'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
C = (7968.0, -4950.0)
HILL = (7900.0, -5150.0)
A, B, B2, D = (7300.0, -5300.0), (7900.0, -5400.0), (7900.0, -5280.0), (8500.0, -5300.0)


def faces(path):
    """[(material, alphas, vertices)] of every terrain face."""
    text = open(path, encoding='utf-8').read()
    out = []
    for m in re.finditer(r'\n\t\tside\n\t\t\{\n(.*?)\n\t\t\}\n', text, re.S):
        s = m.group(1)
        if 'dispinfo' in s:
            p = T.Patch(s)
            al = [x for r in T._rows(s, 'alphas') for x in r] or [0.0] * (p.n * p.n)
            out.append((re.search(r'"material" "([^"]+)"', s).group(1).upper(), al, [v for row in p.pos for v in row]))
    return out


def curve(pts, step=16.0):
    """The editor's path curve (Catmull-Rom through the points), written out again here."""
    out = [tuple(pts[0][:2])]
    for i in range(len(pts) - 1):
        p0 = pts[i - 1] if i else pts[0]
        p1, p2 = pts[i], pts[i + 1]
        p3 = pts[i + 2] if i + 2 < len(pts) else pts[i + 1]
        n = max(1, math.ceil(math.hypot(p2[0] - p1[0], p2[1] - p1[1]) / step))
        for k in range(1, n + 1):
            t = k / n
            out.append(tuple(0.5 * (2 * p1[a] + (p2[a] - p0[a]) * t + (2 * p0[a] - 5 * p1[a] + 4 * p2[a] - p3[a]) * t * t + (3 * p1[a] - p0[a] - 3 * p2[a] + p3[a]) * t ** 3) for a in range(2)))
    return out


def across(c, x, y):
    """Distance from (x, y) to the polyline c, and the unit normal of the nearest piece."""
    best = (1e18, (0, 1))
    for a, b in zip(c, c[1:]):
        dx, dy = b[0] - a[0], b[1] - a[1]
        l2 = max(dx * dx + dy * dy, 1e-9)
        t = min(1, max(0, ((x - a[0]) * dx + (y - a[1]) * dy) / l2))
        d = math.hypot(a[0] + dx * t - x, a[1] + dy * t - y)
        if d < best[0]:
            l = math.sqrt(l2)
            best = (d, (-dy / l, dx / l))
    return best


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
    top = [C[0], C[1], tr.height(*C) + 2300]
    e.call(cmd='camera', pos=top, ang=[89.9, 90])
    e.settle(20)
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)

    def at(sx, sy):
        e.inp({'move': [sx + 1, sy]}, {'move': [sx, sy]}, frames=6)
        return e.ui()['terrain_tool']['at']

    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        dx, dy = p[0] - a0[0], p[1] - a0[1]
        return [cx + (m[1][1] * dx - m[0][1] * dy) / det, cy + (-m[1][0] * dx + m[0][0] * dy) / det]

    def run(steps):
        e.call(cmd='input', steps=steps)
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(6)

    def click(p):
        run([{'move': scr(p)}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'release': 'left'}])

    def pts():
        return e.ui()['terrain_tool']['path_pts']

    # a hill north of where the path will run, so the path crosses its flank
    e.click('terrain:brush:stamp')
    e.click('terrain:stamp:hill')
    click(HILL)
    check(e.call(cmd='disp', op='shapes')['stamps'] == 1, 'a hill stamped beside the path')
    save(e)
    g_hill = faces(VMF)
    t_hill = T.Terrain(VMF)

    e.click('terrain:brush:path')
    tt = e.ui()['terrain_tool']
    rects = e.ui()['rects']
    check(tt['brush'] == 'path' and all(k in rects for k in ('path:width', 'path:swatch', 'path:apply')) and 'terrain:radius' not in rects, 'path card: width, texture, «Проложить тропу»')
    # a barrel on the line of the path follows the levelled ground, in the same undo step
    barrel = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[B2[0] + 150, B2[1], tr.height(B2[0] + 150, B2[1]) + 60], ground=True)['id']
    bz0 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    save(e)
    u0 = e.call(cmd='status')['undo']
    for p in (A, B, D):
        click(p)
    got = pts()
    check(len(got) == 3 and all(math.hypot(g[0] - p[0], g[1] - p[1]) < 16 for g, p in zip(got, (A, B, D))), f'three clicks: three points {[[round(c) for c in g[:2]] for g in got]}')
    check(e.call(cmd='status')['undo'] == u0 and not e.call(cmd='status')['unsaved'], 'points write nothing')
    # drag the middle point
    run([{'move': scr(B)}, {'wait': 2}, {'press': 'left'}, {'wait': 2}] + [{'move': scr((B[0], B[1] + (B2[1] - B[1]) * k / 8))} for k in range(1, 9)] + [{'wait': 3}, {'release': 'left'}])
    got = pts()
    check(len(got) == 3 and math.hypot(got[1][0] - B2[0], got[1][1] - B2[1]) < 16, f'dragged the middle point to {[round(c) for c in got[1][:2]]}')
    e.key('Backspace')
    check(len(pts()) == 2, 'Backspace takes the last point back')
    e.key('Escape')
    check(pts() == [] and e.ui().get('tool') == 'Terrain', 'Esc drops the points and keeps the tool')
    for p in (A, B2, D):
        click(p)
    e.inp({'move': scr((8200, -5000))}, frames=6)
    print(e.shot('path_ghost'))
    path = [tuple(p) for p in pts()]
    width = e.ui()['terrain_tool']['path_width']
    check(e.ui()['terrain_tool']['path_swatch'] is None, 'texture: picked for the ground under the path')
    # the same view before and after, the points' rings out of it: the band of the path must differ on screen
    e.call(cmd='camera', pos=[B2[0], B2[1], tr.height(*B2) + 1400], ang=[89.9, 90])
    e.settle(25)
    e.inp({'move': [v[0] + 5, v[1] + 5]}, frames=4)
    shot_before = e.shot('path_top_before')
    e.key('Enter')
    e.settle(10)
    rep = e.call(cmd='disp', op='path')
    check(e.call(cmd='status')['undo'] == u0 + 1 and rep['laid'] == 1 and rep['moved'] > 20 and rep['painted'] > 20 and pts() == [], f'Enter lays it: one undo step, the barrel on it included, {rep}')
    bz1 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    print(f'barrel on the path: {bz0:.1f} -> {bz1:.1f}')
    check(abs(bz1 - bz0) > 0.5, f'the barrel moved with the ground under it: {bz0:.1f} -> {bz1:.1f}')
    save(e)
    g1 = faces(VMF)
    e.call(cmd='camera', pos=[B2[0], B2[1], tr.height(*B2) + 1400], ang=[89.9, 90])
    e.settle(25)
    shot_after = e.shot('path_top')
    from PIL import Image, ImageChops
    ia, ib = Image.open(shot_before).convert('RGB'), Image.open(shot_after).convert('RGB')
    diff = ImageChops.difference(ia, ib).convert('L')
    sx = ia.width / e.window()[0]
    vx0, vy0, vx1, vy1 = [q * sx for q in v]
    cyp = (vy0 + vy1) / 2
    band = diff.crop((int(vx0 + 200 * sx), int(cyp - 15 * sx), int(vx1 - 200 * sx), int(cyp + 15 * sx)))
    off = diff.crop((int(vx0 + 200 * sx), int(vy0 + 20 * sx), int(vx1 - 200 * sx), int(vy0 + 80 * sx)))
    mean = lambda im: sum(im.getdata()) / (im.width * im.height)
    print(f'screen change: path band {mean(band):.1f}, away from it {mean(off):.1f}')
    check(mean(band) > 3 * mean(off) + 2, f'the path is seen: the screen changed along it ({mean(band):.1f} against {mean(off):.1f} away from it)')
    e.call(cmd='camera', pos=top, ang=[89.9, 90])
    e.settle(10)
    tr = T.Terrain(VMF)

    c = curve(path)
    # level across: the ground a third of the width to each side of the middle stands at the same height
    def tilts(ter):
        out = []
        for k in range(3, len(c) - 3, 6):
            s = c[k]
            _, nrm = across(c, *s)
            z1 = ter.height(s[0] + nrm[0] * width / 3, s[1] + nrm[1] * width / 3)
            z2 = ter.height(s[0] - nrm[0] * width / 3, s[1] - nrm[1] * width / 3)
            out.append(abs(z1 - z2))
        return out

    tilt, was = tilts(tr), tilts(t_hill)
    check(max(was) > 15, f'before the path the hill flank tilts across it by up to {max(was):.0f}')
    check(max(tilt) < 3, f'level across the path: worst tilt {max(tilt):.2f} units over {width / 1.5:.0f}')
    # smooth along: the middle's height bends gently
    zs = [tr.height(*s) for s in c[2:-2]]
    bend = max(abs(zs[i] - (zs[i - 1] + zs[i + 1]) / 2) for i in range(1, len(zs) - 1))
    check(bend < 1.5, f'smooth along: worst bend {bend:.2f} units per {16} units')
    # the texture down the middle
    show, total, tex = 0, 0, None
    palr = e.call(cmd='disp', op='palette')
    pal = {mm.upper(): (x, y) for mm, x, y in palr['pairs']}
    rgb = palr['rgb']
    for mm, al, vs in g1:
        q = pal.get(mm)
        for vv, x in zip(vs, al):
            d, _ = across(c, vv[0], vv[1])
            if d < width * 0.25 and q:
                total += 1
                t = q[0] if x < 127.5 else q[1]
                tex = tex or t
                show += t == tex
    check(total > 20 and show >= 0.95 * total, f'one texture down the middle: {tex} at {show}/{total} vertices')
    # the path shows: its colour against what lay there (mean colours of the textures, 0..1)
    dist = []
    for (mm, al, vs), (m0, a0_, _) in zip(g1, g_hill):
        q, q0 = pal.get(mm), pal.get(m0)
        for vv, x, x0 in zip(vs, al, a0_):
            if across(c, vv[0], vv[1])[0] < width * 0.25 and q and q0:
                now, then = rgb[q[0] if x < 127.5 else q[1]], rgb[q0[0] if x0 < 127.5 else q0[1]]
                dist.append(math.dist(now, then))
    check(dist and sum(dist) / len(dist) > 0.08, f'the path shows: colour off the ground it covered by {sum(dist) / len(dist):.3f} on average ({len(dist)} vertices)')
    print('note:', rep['note'], 'path texture', tex, 'blends changed', sum(1 for (mm, _, _), (m0, _, _) in zip(g1, g_hill) if mm != m0))
    check(rep['note'] is None, 'no texture taken off the ground beside the path')
    # the ground beside the path as it was
    side = [abs(a[2] - b[2]) for (_, _, va), (_, _, vb) in zip(g_hill, g1) for a, b in zip(va, vb) if width / 2 + max(width / 2, 64) + 8 < across(c, a[0], a[1])[0] < 900]
    check(side and max(side) < 0.01, f'the ground beside the path untouched ({len(side)} vertices)')
    e.call(cmd='camera', pos=[A[0] - 500, A[1] - 120, tr.height(*A) + 140], ang=[9, 4])
    e.settle(25)
    print(e.shot('path_low'))
    e.call(cmd='camera', pos=top, ang=[89.9, 90])
    e.settle(15)

    # a second path with a texture chosen on the card
    e.click('path:swatch')
    sw = e.ui()['terrain_tool']['swatches']
    # the other texture of the field's blend
    other = next(t for t in pal['WIDOWSFIELD/FIELD_G'] if t != tex)
    k = next(i for i, (t, n) in enumerate(sw) if t == other)
    e.click(f'path:choose:{k}')
    check(e.ui()['terrain_tool']['path_swatch'] == sw[k][0], f'chosen: {sw[k][1]}')
    P2 = [(7300.0, -4700.0), (8500.0, -4700.0)]
    for p in P2:
        click(p)
    e.inp({'move': scr((7900, -4500))}, frames=4)
    e.click('path:apply')
    e.settle(10)
    check(e.call(cmd='status')['undo'] == u0 + 2, '«Проложить тропу»: one more undo step')
    save(e)
    c2 = curve([tuple(p) for p in P2])
    show = total = 0
    for mm, al, vs in faces(VMF):
        q = pal.get(mm)
        for vv, x in zip(vs, al):
            if across(c2, vv[0], vv[1])[0] < width * 0.25 and q and 7400 < vv[0] < 8400:
                total += 1
                show += (q[0] if x < 127.5 else q[1]) == sw[k][0]
    check(total > 20 and show >= 0.95 * total, f'second path shows {sw[k][1]}: {show}/{total}')
    check(open(VMF, encoding='utf-8').read().count('dispinfo') == disp0, f'no displacement added ({disp0})')
    shutil.copy2(VMF, W + '/pathed.vmf')
    while e.call(cmd='status')['undo'] > 0:
        e.call(cmd='undo')
    save(e)
    check(open(VMF, 'rb').read() == orig, 'everything undone: the saved file byte for byte the original')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
