"""Water edits for the generator round trip (rt_water.py): the river raised 32, a pool created in the plateau dip and
moved by dragging the gizmo's X arrow through real input, a generator cave pool deleted; saved, the file copied to
sbter/water.vmf. Every step checked in the file."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T
from t4lib import water_boxes, save

tag = sys.argv[1] if len(sys.argv) > 1 else 't4w'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
orig = open(VMF, encoding='utf-8').read()
wb0 = water_boxes(orig)
RIVER, TOP, LIFT = 7282, -215.0, 32.0
CAVE = next(i for i, (lo, hi, _) in wb0.items() if abs(hi[2] + 574.093) < 0.01)
C = (-5376.0, 12800.0)

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2

    w = e.call(cmd='water', op='select', brush=RIVER)
    body = w['ids']
    e.call(cmd='water', op='level', level=TOP + LIFT)
    check(len(body) == 99 and abs(e.call(cmd='water', op='info')['water']['level'] - (TOP + LIFT)) < 0.01, f'river ({len(body)} brushes) at {TOP + LIFT}')

    z = T.Terrain(VMF).height(*C)
    w = e.call(cmd='water', op='create', rect=[C[0] - 192, C[1] - 192, C[0] + 192, C[1] + 192], level=round(z + 24), depth=96)
    pid = w['ids'][0]
    print('pool', pid, 'level', round(z + 24))

    # the pool moved by its X arrow, real input
    a = math.radians(50)
    e.call(cmd='camera', pos=[C[0] - 900 * math.cos(a), C[1] - 200, z + 900 * math.sin(a)], ang=[50, 12])
    e.call(cmd='tool', name='move')
    e.settle(20)
    h = e.ui()['handles']
    c, tx = h['centre'], h['tips'][0]
    print('gizmo centre', c, 'x tip', tx)
    p0 = [c[0] + (tx[0] - c[0]) * 0.85, c[1] + (tx[1] - c[1]) * 0.85]
    e.inp({'move': p0}, frames=3)
    hov = e.ui()['handles']['hover']
    ux, uy = (tx[0] - c[0]), (tx[1] - c[1])
    n = math.hypot(ux, uy)
    p1 = [p0[0] + ux / n * 90, p0[1] + uy / n * 90]
    u0 = e.call(cmd='status')['undo']
    e.inp({'press': 'left'}, {'drag': {'to': p1, 'frames': 15}}, frames=2)
    mid = e.ui()['handles']['drag']
    e.inp({'release': 'left'}, frames=8)
    e.settle(10)
    print(e.shot('pool_moved'))
    w = e.call(cmd='water', op='info')
    c2 = e.ui()['handles']['centre']
    check(c2 and math.dist(c, c2) > 30, f'the gizmo went with the pool: {c} -> {c2}')
    check(w['water']['bottom'] > w['water']['level'] - 600, f'the pool bed is the dip, not a hole far below: level {w["water"]["level"]}, bottom {w["water"]["bottom"]}')
    check(hov == 'x' and mid == 'x' and e.call(cmd='status')['undo'] == u0 + 1, f'the X arrow took the press and the drag: hover {hov}, drag {mid}')

    e.call(cmd='water', op='select', brush=CAVE)
    e.settle(6)
    e.click('water:delete', frames=10)
    save(e)
    text = open(VMF, encoding='utf-8').read()
    wb1 = water_boxes(text)
    p = wb1.get(pid)
    check(p and p[1][2] == round(z + 24) and abs(p[0][1] - (C[1] - 192)) < 0.01 and abs(p[0][0] - (C[0] - 192)) > 8,
          f'the pool is in the file, moved along X: x0 {p and p[0][0]} (made at {C[0] - 192})')
    check(CAVE not in wb1, 'the cave pool is gone')
    check(all(abs(wb1[i][1][2] - (wb0[i][1][2] + LIFT)) < 0.01 for i in body), 'the river tops are up')
    shutil.copy2(VMF, W + '/water.vmf')
    open(W + '/water.json', 'w').write(f'{{"pool": {pid}, "cave": {CAVE}, "river": {body}, "lift": {LIFT}}}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
