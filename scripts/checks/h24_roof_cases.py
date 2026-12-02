"""Roof openings where they are hardest to place, built on one copy of the sbhouse test map and compiled:
a window and a dormer by the ridge and by the eave, two windows side by side, a window and a dormer side by
side, a hip roof with a window and a dormer, an L-shaped roof (two rooms, one click) with a window and a
dormer. The same cases as the unit test `roof_openings_leave_no_hidden_or_doubled_face`, which judges the
brushes; here every opening must be placed, the map saved and reopened with the same openings, and vbsp++
must build it without a leak or a bad brush (h_vbsp.py).
Frames: sbhouse/shots/h24_*.png
usage: h24_roof_cases.py"""
import os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'h24'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = None
# (label, shape, [(kind, plan x, plan y) within a 512 × 384 room from its south-west corner])
CASES = [
    ('window by the ridge', 'gable', [('window', 256, 180)]),
    ('window by the eave', 'gable', [('window', 256, 6)]),
    ('dormer by the ridge', 'gable', [('dormer', 256, 178)]),
    ('dormer by the eave', 'gable', [('dormer', 256, 6)]),
    ('two windows side by side', 'gable', [('window', 150, 96), ('window', 230, 96)]),
    ('window and dormer side by side', 'gable', [('window', 128, 96), ('dormer', 300, 96)]),
    ('hip: window and dormer', 'hip', [('window', 150, 300), ('dormer', 300, 96)]),
]


def info():
    return ed.house(op='info')


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def roof_at(x, y):
    for p in info()['parts']:
        if p['kind'] == 'roof':
            xs, ys = [q[0] for q in p['poly']], [q[1] for q in p['poly']]
            if min(xs) <= x <= max(xs) and min(ys) <= y <= max(ys):
                return p
    return None


def openings(r):
    return sorted((h['kind'], h.get('placed') is not None) for h in (r.get('holes') or []))


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    want = {}
    for i, (label, shape, holes) in enumerate(CASES):
        x0, y0 = -1900 + (i % 4) * 950, -1800 + (i // 4) * 700
        ed.house(op='room', a=[x0, y0], b=[x0 + 512, y0 + 384])
        ed.house(op='roof', at=[x0 + 256, y0 + 192], kind=shape, idx=0)
        r = roof_at(x0 + 256, y0 + 192)
        check(r is not None, f'{label}: a {shape} roof')
        if not r:
            continue
        for k, hx, hy in holes:
            ok, err = ed.try_call(cmd='house', op='roof_hole', ent=roof_at(x0 + 256, y0 + 192)['ent'], at=[x0 + hx, y0 + hy], kind=k)
            check(ok, f'{label}: {k} at {hx},{hy} put in: {err}')
        want[label] = (x0 + 256, y0 + 192, len(holes))
    # the L: two rooms built against each other, one roof over both by one click
    lx, ly = -1900, -300
    ed.house(op='room', a=[lx, ly], b=[lx + 640, ly + 256])
    ed.house(op='room', a=[lx, ly + 256], b=[lx + 192, ly + 576])
    ed.house(op='roof', at=[lx + 96, ly + 128], kind='gable', idx=0)
    r = roof_at(lx + 96, ly + 128)
    check(r is not None and len(r['poly']) == 6, f'L: one roof over both rooms: {r and len(r["poly"])} corners')
    if r:
        for k, hx, hy in (('window', 60, 450), ('dormer', 450, 215)):
            ok, err = ed.try_call(cmd='house', op='roof_hole', ent=roof_at(lx + 96, ly + 128)['ent'], at=[lx + hx, ly + hy], kind=k)
            check(ok, f'L: {k} at {hx},{hy} put in: {err}')
        want['L: window and dormer'] = (lx + 96, ly + 128, 2)
    for label, (x, y, n) in want.items():
        r = roof_at(x, y)
        placed = [h for h in (r.get('holes') or []) if h.get('placed') is not None] if r else []
        check(r and len(placed) == n, f'{label}: all {n} openings placed: {r and [(h["kind"], h["want"], h.get("placed") is not None) for h in r.get("holes") or []]}')
    ed.key('Escape')
    cam([0, -3200, 1600], [30, 90])
    ed.shot('1_cases')
    cam([-1600, -1100, 1100], [40, 90])
    ed.shot('2_l_and_first')
    before = {label: openings(roof_at(x, y)) for label, (x, y, _) in want.items()}
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    check(not ed.call(cmd='status')['unsaved'], 'saved')
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    after = {label: openings(roof_at(x, y)) for label, (x, y, _) in want.items()}
    check(after == before, f'reopened: the same openings in every roof')
    ed.stop()
    ed = None
    env = dict(os.environ, HV_TJUNC='1')
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace', env=env)
    print(r.stdout[-2500:])
    bad = [l for l in r.stdout.splitlines() if l.strip().startswith('!')]
    check(r.returncode == 0 and not bad, f'draft compile: vbsp++ without a leak or a bad brush ({len(bad)} lines): {bad[:6]}')
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for f in os.listdir(f'{W}/maps'):
        if f.startswith(tag):
            p = f'{W}/maps/{f}'
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
sys.exit(1 if FAILS else 0)
