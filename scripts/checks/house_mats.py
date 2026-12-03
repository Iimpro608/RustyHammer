"""A house part's material from a right click on its side, by real input at scale 1.0 on a fresh flat map with
one room:
  1. a right click on the outside of the south wall offers «Материал: стена снаружи…»; a pick there is one undo
     step, goes into that wall's recipe (mo) and its outer side; its inside, its neighbours and the floor stay;
  2. the floor and the ceiling from inside the room the same way, each its own slot (mt, mb);
  3. Ctrl+Z gives the ceiling back, Ctrl+Y again;
  4. saved, reopened: a save of the reopened map is byte for byte the file; a right click on the inside of the
     north wall still repaints that side alone;
  5. a draft compile: no leak, the materials are in the bsp.
  6. a second house with a roof, a roof window, a dormer, a stair, a ramp, a fence and a foundation: a right
     click on the roof's top, the window's glass (the dormer's glass goes with it), the dormer's front, the
     stair, the ramp, the fence and the foundation each repaints that part alone, one step each; the roof card's
     glass row; a steeper roof keeps its own glass and front; reopened byte for byte; compiled, all in the bsp.
usage: house_mats.py   env TER_EXE, TER_SB, TER_PORT"""
import math, os, re, shutil, struct, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbmat')
os.environ.setdefault('TER_PORT', '27945')
os.environ.setdefault('TER_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'house_mats'


def steps(e):
    return e.call(cmd='status').get('undo', 0)


def wait_steps(e, n, t=30):
    t0 = time.time()
    while time.time() - t0 < t and steps(e) != n:
        e.settle(3)
    e.settle(4)
    return steps(e)


def rects(e):
    return e.ui().get('rects') or {}


def pick_tile(e, word, skip=()):
    t0 = time.time()
    while time.time() - t0 < 15 and 'mat:search' not in rects(e):
        e.settle(3)
    e.click('mat:search', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    e.settle(12)
    names = [k for k in rects(e) if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map', 'mat:pack', 'mat:own_picture', 'mat:paste_picture') and not k.startswith('mat:pack:') and k[4:].upper() not in skip]
    names.sort()
    if not names:
        return ''
    e.click(names[0], frames=8)
    e.settle(8)
    return names[0][4:].upper()


def screen(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def house(vmf):
    """Each built part of the saved map: (kind, recipe tokens, side materials)."""
    t = open(vmf, encoding='utf-8', newline='').read()
    out = []
    for b in re.split(r'(?m)^(?=entity\r?$)', t):
        m = re.search(r'"rh_part" "([^"]*)"', b)
        if not m:
            continue
        kind, *rest = m.group(1).split(' ')
        tok = dict(x.split('=', 1) for x in rest if '=' in x)
        out.append((kind, tok, [x.upper() for x in re.findall(r'"material" "([^"]*)"', b)]))
    return out


def walls(vmf):
    """South, north, east, west wall by where their middle lies."""
    w = {}
    for kind, tok, mats in house(vmf):
        if not kind.startswith('wall'):
            continue
        a, b = [list(map(float, tok[k].split(','))) for k in ('a', 'b')]
        cx, cy = (a[0] + b[0]) / 2, (a[1] + b[1]) / 2
        side = ('n' if cy > 0 else 's') if abs(cy) > abs(cx) else ('e' if cx > 0 else 'w')
        w[side] = (tok, mats)
    return w


def slab(vmf, k):
    for kind, tok, mats in house(vmf):
        if kind.startswith('slab') and tok.get('k') == k:
            return tok, mats
    return {}, []


def ctx_pick(e, at, label, word, skip):
    """A right click at the world point `at`, the item `label`, a tile found by `word`: (material, menu shown)."""
    e.inp({'move': screen(e, at)}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
    e.settle(6)
    u = rects(e)
    shown = label in u
    check(shown, f'the menu names the side: «{label[4:]}» ({sorted(k for k in u if k.startswith("ctx:Матер"))})')
    if not shown:
        print('   menu:', sorted(k for k in u if k.startswith('ctx')), e.call(cmd='camera'))
    print(e.shot(f'hm_ctx_{word}'))
    if not shown:
        e.key('Escape', frames=4)
        return '', False
    e.click(label, frames=8)
    return pick_tile(e, word, skip), True


R = 192
e = Ed(tag, args=('--start',))
try:
    maps = W + '/maps_house'
    shutil.rmtree(maps, ignore_errors=True)
    e.settle(5)
    e.call(cmd='new_map', name='дом', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='house', op='room', a=[-R, -R], b=[R, R])
    e.settle(8)
    save(e)
    w0 = walls(vmf)
    f0, c0 = slab(vmf, 'floor'), slab(vmf, 'ceiling')
    check(len(w0) == 4 and f0[0] and c0[0], f'a room: four walls, a floor, a ceiling ({sorted(w0)}, {bool(f0[0])}, {bool(c0[0])})')
    fz = float(f0[0]['z'].split(',')[1])
    cz = float(c0[0]['z'].split(',')[0])
    mid = (fz + cz) / 2
    e.call(cmd='select', clear=True)

    # 1: the south wall from outside
    e.call(cmd='camera', pos=[0, -R - 700, mid + 40], ang=[3, 90])
    e.settle(10)
    n0 = steps(e)
    MA, ok = ctx_pick(e, (0, -R, mid), 'ctx:Материал: стена снаружи…', 'brick', {w0['s'][0]['mo'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'the pick is one undo step ({MA})')
        save(e)
        w1 = walls(vmf)
        s0, s1 = w0['s'][0], w1['s'][0]
        check(bool(MA) and s1['mo'].upper() == MA, f'the south wall\'s recipe takes it as its outside ({s1["mo"]})')
        check(s1['mi'] == s0['mi'] and s1['me'] == s0['me'], f'its inside and edge stay ({s1["mi"]}, {s1["me"]})')
        check(MA in w1['s'][1] and w1['s'][1].count(s0['mi'].upper()) == w0['s'][1].count(s0['mi'].upper()), f'its sides: the outer in {MA}, as many inner ones as before')
        check(all(w1[k] == w0[k] for k in 'new'), 'the other three walls are as they were, recipe and sides')
        check(slab(vmf, 'floor') == f0 and slab(vmf, 'ceiling') == c0, 'the floor and the ceiling stay')
        print(e.shot('hm_wall_out'))

    # 2: inside the room, the floor and the ceiling; aside from the player start at the middle
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[55, 90])
    e.settle(10)
    n0 = steps(e)
    MB, ok = ctx_pick(e, (110, -R + 40 + (mid - fz) / math.tan(math.radians(55)), fz), 'ctx:Материал: пол…', 'wood', {MA, f0[0]['mt'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'the floor: one undo step ({MB})')
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[-55, 90])
    e.settle(10)
    n1 = steps(e)
    MC, ok = ctx_pick(e, (110, -R + 40 + (cz - mid) / math.tan(math.radians(55)), cz), 'ctx:Материал: потолок…', 'concrete', {MA, MB, c0[0]['mb'].upper()})
    if ok:
        check(wait_steps(e, n1 + 1) == n1 + 1, f'the ceiling: one undo step ({MC})')
    save(e)
    f1, c1 = slab(vmf, 'floor'), slab(vmf, 'ceiling')
    check(bool(MB) and f1[0].get('mt', '').upper() == MB and MB in f1[1], f'the floor\'s top is {MB}, recipe and side ({f1[0].get("mt")})')
    check(f1[0].get('mb') == f0[0].get('mb') and f1[0].get('mr') == f0[0].get('mr'), 'the floor\'s bottom and rim stay')
    check(bool(MC) and c1[0].get('mb', '').upper() == MC and MC in c1[1], f'the ceiling\'s underside is {MC} ({c1[0].get("mb")})')
    check(c1[0].get('mt') == c0[0].get('mt') and c1[0].get('mr') == c0[0].get('mr'), 'the ceiling\'s top and rim stay')
    print(e.shot('hm_inside'))

    # 3: undo the ceiling, redo it
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    check(wait_steps(e, n1) == n1, 'Ctrl+Z: one step back')
    save(e)
    check(slab(vmf, 'ceiling')[0].get('mb') == c0[0].get('mb') and slab(vmf, 'floor')[0].get('mt', '').upper() == MB, 'Ctrl+Z: the ceiling is back, the floor keeps its pick')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=6)
    check(wait_steps(e, n1 + 1) == n1 + 1, 'Ctrl+Y: again')
    save(e)
    final = open(vmf, 'rb').read()
    w2 = walls(vmf)
finally:
    e.stop()

# 4: reopened
e = Ed(tag + '2', args=(vmf,))
try:
    e.opened()
    e.settle(8)
    e.call(cmd='save')
    e.settle(6)
    check(open(vmf, 'rb').read() == final, 'reopened and saved: the file is byte for byte the same')
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[3, 90])
    e.settle(10)
    n0 = steps(e)
    MD, ok = ctx_pick(e, (110, R, mid), 'ctx:Материал: стена изнутри…', 'metal', {MA, MB, MC, w2['n'][0]['mi'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'reopened: the pick is one undo step ({MD})')
        save(e)
        w3 = walls(vmf)
        check(bool(MD) and w3['n'][0]['mi'].upper() == MD and w3['n'][0]['mo'] == w2['n'][0]['mo'], f'reopened: the north wall\'s inside is {MD}, its outside stays')
        check(all(w3[k] == w2[k] for k in 'sew'), 'reopened: the other walls are as they were')
    print(e.shot('hm_reopened'))
finally:
    e.stop()

# 5: draft compile
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp_house_mats'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/house_mats.vmf'
shutil.copy(vmf, out)
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '4', '-game', str(H.HAMMER_GAME), out], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
open(cdir + '/vbsp.txt', 'w', encoding='utf-8').write(log)
bad = [ln.strip() for ln in log.splitlines() if re.search(r'LEAK|leaked|Brush \d+: |invalid|Bad |mixed face|MAX_MAP|outside world|Error', ln)]
check(r.returncode == 0 and os.path.exists(out[:-4] + '.bsp'), f'draft compile: vbsp++ exit {r.returncode}, bsp made')
check(not bad, f'draft compile: no leak or bad brush ({bad[:5]})')
if os.path.exists(out[:-4] + '.bsp'):
    b = open(out[:-4] + '.bsp', 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8 + 43 * 16:16 + 43 * 16])
    names = b[ofs:ofs + ln].decode('latin1').upper()
    got = [m for m in (MA, MB, MC, MD) if m]
    check(got and all(m in names for m in got), f'draft compile: the picked materials are in the bsp ({[(m, m in names) for m in got]})')


# 6: a house with a roof, a roof window, a dormer, a stair, a ramp, a fence and a foundation
def brush_faces(vmf):
    """Every drawn face of every built part: (part kind, recipe, entity block index, brush materials, material,
    outward normal, middle)."""
    t = open(vmf, encoding='utf-8', newline='').read()
    out = []
    for bi, b in enumerate(re.split(r'(?m)^(?=entity\r?$)', t)):
        m = re.search(r'"rh_part" "([^"]*)"', b)
        if not m:
            continue
        kind, *rest = m.group(1).split(' ')
        tok = dict(x.split('=', 1) for x in rest if '=' in x)
        for s in re.split(r'(?m)^\t*solid\r?$', b)[1:]:
            sides = re.findall(r'"plane" "\(([^)]*)\) \(([^)]*)\) \(([^)]*)\)"[\s\S]*?"material" "([^"]*)"', s)
            planes = []
            for p0, p1, p2, mat in sides:
                p = [list(map(float, q.split())) for q in (p0, p1, p2)]
                a = [p[2][k] - p[0][k] for k in range(3)]
                c = [p[1][k] - p[0][k] for k in range(3)]
                n = [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]]
                ln = math.sqrt(sum(x * x for x in n)) or 1
                n = [x / ln for x in n]
                planes.append((n, sum(n[k] * p[0][k] for k in range(3)), mat.upper()))
            verts = []
            for i in range(len(planes)):
                for j in range(i + 1, len(planes)):
                    for k in range(j + 1, len(planes)):
                        (a, da, _), (b2, db, _), (c, dc, _) = planes[i], planes[j], planes[k]
                        det = (a[0] * (b2[1] * c[2] - b2[2] * c[1]) - a[1] * (b2[0] * c[2] - b2[2] * c[0]) + a[2] * (b2[0] * c[1] - b2[1] * c[0]))
                        if abs(det) < 1e-9:
                            continue
                        x = [0, 0, 0]
                        for r_ in range(3):
                            m3 = [list(a), list(b2), list(c)]
                            for q in range(3):
                                m3[q][r_] = (da, db, dc)[q]
                            x[r_] = (m3[0][0] * (m3[1][1] * m3[2][2] - m3[1][2] * m3[2][1]) - m3[0][1] * (m3[1][0] * m3[2][2] - m3[1][2] * m3[2][0]) + m3[0][2] * (m3[1][0] * m3[2][1] - m3[1][1] * m3[2][0])) / det
                        if all(sum(n[q] * x[q] for q in range(3)) - d < 0.05 for n, d, _ in planes):
                            verts.append(x)
            mats = [p[2] for p in planes]
            for n, d, mat in planes:
                on = [v for v in verts if abs(sum(n[q] * v[q] for q in range(3)) - d) < 0.05]
                if len(on) < 3 or mat.startswith('TOOLS/'):
                    continue
                mid = [sum(v[q] for v in on) / len(on) for q in range(3)]
                span = max(math.dist(u, w) for u in on for w in on)
                out.append((kind, tok, bi, mats, mat, n, mid, span))
    return out


def aim(e, mid, n, dist=180, lift=0.0):
    """The camera on the outside of a face, looking at its middle; the middle's window position."""
    d = [-n[0], -n[1], -n[2] + lift]
    ln = math.sqrt(sum(x * x for x in d))
    d = [x / ln for x in d]
    pitch = max(-80.0, min(80.0, math.degrees(-math.asin(max(-1.0, min(1.0, d[2]))))))
    yaw = math.degrees(math.atan2(d[1], d[0])) if abs(d[2]) < 0.999 else 90.0
    cp, sp, cy, sy = math.cos(math.radians(pitch)), math.sin(math.radians(pitch)), math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    d = [cp * cy, cp * sy, -sp]
    e.call(cmd='camera', pos=[mid[k] - d[k] * dist for k in range(3)], ang=[pitch, yaw])
    e.settle(10)


def ctx_face(e, face, label, word, skip, dist=180, lift=0.0):
    aim(e, face[6], face[5], dist, lift)
    return ctx_pick(e, face[6], label, word, skip)


def biggest(faces, ok):
    c = [f for f in faces if ok(f)]
    return max(c, key=lambda f: f[7]) if c else None


def parts_of(vmf, kind):
    return [(tok, mats) for k, tok, mats in house(vmf) if k.startswith(kind)]


e = Ed(tag + '3', args=('--start',))
G = {}
try:
    maps = W + '/maps_house2'
    shutil.rmtree(maps, ignore_errors=True)
    e.settle(5)
    e.call(cmd='new_map', name='дом2', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf2 = e.call(cmd='app', op='state').get('map')
    e.call(cmd='house', op='room', a=[-R, -R], b=[R, R])
    e.settle(6)
    e.call(cmd='house', op='roof', at=[0, 0], by=40)
    e.settle(6)
    info = e.call(cmd='house', op='info')
    roof = [p for p in info['parts'] if p['kind'] == 'roof'][0]['ent']
    ok_w = e.try_call(cmd='house', op='roof_hole', ent=roof, kind='window', at=[-96, -110])
    roof = [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'roof'][0]['ent']
    ok_d = e.try_call(cmd='house', op='roof_hole', ent=roof, kind='dormer', at=[96, -100])
    if not ok_d[0]:
        roof = [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'roof'][0]['ent']
        ok_d = e.try_call(cmd='house', op='roof_hole', ent=roof, kind='dormer', at=[96, 100])
    check(ok_w[0] and ok_d[0], f'a roof with a window and a dormer ({ok_w}, {ok_d})')
    e.call(cmd='house', op='stair', a=[R + 160, -96], b=[R + 160, 96], h=96, w=64)
    e.call(cmd='house', op='ramp', a=[-R - 160, -96], b=[-R - 160, 96], h=48, w=64)
    e.call(cmd='house', op='fence', a=[-256, -R - 260], b=[256, -R - 260])
    e.call(cmd='house', op='slab', kind='found', a=[-160, R + 200], b=[160, R + 420])
    e.settle(8)
    e.call(cmd='select', clear=True)
    save(e)
    F = brush_faces(vmf2)
    rf = parts_of(vmf2, 'roof')[0][0]
    holes = [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'roof'][0]['holes']
    dorm = [h for h in holes if h['kind'] == 'dormer' and h['placed']]
    check(len([h for h in holes if h['placed']]) == 2 and 'GLASS/GLASSWINDOW007A' in {f[4] for f in F}, f'both are in the roof, glass in them ({[(h["kind"], bool(h["placed"])) for h in holes]})')
    check('mg' not in rf and 'mf' not in rf, f'a roof without its own glass writes no glass key ({sorted(rf)})')
    roof_faces = [f for f in F if f[0].startswith('roof')]
    up = lambda f: f[5][2]

    def inside(p, poly):
        c = False
        for i in range(len(poly)):
            a, b = poly[i], poly[i - 1]
            if (a[1] > p[1]) != (b[1] > p[1]) and p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]:
                c = not c
        return c

    foot = dorm[0]['placed']['foot'] if dorm else []
    g = dorm[0]['placed']['top'][1:] if dorm else [0, 1]
    gl = math.hypot(*g) or 1
    down = [-g[0] / gl, -g[1] / gl]
    picks = []

    # the roof's top away from the openings
    top = biggest(roof_faces, lambda f: f[4] == rf['mr'].upper() and up(f) > 0.3 and not inside(f[6], foot) and math.dist(f[6][:2], [-96, -110]) > 80)
    n0 = steps(e)
    MR, ok = ctx_face(e, top, 'ctx:Материал: крыша…', 'shingle', {rf['mr'].upper()}, 260)
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'roof: one undo step ({MR})')
        picks.append(MR)
    # the roof window's glass: both panes take it, the dormer's too
    pane = biggest(roof_faces, lambda f: f[4] == 'GLASS/GLASSWINDOW007A' and up(f) > 0.3)
    n0 = steps(e)
    MG, ok = ctx_face(e, pane, 'ctx:Материал: стекло окна…', 'glasswindow0', {'GLASS/GLASSWINDOW007A'}, 160)
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'window glass: one undo step ({MG})')
        picks.append(MG)
    # the dormer's front round its window
    front = biggest(roof_faces, lambda f: f[4] == rf['mo'].upper() and abs(up(f)) < 0.2 and inside(f[6], foot) and f[5][0] * down[0] + f[5][1] * down[1] > 0.7)
    n0 = steps(e)
    MF, ok = ('', False) if front is None else ctx_face(e, front, 'ctx:Материал: стенка слухового окна…', 'plaster', {rf['mo'].upper(), MR, MG}, 200, 0.4)
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'dormer front: one undo step ({MF})')
        picks.append(MF)
    check(front is not None, 'the dormer\'s front is found in the file')
    save(e)
    rf1 = parts_of(vmf2, 'roof')[0][0]
    F1 = brush_faces(vmf2)
    check(bool(MR) and rf1['mr'].upper() == MR and rf1['mu'] == rf['mu'] and rf1['me'] == rf['me'], f'the roof\'s top is {MR}, underside and edge stay')
    check(bool(MG) and rf1.get('mg', '').upper() == MG, f'the roof\'s recipe keeps its glass ({rf1.get("mg")})')
    glass1 = [f for f in F1 if f[0].startswith('roof') and f[4] == MG]
    check(any(up(f) > 0.3 for f in glass1) and any(abs(up(f)) < 0.2 for f in glass1) and not any(f[4] == 'GLASS/GLASSWINDOW007A' for f in F1), f'both the roof window and the dormer show it, the old glass is gone ({len(glass1)} faces)')
    check(bool(MF) and rf1.get('mf', '').upper() == MF and rf1['mo'] == rf['mo'], f'the dormer\'s front is {MF}, the gables keep {rf["mo"]}')
    gables = [f for f in F1 if f[0].startswith('roof') and abs(up(f)) < 0.2 and not inside(f[6], foot) and f[4] == rf['mo'].upper()]
    check(not rf1.get('f') == '1' or bool(gables), f'the gables outside are still {rf["mo"]} ({len(gables)} faces)')
    w_before = [t for t, _ in parts_of(vmf2, 'wall')]
    print(e.shot('hm_roof'))

    # the card: «Мутное» from the glass row, one step
    e.call(cmd='tool', name='build')
    e.call(cmd='house', op='settings', kind='edit')
    e.call(cmd='house', op='select', ent=[p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'roof'][0]['ent'])
    e.settle(10)
    t0 = time.time()
    while time.time() - t0 < 10 and 'build:glass:1' not in rects(e):
        e.settle(3)
    r = rects(e).get('build:glass:1')
    check(r is not None, 'the roof\'s card has the glass row')
    if r:
        # the panel is a scroll area: wheeled down to the row, as a person would
        v = rects(e).get('build:view')
        for _ in range(30):
            r, v = rects(e).get('build:glass:1'), rects(e).get('build:view')
            if v is None or (r and v[1] + 2 <= r[1] and r[3] <= v[3] - 2):
                break
            e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wheel': -2}, frames=6)
        check(r is not None and (v is None or r[3] <= v[3] + 1), f'the glass row is wheeled into the card\'s scroll area ({r}, {v})')
        n0 = steps(e)
        e.click('build:glass:1', frames=8)
        check(wait_steps(e, n0 + 1) == n0 + 1, 'card «Мутное»: one undo step')
        save(e)
        check(parts_of(vmf2, 'roof')[0][0].get('mg', '').upper() == 'GLASS/GLASSWINDOW001B', 'card «Мутное»: the recipe takes it')
        print(e.shot('hm_card_glass'))
        e.click('build:glass:0', frames=8)
        check(wait_steps(e, n0 + 2) == n0 + 2, 'card «Обычное»: one undo step')
        save(e)
        check('mg' not in parts_of(vmf2, 'roof')[0][0], 'card «Обычное»: the ready glass leaves no own key')
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, {'wait': 6}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
        check(wait_steps(e, n0) == n0, 'two Ctrl+Z: back to the picked glass')
        save(e)
        check(parts_of(vmf2, 'roof')[0][0].get('mg', '').upper() == MG, f'… which is {MG} again')
    e.call(cmd='tool', name='select')
    e.settle(6)

    # a rebuild: a steeper roof keeps its own glass and front
    rent = [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'roof'][0]['ent']
    n0 = steps(e)
    e.call(cmd='house', op='edit', ent=rent, set={'pitch': 45})
    check(wait_steps(e, n0 + 1) == n0 + 1, 'a steeper roof: one undo step')
    save(e)
    rf2 = parts_of(vmf2, 'roof')[0][0]
    F2 = brush_faces(vmf2)
    check(rf2['a'] == '45' and rf2.get('mg', '').upper() == MG and rf2.get('mf', '').upper() == MF and rf2['mr'].upper() == MR, f'rebuilt at 45°: glass, dormer front and top kept ({rf2.get("a")}, {rf2.get("mg")}, {rf2.get("mf")})')
    check(any(f[4] == MG for f in F2) and any(f[4] == MF for f in F2), 'rebuilt: the faces show them')

    # stair, ramp, fence, foundation by right click
    for kind, label, word, sel in [
        ('stair', 'ступени', 'wood', lambda f: up(f) > 0.7),
        ('ramp', 'пандус', 'metal', lambda f: up(f) > 0.2),
        ('fence', 'забор', 'concrete', lambda f: abs(up(f)) < 0.3),
        ('slab', 'фундамент', 'brick', lambda f: abs(up(f)) < 0.3),
    ]:
        tok0 = [t for t, _ in parts_of(vmf2, kind) if kind != 'slab' or t.get('k') == 'found'][0]
        own = [f for f in F2 if f[0].startswith(kind) and (kind != 'slab' or f[1].get('k') == 'found')]
        face = biggest(own, sel)
        if kind == 'fence':
            # a post goes into the ground: a face whose middle stands well above it, or the camera looks from under the ground
            gr = lambda f: e.call(cmd='heightmap', op='sample', at=[[f[6][0], f[6][1]]])['z'][0] or 0
            face = biggest([f for f in own if abs(up(f)) < 0.3 and f[5][1] < -0.7 and f[6][2] > gr(f) + 20], lambda f: True)
        n0 = steps(e)
        M, ok = (('', False) if face is None else ctx_face(e, face, f'ctx:Материал: {label}…', word, {face[4]}, 200, -0.3 if kind == 'fence' else 0.25))
        if ok:
            check(wait_steps(e, n0 + 1) == n0 + 1, f'{kind}: one undo step ({M})')
            save(e)
            tok1 = [t for t, _ in parts_of(vmf2, kind) if kind != 'slab' or t.get('k') == 'found'][0]
            slot = {'stair': 'mt', 'ramp': 'mt', 'fence': 'm', 'slab': 'mr'}[kind]
            rest = {k: v for k, v in tok0.items() if k != slot}
            check(bool(M) and tok1.get(slot, '').upper() == M and {k: v for k, v in tok1.items() if k != slot} == rest, f'{kind}: {slot} is {M}, the rest of its recipe stays')
            picks.append(M)
        print(e.shot(f'hm_{kind}'))
    save(e)
    check([t for t, _ in parts_of(vmf2, 'wall')] == w_before, 'the room\'s walls are as they were through all of it')
    final2 = open(vmf2, 'rb').read()
finally:
    e.stop()

e = Ed(tag + '4', args=(vmf2,))
try:
    e.opened()
    e.settle(8)
    e.call(cmd='save')
    e.settle(6)
    check(open(vmf2, 'rb').read() == final2, 'the second house reopened and saved: byte for byte the same')
finally:
    e.stop()

cdir = W + '/vbsp_house_mats2'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/house_mats2.vmf'
shutil.copy(vmf2, out)
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '4', '-game', str(H.HAMMER_GAME), out], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
open(cdir + '/vbsp.txt', 'w', encoding='utf-8').write(log)
bad = [ln.strip() for ln in log.splitlines() if re.search(r'LEAK|leaked|Brush \d+: |invalid|Bad |mixed face|MAX_MAP|outside world|Error', ln)]
check(r.returncode == 0 and os.path.exists(out[:-4] + '.bsp'), f'second house draft compile: vbsp++ exit {r.returncode}')
check(not bad, f'second house draft compile: no leak or bad brush ({bad[:5]})')
if os.path.exists(out[:-4] + '.bsp'):
    b = open(out[:-4] + '.bsp', 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8 + 43 * 16:16 + 43 * 16])
    names = b[ofs:ofs + ln].decode('latin1').upper()
    got = [m for m in picks if m]
    check(got and all(m in names for m in got), f'second house: the picked materials are in the bsp ({[(m, m in names) for m in got]})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
