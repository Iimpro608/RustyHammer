"""«Авто-краска» through real input: the roles picked from the palette, a preview over the ground before the click,
a click paints the circle (mud by the river, rock on a cliff), one undo step each; the selection path with
«Применить» and «Отмена»; all undone byte for byte. Leaves sbter/autopainted.vmf for rt_paint.py and the cut."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't5a'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, 'rb').read()
# ground by the river and a mountain side at the map's edge (found by the role rule over the pristine map)
RIVER, CLIFF = (13179.0, 3047.0), (-14229.0, 3047.0)
WATER_TOP = -215.0


def faces(path):
    """[(solid id, side index, material, alphas, vertices)] of every floor patch."""
    text = open(path, encoding='utf-8').read()
    out = []
    for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"\n.*?\n\t\}(?=\n)', text, re.S):
        body = m.group(0)
        starts = [x.end() for x in re.finditer(r'\n\t\tside\n\t\t\{\n', body)]
        for k, a in enumerate(starts):
            s = body[a:body.find('\n\t\t}\n', a)]
            if 'dispinfo' not in s:
                continue
            p = T.Patch(s)
            al = [x for r in T._rows(s, 'alphas') for x in r] or [0.0] * (p.n * p.n)
            out.append((int(m.group(1)), k, re.search(r'"material" "([^"]+)"', s).group(1).upper(), al, [v for row in p.pos for v in row]))
    return out


def water_boxes(path):
    text = open(path, encoding='utf-8').read()
    out = []
    for m in re.finditer(r'\n\tsolid\n\t\{\n.*?\n\t\}(?=\n)', text, re.S):
        b = m.group(0)
        if 'WATER' in b.upper() and 'dispinfo' not in b:
            pts = [tuple(map(float, q.split())) for q in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', b)))]
            out.append(([min(q[k] for q in pts) for k in range(3)], [max(q[k] for q in pts) for k in range(3)]))
    return out


def smooth(a, b, x):
    t = min(1.0, max(0.0, (x - a) / (b - a)))
    return t * t * (3 - 2 * t)


def role_of(vs, i, water):
    """The role the rule gives vertex i of a face (vertices row-major): 0 rock, 1 flat, 2 by water, with its weight.
    Slope from the grid neighbours, so it is worked out apart from the editor's triangle normals."""
    n = int(round(len(vs) ** 0.5))
    r, c = divmod(i, n)
    a, b = vs[r * n + max(c - 1, 0)], vs[r * n + min(c + 1, n - 1)]
    d, u = vs[max(r - 1, 0) * n + c], vs[min(r + 1, n - 1) * n + c]
    gx = (b[2] - a[2]) / max(b[0] - a[0], 1e-6)
    gy = (u[2] - d[2]) / max(u[1] - d[1], 1e-6)
    nz = 1 / math.sqrt(1 + gx * gx + gy * gy)
    v = vs[i]
    sh = 0.0
    for lo, hi in water:
        dx = max(lo[0] - v[0], v[0] - hi[0], 0)
        dy = max(lo[1] - v[1], v[1] - hi[1], 0)
        dd = math.hypot(dx, dy)
        under = dd == 0 and v[2] >= lo[2] - 64
        if v[2] > hi[2] + 64 or (not under and v[2] < hi[2] - 64):
            continue
        sh = max(sh, 1 - smooth(0, 192, dd))
    rock = smooth(0.90, 0.74, nz)
    w = [rock, (1 - rock) * (1 - sh), (1 - rock) * sh]
    k = max(range(3), key=lambda j: w[j])
    return k, w[k]


def roles_hold(changed, at, r, role, water):
    """(vertices showing their role's texture, vertices with a clear role whose face blend has it), for `role`."""
    ok = n = 0
    for s, k, m, al, vs in changed:
        q = pal.get(m)
        if not q or roles[role] not in q:
            continue
        for i, (v, x) in enumerate(zip(vs, al)):
            if math.hypot(v[0] - at[0], v[1] - at[1]) >= r * 0.45:
                continue
            j, w = role_of(vs, i, water)
            if j == role and w > 0.85:
                n += 1
                ok += (q[0] if x < 127.5 else q[1]) == roles[role]
    return ok, n


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    ww, wh = max(r[2] for r in rects.values()), max(r[3] for r in rects.values())
    cx, cy = ww / 2, wh / 2
    tr = T.Terrain(VMF)
    pal = {m.upper(): (x, y) for m, x, y in e.call(cmd='disp', op='palette')['pairs']}

    def look(c, pitch=55, dist=1300, yaw=0):
        """Camera so the brush under the window's centre lands on c (corrected by where it did land)."""
        a = math.radians(pitch)
        z = tr.height(*c)
        aim = list(c)
        for _ in range(4):
            h = dist * math.cos(a)
            e.call(cmd='camera', pos=[aim[0] - h * math.cos(math.radians(yaw)), aim[1] - h * math.sin(math.radians(yaw)), z + dist * math.sin(a)], ang=[pitch, yaw])
            e.settle(10)
            e.inp({'move': [cx + 1, cy]}, {'move': [cx, cy]}, frames=10)
            at = e.ui()['terrain_tool']['at']
            if not at or math.hypot(at[0] - c[0], at[1] - c[1]) < 32:
                break
            aim = [aim[0] + c[0] - at[0], aim[1] + c[1] - at[1]]
        print('brush at', at, 'for', c)

    look(RIVER)
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.click('terrain:brush:auto')
    e.inp({'move': [cx + 1, cy]}, {'move': [cx, cy]}, frames=6)
    e.inp({'wheel': 3}, frames=4)
    look(RIVER)
    tt = e.ui()['terrain_tool']
    names = dict(tt['swatches'])
    roles = tt['auto_roles']
    print('roles:', [names.get(r) for r in roles], 'radius', round(tt['radius']))
    check(all(roles) and 'камень' in names[roles[0]] and 'зелён' in names[roles[1]] and 'тёмн' in names[roles[2]], 'roles from the palette: rock, green, dark earth')
    rects = e.ui()['rects']
    check(all(f'auto:role:{i}' in rects for i in range(3)) and 'auto:selection' in rects, 'role rows and the selection button on the card')

    # hover: the plan and its picture are there before anything is written
    a = e.call(cmd='disp', op='auto')
    u0 = e.call(cmd='status')['undo']
    check(a['plan'] and a['shown'] and not e.call(cmd='status')['unsaved'], f'hover shows a plan of {len(a["plan"])} faces, nothing written yet')
    print(e.shot('preview_river'))
    before = {(s, k): (m, al) for s, k, m, al, _ in faces(VMF)}
    at = e.ui()['terrain_tool']['at']
    e.call(cmd='input', steps=[{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'release': 'left'}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    check(e.call(cmd='status')['undo'] == u0 + 1, 'a click: one undo step')
    print(e.shot('painted_river'))
    save(e)
    after = faces(VMF)
    changed = [(s, k, m, al, vs) for s, k, m, al, vs in after if before.get((s, k)) != (m, al)]
    planned = {x['mat'] for x in a['plan']}
    check(len(changed) >= len(a['plan']) and {m for _, _, m, _, _ in changed} >= {m.upper() for m in planned}, f'what was shown was written: {len(changed)} faces ({sorted(planned)})')
    # by the water, inside the inner half of the circle, the ground shows the dark earth where its blend has it
    r = tt['radius']
    water = water_boxes(VMF)
    mud_ok, mud_all = roles_hold(changed, at, r, 2, water)
    check(mud_all > 5 and mud_ok >= 0.9 * mud_all, f'ground by the water shows dark earth: {mud_ok}/{mud_all}')
    e.call(cmd='camera', pos=[RIVER[0] - 700, RIVER[1] - 300, WATER_TOP + 120], ang=[8, 20])
    e.settle(30)
    print(e.shot('river_low'))

    # a cliff: steep ground turns to rock
    look(CLIFF, pitch=40, dist=1600, yaw=180)
    a = e.call(cmd='disp', op='auto')
    before = {(s, k): (m, al) for s, k, m, al, _ in faces(VMF)}
    u0 = e.call(cmd='status')['undo']
    print(e.shot('preview_cliff'))
    at = e.ui()['terrain_tool']['at']
    e.call(cmd='input', steps=[{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'release': 'left'}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    check(a['plan'] and e.call(cmd='status')['undo'] == u0 + 1, f'cliff: a plan of {len(a["plan"])} faces, one undo step')
    save(e)
    changed = [f for f in faces(VMF) if before.get((f[0], f[1])) != (f[2], f[3])]
    rock_ok, rock_all = roles_hold(changed, at, r, 0, water)
    check(rock_all > 5 and rock_ok >= 0.9 * rock_all, f'steep ground shows rock: {rock_ok}/{rock_all}')
    e.call(cmd='camera', pos=[CLIFF[0] + 1400, CLIFF[1] + 200, tr.height(*CLIFF) + 250], ang=[10, 190])
    e.settle(30)
    print(e.shot('cliff_low'))
    shutil.copy2(VMF, W + '/autopainted.vmf')

    # another texture for a role, chosen on the card
    e.click('auto:role:1')
    k = [t for t, _ in tt['swatches']].index(next(t for t, n in tt['swatches'] if 'подстилка' in n))
    e.click(f'auto:choose:{k}')
    check(e.ui()['terrain_tool']['auto_roles'][1] == tt['swatches'][k][0], f'flat ground now gets {tt["swatches"][k][1]}')

    # the selection: preview, «Отмена» writes nothing, «Применить» is one step
    sel = [(s, k) for s, k, m, al, vs in faces(VMF) if 1536 < sum(v[0] for v in vs) / len(vs) < 2048 and -11264 < sum(v[1] for v in vs) / len(vs) < -10752][:1]
    sel += [(s, k) for s, k, m, al, vs in faces(VMF) if 1536 < sum(v[0] for v in vs) / len(vs) < 2048 and -11776 < sum(v[1] for v in vs) / len(vs) < -11264][:1]
    for i, f in enumerate(sel):
        e.call(cmd='face', op='select', brush=f[0], side=f[1], add=i > 0)
    u0 = e.call(cmd='status')['undo']
    e.click('auto:selection')
    e.settle(6)
    a = e.call(cmd='disp', op='auto')
    rects = e.ui()['rects']
    check(a['for_selection'] and a['plan'] and 'auto:apply' in rects and 'auto:cancel' in rects, f'selection: {len(sel)} faces, a plan of {len(a["plan"])}, «Применить» and «Отмена»')
    e.call(cmd='camera', pos=[1792 - 900, -11264, tr.height(1792, -11264) + 900], ang=[45, 0])
    e.settle(20)
    print(e.shot('preview_selection'))
    e.click('auto:cancel')
    e.settle(4)
    check(e.call(cmd='status')['undo'] == u0 and not e.call(cmd='disp', op='auto')['plan'], '«Отмена»: nothing written, the preview gone')
    e.click('auto:selection')
    e.settle(6)
    e.click('auto:apply')
    e.settle(10)
    check(e.call(cmd='status')['undo'] == u0 + 1, '«Применить»: one undo step')
    save(e)
    roles[1] = e.ui()['terrain_tool']['auto_roles'][1]
    shutil.copy2(VMF, W + '/autopainted_sel.vmf')
    picked = [f for f in faces(VMF) if (f[0], f[1]) in sel]
    mid = [sum(v[i] for v in picked[0][4]) / len(picked[0][4]) for i in range(2)]
    flat_ok, flat_all = roles_hold(picked, mid, 1e9, 1, water)
    check(flat_all > 50 and flat_ok >= 0.9 * flat_all, f'selected flat field: {flat_ok}/{flat_all} vertices show the flat role texture ({sorted({f[2] for f in picked})})')
    print(e.shot('selection_applied'))

    for _ in range(3):
        e.call(cmd='undo')
    save(e)
    check(open(VMF, 'rb').read() == orig, 'three undos: the saved file byte for byte the original')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
