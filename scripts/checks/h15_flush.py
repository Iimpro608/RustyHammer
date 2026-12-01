"""Openings cut into walls leave pieces that read as one wall. Through real input on the sbhouse test map:
- a thick wall «с ходом» with battlements and an arch cut in it (the owner's case);
- a thin wall on a plinth with a door, a window and a gate;
- a free-standing «Арка» with battlements;
- a wall 48 into the ground with a window and an arch;
- a room with battlements and an arch in one wall (mitred corners);
- «Проём…» with an arch on a plain block.
Saved, the pieces of each are judged as brushes: every side makes a face; together they are the wall minus its
openings (sampled, nothing twice); no corner of a drawn face lies on an edge of another drawn face (no
t-junction, no sliver to show); a wall's outer faces are one plane; the texture runs on across every joint of
faces meeting at under 60°. Reopened, every wall has the same brushes. Frames at a grazing angle along each
wall. The saved map goes through vbsp++ (h_vbsp.py) with nothing reported.
usage: h15_flush.py [scale]"""
import math, os, shutil, subprocess, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h15_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))
BLOCK = (200, 200, 0)  # corner of the plain block: 256 along x, 16 thick, 192 high


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def walls():
    return [p for p in info()['parts'] if p['kind'] == 'wall']


def card():
    return info()['card'] or {}


def drag(a, b, frames=14):
    ed.inp({'move': px((a[0], a[1] - 900, 0))[0]}, {'wait': 3}, frames=3)
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def setting(key):
    """A card setting: battlements sit in the card block, the plinth with the wall settings."""
    i = info()
    return (i.get('card') or {}).get(key, i.get(key))


def switch(mark, key, want):
    """A card checkbox set to `want` by a click when it is not."""
    if bool(setting(key)) != want:
        ed.click(f'build:{mark}')
    return bool(setting(key)) == want


def cut(kind, p, look):
    """«Проём» of `kind` put in by a click on the wall at world point p, seen from `look`."""
    ed.click('seg:Проём')
    ed.click(f'build:op:{kind}')
    cam(*look)
    ed.inp({'move': px(p)[0]}, {'wait': 6}, frames=4)
    ed.inp({'click': 'left'}, frames=10)


def new_wall(before):
    ids = {w['ent'] for w in before}
    got = [w for w in walls() if w['ent'] not in ids]
    return got


def wall_at(y):
    return [w for w in walls() if abs(w['a'][1] - y) < 1 and abs(w['b'][1] - y) < 1]


def hole_has(o, base, bottom, top, u, z, grow):
    """Inside the ideal outline of opening o (grown by `grow`), in the wall's (u, z)."""
    u0, u1 = o['at'] - o['w'] / 2, o['at'] + o['w'] / 2
    f = base + o['z0']
    if f - bottom < 1:
        f = -1e9
    head = base + o['z0'] + o['h']
    if not (u0 - grow < u < u1 + grow and z > f - grow):
        return False
    if not o['arch']:
        return z < (head + grow if top - head >= 1 else 1e9)
    rx = o['w'] / 2
    rz = min(rx, o['h'])
    spring = head - rz
    if z < spring:
        return True
    return ((u - o['at']) / (rx + grow)) ** 2 + ((z - spring) / (rz + grow)) ** 2 < 1


def judge(label, sol, tjs, ops, a, b, t, bottom, base, top, mat_out, grow=1.5):
    """The pieces `sol` of one wall from a to b; tjs: t-junctions found among every built brush."""
    bad = [s['id'] for s in sol if not F.valid(s)]
    check(sol and not bad, f'{label}: {len(sol)} pieces, every side makes a face: {bad}')
    d = [b[0] - a[0], b[1] - a[1]]
    ln = math.hypot(*d)
    d = [d[0] / ln, d[1] / ln]
    n = [-d[1], d[0]]
    h = t / 2
    wrong, twice, n_in, n_out = [], [], 0, 0
    u = t + 0.37
    while u < ln - t:
        for s in (-h + 0.31, 0.13, h - 0.27):
            z = bottom + 0.21
            while z < top - 0.1:
                p = [a[0] + d[0] * u + n[0] * s, a[1] + d[1] * u + n[1] * s, z]
                if not F.near_face(sol, p):
                    k = sum(1 for so in sol if F.inside(so, p))
                    edge = any(hole_has(o, base, bottom, top, u, z, grow) and not hole_has(o, base, bottom, top, u, z, -grow) for o in ops)
                    if k > 1:
                        twice.append((round(u), round(s), round(z)))
                    elif not edge:
                        want = 0 if any(hole_has(o, base, bottom, top, u, z, 0) for o in ops) else 1
                        n_in += want == 0
                        n_out += want == 1
                        if k != want:
                            wrong.append((round(u, 1), round(s, 1), round(z, 1), k))
                z += 2.9
        u += 3.1
    check(not wrong and not twice and n_out > 200 and (not ops or n_in > 20),
          f'{label}: the pieces fill the wall outside its openings once ({n_out} points), nothing in them ({n_in}): wrong {wrong[:5]}, twice {twice[:5]}')
    tj = [x for x in tjs if on_wall(x[0], a, d, n, h, ln, top)]
    check(not tj, f'{label}: no corner of a drawn face on an edge of another ({len(tj)}): {[(fmt(v), m) for v, m, *_ in tj[:4]]}')
    planes = F.coplanar(sol, mat_out.upper(), [d[1], -d[0], 0])
    check(len(planes) == 1, f'{label}: the outer faces are one plane: {planes}')
    jumps = F.texture_jumps(sol)
    check(not jumps, f'{label}: the texture runs on across every joint: {[(fmt(p), m, x, y) for p, m, x, y in jumps[:3]]}')
    same = F.merging(sol)
    check(not same, f'{label}: no two pieces meet in one plane with one texture mapping (vbsp would merge them): {[(m, fmt(p)) for m, p in same[:3]]}')


def on_wall(v, a, d, n, h, ln, top):
    du = (v[0] - a[0]) * d[0] + (v[1] - a[1]) * d[1]
    dn = (v[0] - a[0]) * n[0] + (v[1] - a[1]) * n[1]
    return -h - 1 <= du <= ln + h + 1 and abs(dn) <= h + 1


def fmt(v):
    return tuple(round(c, 2) for c in v)


def brushes_of(vmf_text):
    out = {}
    for kv, sols in F.parse(vmf_text):
        for s in sols:
            out[s['id']] = s
    return out


saved = {}
try:
    ed.wait_loaded()
    time.sleep(2)
    cam([-300, -1700, 900], [32, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')

    # 1. the owner's wall: 64 thick «с ходом», battlements, in the ground, an arch through it
    ed.click('seg:Стена')
    ed.click('build:thick:64')
    ed.click('build:height:176')
    check(switch('crenel', 'crenel', True) and switch('plinth', 'plinth', False), f'card: battlements on, plinth off: {card()}')
    before = walls()
    drag((-560, -400, 0), (-176, -400, 0))
    A = new_wall(before)
    check(len(A) == 1 and A[0]['t'] == 64 and A[0]['crenel'] > 0, f'thick wall with battlements: {A}')
    cut('arch', (-368, -440, 70), ([-368, -1100, 300], [12, 90]))
    A = wall_at(-400)
    check(A and len(A[0]['ops']) == 1 and A[0]['ops'][0]['arch'], f'an arch through it: {A[0]["ops"] if A else None}')

    # 2. a thin wall on a plinth: door, window, gate
    cam([-300, -1700, 900], [32, 90])
    ed.click('seg:Стена')
    ed.click('build:thick:12')
    ed.click('build:height:144')
    check(switch('crenel', 'crenel', False) and switch('plinth', 'plinth', True), 'card: battlements off, plinth on')
    drag((0, -400, 0), (480, -400, 0))
    for kind, x, z in (('door', 80, 50), ('window', 220, 70), ('gate', 380, 60)):
        cut(kind, (x, -420, z), ([240, -1000, 200], [8, 90]))
    B = wall_at(-400)
    B = [w for w in B if w['t'] == 12]
    check(B and sorted(o['kind'] for o in B[0]['ops']) == ['door', 'gate', 'window'], f'door, window and gate: {B[0]["ops"] if B else None}')

    # 3. a free-standing arch with battlements
    cam([-300, -1700, 900], [32, 90])
    ed.click('seg:Арка')
    ed.click('build:thick:16')
    ed.click('build:height:144')
    ed.click('build:arch_pier:24')
    check(switch('crenel', 'crenel', True), 'card: «Арка» with battlements')
    drag((-560, -800, 0), (-400, -800, 0))
    C = wall_at(-800)
    check(len(C) == 1 and C[0]['crenel'] > 0 and len(C[0]['ops']) == 1, f'arch with battlements: {C}')

    # 4. a wall 48 into the ground: a window and an arch
    cam([-300, -1700, 900], [32, 90])
    ed.click('seg:Стена')
    ed.click('build:thick:12')
    check(switch('crenel', 'crenel', False) and switch('plinth', 'plinth', False), 'card: plain wall')
    ed.click('build:sink:48')
    drag((0, -800, 0), (400, -800, 0))
    for kind, x, z in (('window', 100, 70), ('arch', 280, 60)):
        cut(kind, (x, -820, z), ([200, -1350, 200], [8, 90]))
    D = wall_at(-800)
    D = [w for w in D if w['t'] == 12]
    check(D and D[0]['base'] - D[0]['bottom'] >= 47 and len(D[0]['ops']) == 2, f'sunk 48 with two openings: {D}')

    # 5. a room with battlements, an arch in its south wall
    cam([-300, -1700, 900], [32, 90])
    ed.click('seg:Комната')
    check(switch('crenel', 'crenel', True), 'card: room with battlements')
    before = walls()
    drag((-560, -100, 0), (-240, 160, 0))
    E = new_wall(before)
    check(len(E) == 4, f'a room of four walls: {len(E)}')
    cut('arch', (-400, -120, 60), ([-400, -700, 200], [8, 90]))

    # 6. «Проём…» with an arch on a plain block
    x0, y0, z0 = BLOCK
    made = ed.call(cmd='brush', op='box', lo=[x0, y0, z0], hi=[x0 + 256, y0 + 16, z0 + 192], material='BRICK/BRICKWALL001A').get('created')
    ed.call(cmd='tool', name='select')
    cam([x0 + 128.37, y0 - 430.41, 136.73], [6.3, 90.2])
    ed.inp({'move': px((x0 + 20, y0, 100))[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    ed.click('brush:cut', frames=8)
    t0 = time.time()
    while not (ed.ui().get('cut') or {}).get('shape') and time.time() - t0 < 10:
        ed.settle(2)
    r = ed.rect('cut:shape:arch')
    ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'press': 'left'}, {'release': 'left'}, frames=4)
    pa, pb = px((x0 + 88, y0 - 0.5, 3), (x0 + 168, y0 - 0.5, 128))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, {'release': 'left'}, frames=12)
    ed.settle(8)
    ed.call(cmd='tool', name='select')

    # save, then judge every wall from the file
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    check(not ed.call(cmd='status')['unsaved'], 'saved')
    text = open(MAP, encoding='utf-8', errors='replace').read()
    bs = brushes_of(text)
    parts = walls()
    built_ids = {s for w in parts for s in w['solids']}
    # the pieces of every wall together, so joints between walls count as well
    tjs = F.t_junctions([bs[s] for s in built_ids if s in bs])
    # floors and plinths against the walls are not the openings' business, but say what they leave
    owned = [s for kv, sols in F.parse(text) if 'rh_part' in kv for s in sols]
    print(f'info: t-junctions among all built parts (floors, plinths, walls): {len(F.t_junctions(owned))}, among wall pieces: {len(tjs)}')
    for w in parts:
        sol = [bs[s] for s in w['solids'] if s in bs]
        label = f"wall {w['t']:g} thick at y {w['a'][1]:g}..{w['b'][1]:g}" + (' with battlements' if w['crenel'] else '') + (f", {', '.join(o['kind'] for o in w['ops'])}" if w['ops'] else '')
        judge(label, sol, tjs, w['ops'], w['a'], w['b'], w['t'], w['bottom'], w['base'], w['top'], w['mats'][0])
        saved[w['ent']] = sorted(F.plane_key(s) for so in sol for s in so['sides'])
    # the plain block's pieces: everything inside its box
    def in_block(s):
        fs = [p for f in F.faces(s) for p in f]
        return fs and all(x0 - 0.01 <= p[0] <= x0 + 256.01 and y0 - 0.01 <= p[1] <= y0 + 16.01 and -0.01 <= p[2] <= 192.01 for p in fs)
    blk = [s for sid, s in bs.items() if sid not in built_ids and in_block(s)]
    op = {'at': 128, 'w': 80, 'z0': 0, 'h': 128, 'arch': True}
    judge('plain block with an arch («Проём…»)', blk, F.t_junctions(blk), [op], [x0, y0 + 8], [x0 + 256, y0 + 8], 16, 0, 0, 192, 'BRICK/BRICKWALL001A', grow=2.0)

    # frames: low and grazing along each wall's outer face, and the owner's view up past the arch
    shots = [
        ('a_graze', [-640, -490, 110], [4, 7]), ('a_up', [-300, -470, 30], [-38, 120]),
        ('a_front', [-368, -700, 120], [6, 90]),
        ('b_graze', [-70, -450, 80], [4, 6]), ('c_graze', [-640, -850, 80], [4, 8]),
        ('d_graze', [-70, -850, 70], [4, 6]), ('e_corner', [-600, -140, 230], [12, 30]),
        ('block_graze', [x0 - 60, y0 - 40, 100], [4, 8]), ('block_front', [x0 + 128, y0 - 300, 100], [2, 90]),
    ]
    # nothing selected: the outline of a selection would cover the joints
    ed.key('Escape')
    ed.settle(4)
    for name, pos, ang in shots:
        cam(pos, ang)
        ed.shot(name)

    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    text2 = open(MAP, encoding='utf-8', errors='replace').read()
    again = {w['ent']: w for w in walls()}
    same = all(e in again and len(again[e]['solids']) == len(parts_e['solids']) for e, parts_e in ((w['ent'], w) for w in parts))
    check(same and len(again) == len(parts), f'reopened: the same {len(parts)} walls with the same pieces')
    bs2 = brushes_of(text2)
    keys2 = {e: sorted(F.plane_key(s) for sid in again[e]['solids'] if sid in bs2 for s in bs2[sid]['sides']) for e in again}
    check(all(keys2.get(e) == k for e, k in saved.items()), 'reopened: every wall\'s brushes are the planes saved')
finally:
    ed.stop()

r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace')
print(r.stdout[-1500:])
check(r.returncode == 0, 'vbsp++ on the saved map: no leak, no bad or tiny brush, no warning')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
