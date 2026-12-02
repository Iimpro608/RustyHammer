"""The plinth of a turned room and of two rooms on one block, by real input on the sbhouse test map:
- a room on its plinth turned 30° with the brush tool, then a wall pushed out by its arrow in «Комната»: the
  plinth's side under that wall goes with it, square to the turned walls, the other sides stay; one Ctrl+Z;
- two rooms side by side on one joined block; the first room's blocks deleted with the brush tool (Delete):
  the block stays under the second room and follows the second room's wall arrow afterwards;
- saved and reopened, the second room's plinth is still its own; the saved map compiles with vbsp++.
usage: h21_plinth_turned.py"""
import math, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'h21'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = None
LEDGE = 4.0


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def group_of(g, kind=None):
    return [p for p in parts(kind) if p['group'] == g]


def local(p, c, s):
    """A plan point in the turned room's own axes."""
    return [p[0] * c + p[1] * s, -p[0] * s + p[1] * c]


def box(poly):
    return [min(p[0] for p in poly), min(p[1] for p in poly), max(p[0] for p in poly), max(p[1] for p in poly)]


def arrow(wall_ent, at):
    ed.inp({'move': px(at)[0]}, {'wait': 4}, frames=4)
    return next((h['px'] for h in info()['handles'] if h['ent'] == wall_ent), None)


def push(hp, to):
    ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px(to)[0], 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=10)
    ed.settle(8)


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    ed.house(op='settings', plinth=True)

    # 1. a turned room
    A, B = (-512, -320), (-256, -128)
    ed.house(op='room', a=list(A), b=list(B))
    g1 = parts('wall')[0]['group']
    pl = group_of(g1, 'found')
    check(len(pl) == 1, f'the room on its plinth: {len(pl)}')
    ids = [s for p in group_of(g1) for s in p['solids']]
    ed.call(cmd='brush', op='select', ids=ids)
    pivot = [(A[0] + B[0]) / 2, (A[1] + B[1]) / 2, 0]
    ed.call(cmd='brush', op='rotate', deg=30, pivot=pivot)
    ed.settle(8)
    ed.call(cmd='brush', op='select', ids=[])
    c, s = math.cos(math.radians(30)), math.sin(math.radians(30))
    rel = lambda p: [p[0] - pivot[0], p[1] - pivot[1]]
    ws = group_of(g1, 'wall')
    pl = group_of(g1, 'found')
    square = all(min(abs(local(rel(w['a']), c, s)[k] - local(rel(w['b']), c, s)[k]) for k in (0, 1)) < 0.01 for w in ws)
    check(len(ws) == 4 and len(pl) == 1 and square and abs(ws[0]['a'][0] - ws[0]['b'][0]) > 1 and abs(ws[0]['a'][1] - ws[0]['b'][1]) > 1,
          f'turned 30° with the brush tool, plinth and all: {len(ws)} walls, {len(pl)} plinth, square to the turn {square}')
    lb0 = box([local(rel(p), c, s) for p in pl[0]['poly']])
    # the wall on the room's own east side (largest local x)
    east = max(ws, key=lambda w: local(rel(w['a']), c, s)[0] + local(rel(w['b']), c, s)[0])
    ex = local(rel(east['a']), c, s)[0]
    check(abs(lb0[2] - (ex + east['t'] / 2 + LEDGE)) < 0.05, f'the plinth stands a ledge past the turned east wall: {lb0[2]:.2f} vs {ex + east["t"] / 2 + LEDGE:.2f}')
    ed.click('seg:Комната')
    cam([pivot[0], pivot[1] - 900, 700], [38, 90])
    ed.shot('1_turned')
    mid = [(east['a'][0] + east['b'][0]) / 2, (east['a'][1] + east['b'][1]) / 2]
    hp = arrow(east['ent'], (pivot[0], pivot[1], 0))
    check(hp is not None, f'the turned east wall has its arrow: {hp}')
    if hp:
        out = [c * 48, s * 48]
        push(hp, (mid[0] + out[0], mid[1] + out[1], east['top'] + 10))
        pl2 = group_of(g1, 'found')
        ws2 = group_of(g1, 'wall')
        east2 = max(ws2, key=lambda w: local(rel(w['a']), c, s)[0] + local(rel(w['b']), c, s)[0])
        ex2 = local(rel(east2['a']), c, s)[0]
        lb1 = box([local(rel(p), c, s) for p in pl2[0]['poly']]) if len(pl2) == 1 else None
        check(ex2 > ex + 16, f'the east wall went out along its turned normal: {ex:.1f} -> {ex2:.1f}')
        check(lb1 and abs(lb1[2] - (ex2 + east2['t'] / 2 + LEDGE)) < 0.05 and all(abs(lb1[k] - lb0[k]) < 0.05 for k in (0, 1, 3)),
              f'the plinth side under it went with it, square to the walls, the rest stayed: {lb0} -> {lb1}')
        ed.shot('2_turned_pushed')
        ctrl('z')
        pl3 = group_of(g1, 'found')
        check(len(pl3) == 1 and all(abs(a - b) < 0.05 for a, b in zip(box([local(rel(p), c, s) for p in pl3[0]['poly']]), lb0)), 'one Ctrl+Z: wall and plinth back')

    # 2. two rooms on one block; the first deleted with the brush tool
    R1, R2 = ((128, -448), (384, -256)), ((384, -448), (640, -256))
    seen = {p['group'] for p in parts('wall')}
    ed.house(op='room', a=list(R1[0]), b=list(R1[1]))
    ga = next(iter({p['group'] for p in parts('wall')} - seen))
    seen.add(ga)
    ed.house(op='room', a=list(R2[0]), b=list(R2[1]))
    gb = next(iter({p['group'] for p in parts('wall')} - seen))
    blocks = [p for p in parts('found') if p['group'] in (ga, gb)]
    bx = box(blocks[0]['poly']) if blocks else None
    check(len(blocks) == 1 and bx[0] < R1[0][0] and bx[2] > R2[1][0], f'one joined block under both: {[(b["group"], box(b["poly"])) for b in blocks]}')
    cam([384, -1300, 700], [35, 90])
    ed.shot('3_two_rooms')
    ed.key('q', frames=8)
    gone = [s for p in parts() if p['group'] == ga and p['kind'] != 'found' for s in p['solids']]
    ed.call(cmd='brush', op='select', ids=gone)
    ed.settle(4)
    ed.key('Delete', frames=12)
    if ed.rect('ask:all') is not None:
        ed.click('ask:all')
        ed.settle(8)
    left = [p for p in parts() if p['group'] == ga]
    blocks = [p for p in parts('found') if box(p['poly'])[2] > R2[1][0]]
    check(not left, f'the first room is gone with the brush tool: {[(p["kind"], p["group"]) for p in left]}')
    check(len(blocks) == 1 and blocks[0]['group'] == gb, f'the block stays, now the second room\'s: {[(b["group"], box(b["poly"])) for b in blocks]}')
    ed.shot('4_first_deleted')
    wb = group_of(gb, 'wall')
    shared = [w for w in wb if w['a'][0] == w['b'][0] == R1[1][0]]
    check(len(wb) == 4 and len(shared) == 1, f'the wall the second room leans on stays, now its own: {len(wb)} walls, shared {len(shared)}')
    ctrl('z')
    back = [p for p in parts() if p['group'] == ga]
    check(len([p for p in back if p['kind'] == 'wall']) == 4 and len(group_of(gb, 'wall')) == 3, f'one Ctrl+Z: the first room back with its four walls ({len(back)} parts)')
    ctrl('y')
    check(len(group_of(gb, 'wall')) == 4 and not [p for p in parts() if p['group'] == ga], 'Ctrl+Y: deleted again, the second room closed')
    # the second room's east wall pushed out: the block follows
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    # a closed room: the cursor over its middle gives its arrows
    cam([512, -700, 900], [62, 90])
    east = next(w for w in group_of(gb, 'wall') if w['a'][0] == R2[1][0] and w['b'][0] == R2[1][0])
    hp = arrow(east['ent'], ((R2[0][0] + R2[1][0]) / 2, (R2[0][1] + R2[1][1]) / 2, 0))
    check(hp is not None, 'the second room\'s east arrow')
    if hp is None:
        i = info()
        print('   handles', i['handles'], 'kind', i['kind'], 'hint', i['hint'], 'east', east['ent'])
        ed.shot('5_no_arrow')
    if hp:
        b0 = box(blocks[0]['poly'])
        push(hp, (R2[1][0] + 64, (R2[0][1] + R2[1][1]) / 2, east['top'] + 10))
        nb = [p for p in parts('found') if p['group'] == gb]
        b1 = box(nb[0]['poly']) if len(nb) == 1 else None
        check(b1 and abs(b1[2] - (b0[2] + 64)) < 0.5 and abs(b1[0] - b0[0]) < 0.5, f'the block\'s east side followed: {b0} -> {b1}')
        ed.shot('5_second_pushed')
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    before = sorted((p['kind'], p['group'], str(p.get('poly'))) for p in parts('found'))
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    after = sorted((p['kind'], p['group'], str(p.get('poly'))) for p in parts('found'))
    check(after == before, f'reopened: the plinths as saved ({len(after)})')
finally:
    if ed:
        ed.stop()

r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace')
check(r.returncode == 0, 'vbsp++ on the saved map: nothing reported')
if r.returncode != 0:
    print(r.stdout[-2000:])
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    os.remove(MAP)
sys.exit(1 if FAILS else 0)
