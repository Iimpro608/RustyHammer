"""«Вырезать форму…» on plain blocks, through real input on the sbhouse test map:
- a round hole (smoothness 24) through a wall's front face: card button, centre pressed on the face, dragged
  to the radius, «Вырезать дыру»;
- a rectangular hole through a second wall;
- a hole by six points (an L, closed by a click on the first point) through a third wall;
- «Оставить только это» with five points (a notched outline, closed with Enter) on the top of a slab.
Asserted in the editor: the pieces are one thing (one entity, a click takes them all), one Ctrl+Z gives the
block back, Ctrl+Y the pieces. Asserted in the saved map: every side makes a face, the pieces are convex,
sampled points are in one piece outside the outline and in none inside it (the other way round for «Оставить»),
no t-junction among the drawn faces, no two pieces vbsp would merge, the front faces stay one plane. Reopened:
the same pieces. Draft compile: vbsp++ quiet, and primitive indices (BSP lump 39, the patches vbsp makes for
t-junctions) against the same map compiled before the cuts.
usage: h17_cut_shape.py [scale]"""
import math, os, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F
from bsp_lumps import lumps

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h17_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
BASE = f'{W}/maps/{tag}_base.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))
MAT = 'BRICK/BRICKWALL001A'
# corners of the blocks: walls 256 along x, 16 thick, 192 high; a slab 256 x 256 x 16
# C stands on a raised block's height: the ground there rises over 60
A, B, C = (200, 200, 0), (600, 200, 0), (1000, 200, 128)
D = (200, 600, 0)
R = 48  # the circle's radius


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def shape():
    return (ed.ui() or {}).get('shape') or {}


def wait(cond, secs=10):
    t0 = time.time()
    while time.time() - t0 < secs:
        if cond():
            return True
        ed.settle(2)
    return cond()


def press_chip(name):
    r = ed.rect(name)
    ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'press': 'left'}, {'release': 'left'}, frames=4)


def sel():
    return ed.call(cmd='brush', op='info')


def open_tool(at):
    """The block under the world point `at` picked by a click, then «Вырезать форму…» on its card."""
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    ed.inp({'move': px(at)[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    picked = sel()['ids']
    ed.click('brush:shapecut', frames=8)
    ok = wait(lambda: bool(shape()))
    return picked, ok


def owner(i):
    return ed.call(cmd='brush', op='text', brush=i)['owner']


def pieces_in(lo, hi):
    """Brushes of the saved map lying wholly in the box."""
    text = open(MAP, encoding='utf-8', errors='replace').read()
    out = []
    for kv, sols in F.parse(text):
        for s in sols:
            fs = [p for f in F.faces(s) for p in f]
            if fs and all(lo[k] - 0.01 <= p[k] <= hi[k] + 0.01 for p in fs for k in range(3)):
                out.append((kv, s))
    return out


def convex(s):
    pts = [p for f in F.faces(s) for p in f]
    return all(F.dot(sd['n'], p) - sd['d'] < 1e-3 for sd in s['sides'] for p in pts)


def in_poly(p, poly):
    c = False
    n = len(poly)
    for i in range(n):
        a, b = poly[i], poly[(i + 1) % n]
        if (a[1] > p[1]) != (b[1] > p[1]) and p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]):
            c = not c
    return c


def near_line(p, poly, m):
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        if F.seg_dist([p[0], p[1], 0], [a[0], a[1], 0], [b[0], b[1], 0]) < m:
            return True
    return False


def judge(label, sols, lo, hi, uv, hole, keep, front_n):
    """sols: the block's pieces; uv(p) -> point in the face's plane; hole(q) -> 1 inside, 0 outside, None on the edge."""
    bad = [s['id'] for s in sols if not F.valid(s) or not convex(s)]
    check(sols and not bad, f'{label}: {len(sols)} pieces, valid and convex: {bad}')
    wrong, n_in, n_out = [], 0, 0
    steps = 29
    for i in range(steps):
        for j in range(steps):
            for k in range(5):
                p = [lo[0] + (hi[0] - lo[0]) * (i + 0.37) / steps, lo[1] + (hi[1] - lo[1]) * (j + 0.41) / steps, lo[2] + (hi[2] - lo[2]) * (k + 0.29) / 5]
                h = hole(uv(p))
                if h is None or F.near_face(sols, p):
                    continue
                want = (1 if h else 0) if keep else (0 if h else 1)
                got = sum(1 for s in sols if F.inside(s, p))
                n_in += h
                n_out += 1 - h
                if got != want:
                    wrong.append((round(p[0], 1), round(p[1], 1), round(p[2], 1), got))
    check(not wrong and n_in > 20 and n_out > 20, f'{label}: sampled points in the right number of pieces (in the outline {n_in}, outside {n_out}): wrong {wrong[:5]}')
    tj = F.t_junctions(sols)
    check(not tj, f'{label}: no corner of a drawn face on an edge of another ({len(tj)}): {[tuple(round(c, 2) for c in v) for v, *_ in tj[:4]]}')
    same = F.merging(sols)
    check(not same, f'{label}: no two pieces vbsp would merge: {same[:3]}')
    planes = F.coplanar(sols, MAT, front_n)
    check(len(planes) == 1, f'{label}: the front faces are one plane: {planes}')


def after_cut(label, before_ids):
    """The pieces are selected, one entity, a click takes all of them."""
    s = sel()
    ids = s['ids']
    owners = {owner(i) for i in ids}
    check(len(ids) > 1 and not set(ids) & set(before_ids) and len(owners) == 1 and None not in owners, f'{label}: {len(ids)} new pieces, one entity: {owners}')
    return ids


def save():
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    return not ed.call(cmd='status')['unsaved']


result = {}
STAGES = []


def stage(name):
    ed.call(cmd='tool', name='select')
    save()
    p = f'{W}/maps/{tag}_after_{name}.vmf'
    shutil.copy2(MAP, p)
    STAGES.append((name, p))
try:
    ed.wait_loaded()
    time.sleep(2)
    for lo, size in ((A, (256, 16, 192)), (B, (256, 16, 192)), (C, (256, 16, 192)), (D, (256, 256, 16))):
        ed.call(cmd='brush', op='box', lo=list(lo), hi=[lo[0] + size[0], lo[1] + size[1], lo[2] + size[2]], material=MAT)
    ed.call(cmd='tool', name='select')
    check(save(), 'blocks saved before the cuts')
    shutil.copy2(MAP, BASE)

    # 1. a round hole through the front of wall A
    x0, y0, z0 = A
    cam([x0 + 128.37, y0 - 430.41, 136.73], [6.3, 90.2])
    picked, ok = open_tool((x0 + 20, y0, 100))
    check(ok and len(picked) == 1 and ed.call(cmd='status').get('tool', 'ShapeCut') is not None, f'«Вырезать форму…» on the card opens the tool for block {picked}')
    block_a = picked[0] if picked else None
    text_a = ed.call(cmd='brush', op='text', brush=block_a)['text'] if block_a else ''
    press_chip('shape:kind:circle')
    press_chip('shape:smooth:24')
    check(shape().get('kind') == 'circle' and shape().get('smooth') == 24, f'circle, smoothness 24: {shape().get("kind")} {shape().get("smooth")}')
    pc, pr = px((x0 + 128, y0 - 0.5, 96), (x0 + 128 + R, y0 - 0.5, 96))
    ed.inp({'move': pc}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pr, 'frames': 16}}, {'wait': 4}, frames=4)
    s = shape()
    ed.shot('a_drag')
    check(s.get('centre') == [x0 + 128, 96] and s.get('pointer') == [x0 + 128 + R, 96], f'centre and radius on the grid while dragging: {s.get("centre")} {s.get("pointer")}')
    ed.inp({'release': 'left'}, frames=8)
    check(wait(lambda: shape().get('outline') and shape().get('preview', 0) > 0), f'outline put down, preview of {shape().get("preview")} pieces, why {shape().get("why")}')
    ed.shot('a_preview')
    ed.click('shape:do:hole', frames=10)
    check(wait(lambda: len(sel()['ids']) > 1), 'cut')
    ids_a = after_cut('round hole', picked)
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    ed.inp({'move': px((x0 + 10, y0, 10))[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    check(sorted(sel()['ids']) == sorted(ids_a), f'a click on one piece takes all {len(ids_a)}: {len(sel()["ids"])}')
    # one undo gives the block back as it was, redo the pieces
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    ok, back = ed.try_call(cmd='brush', op='text', brush=block_a)
    gone = all(not ed.try_call(cmd='brush', op='text', brush=i)[0] for i in ids_a)
    check(ok and back['text'] == text_a and gone, 'one Ctrl+Z: the block is back byte for byte, the pieces gone')
    ed.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    check(all(ed.try_call(cmd='brush', op='text', brush=i)[0] for i in ids_a) and not ed.try_call(cmd='brush', op='text', brush=block_a)[0], 'Ctrl+Y: the pieces again')
    ed.key('Escape')
    cam([x0 + 128, y0 - 300, 96], [0, 90])
    ed.shot('a_front')
    cam([x0 - 60, y0 - 50, 140], [10, 30])
    ed.shot('a_graze')
    stage('a')

    # 2. a rectangular hole through wall B
    x0, y0, z0 = B
    cam([x0 + 128.37, y0 - 430.41, 136.73], [6.3, 90.2])
    picked, ok = open_tool((x0 + 20, y0, 100))
    check(ok and len(picked) == 1, f'tool open on block B {picked}')
    press_chip('shape:kind:rect')
    pc, pr = px((x0 + 128, y0 - 0.5, 96), (x0 + 128 + 40, y0 - 0.5, 96 + 32))
    ed.inp({'move': pc}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pr, 'frames': 16}}, {'wait': 4}, {'release': 'left'}, frames=8)
    check(wait(lambda: shape().get('preview', 0) > 0), f'rectangle put down: {shape().get("outline")} why {shape().get("why")}')
    ed.click('shape:do:hole', frames=10)
    check(wait(lambda: len(sel()['ids']) > 1), 'cut')
    after_cut('rectangular hole', picked)
    ed.key('Escape')
    cam([x0 + 128, y0 - 300, 96], [0, 90])
    ed.shot('b_front')
    stage('b')

    # 3. a hole by six points, an L, closed by a click on the first point
    x0, y0, z0 = C
    cam([x0 + 128.37, y0 - 430.41, z0 + 96.73], [0.3, 90.2])
    picked, ok = open_tool((x0 + 20, y0, z0 + 100))
    check(ok and len(picked) == 1, f'tool open on block C {picked}')
    press_chip('shape:kind:points')
    L = [(64, 32), (160, 32), (160, 64), (96, 64), (96, 144), (64, 144)]
    for u, v in L:
        ed.inp({'move': px((x0 + u, y0 - 0.5, z0 + v))[0]}, {'wait': 3}, {'click': 'left'}, frames=6)
        time.sleep(0.5)
    s = shape()
    check(len(s.get('points') or []) == 6, f'six points on the face: {s.get("points")}')
    ed.shot('c_points')
    ed.inp({'move': px((x0 + L[0][0], y0 - 0.5, z0 + L[0][1]))[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    check(wait(lambda: shape().get('preview', 0) > 0), f'closed by a click on the first point: outline {shape().get("outline")} why {shape().get("why")}')
    ed.shot('c_preview')
    ed.click('shape:do:hole', frames=10)
    check(wait(lambda: len(sel()['ids']) > 1), 'cut')
    after_cut('L by points', picked)
    ed.key('Escape')
    cam([x0 + 128, y0 - 300, z0 + 96], [0, 90])
    ed.shot('c_front')
    stage('c')

    # 4. «Оставить только это» with five points on the top of slab D, closed with Enter
    x0, y0, z0 = D
    cam([x0 + 128.3, y0 - 160.4, 420.7], [62, 90.2])
    picked, ok = open_tool((x0 + 20, y0 + 20, 16))
    check(ok and len(picked) == 1, f'tool open on slab D {picked}')
    press_chip('shape:kind:points')
    P = [(64, 64), (192, 64), (192, 192), (128, 128), (64, 192)]
    for u, v in P:
        ed.inp({'move': px((x0 + u, y0 + v, 16.5))[0]}, {'wait': 3}, {'click': 'left'}, frames=6)
        time.sleep(0.5)
    # Backspace takes the last one back, it is clicked again
    ed.key('Backspace')
    check(len(shape().get('points') or []) == 4, f'Backspace took the last point back: {shape().get("points")}')
    ed.inp({'move': px((x0 + P[-1][0], y0 + P[-1][1], 16.5))[0]}, {'wait': 3}, {'click': 'left'}, frames=6)
    ed.key('Enter', frames=8)
    check(wait(lambda: shape().get('outline') is not None), f'closed with Enter: {shape().get("outline")} why {shape().get("why")}')
    r = ed.rect('shape:do:keep')
    ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 6}, frames=8)
    check(wait(lambda: shape().get('preview', 0) > 0), f'preview of what is kept: {shape().get("preview")}')
    ed.shot('d_preview')
    ed.click('shape:do:keep', frames=10)
    check(wait(lambda: len(sel()['ids']) > 1), 'kept')
    after_cut('keep a notched outline', picked)
    check(sel().get('off_turn') == 0, f'the card does not call the cut pieces turned off the right angle: {sel().get("off_turn")}')
    ed.key('Escape')
    cam([x0 + 128, y0 - 200, 300], [45, 90])
    ed.shot('d_top')

    ed.call(cmd='tool', name='select')
    check(save(), 'saved')

    def judge_all(stage):
        x0, y0, z0 = A
        sols = [s for kv, s in pieces_in([x0, y0, 0], [x0 + 256, y0 + 16, 192])]
        n = 24
        rr = R / math.cos(math.pi / n)

        def circ(q):
            d = math.hypot(q[0] - (x0 + 128), q[1] - 96)
            return 1 if d < R - 1 else 0 if d > rr + 1 else None
        judge(f'{stage} round hole', sols, [x0, y0, 0], [x0 + 256, y0 + 16, 192], lambda p: (p[0], p[2]), circ, False, [0, -1, 0])
        result[f'{stage}A'] = len(sols)
        x0, y0, z0 = B
        sols = [s for kv, s in pieces_in([x0, y0, 0], [x0 + 256, y0 + 16, 192])]
        rect = lambda q: 1 if (x0 + 89 < q[0] < x0 + 167 and 65 < q[1] < 127) else 0 if not (x0 + 87 < q[0] < x0 + 169 and 63 < q[1] < 129) else None
        judge(f'{stage} rectangular hole', sols, [x0, y0, 0], [x0 + 256, y0 + 16, 192], lambda p: (p[0], p[2]), rect, False, [0, -1, 0])
        x0, y0, z0 = C
        sols = [s for kv, s in pieces_in([x0, y0, z0], [x0 + 256, y0 + 16, z0 + 192])]
        poly = [(x0 + u, z0 + v) for u, v in L]
        lh = lambda q: None if near_line(q, poly, 1.0) else (1 if in_poly(q, poly) else 0)
        judge(f'{stage} L hole', sols, [x0, y0, z0], [x0 + 256, y0 + 16, z0 + 192], lambda p: (p[0], p[2]), lh, False, [0, -1, 0])
        x0, y0, z0 = D
        sols = [s for kv, s in pieces_in([x0, y0, 0], [x0 + 256, y0 + 256, 16])]
        poly = [(x0 + u, y0 + v) for u, v in P]
        kh = lambda q: None if near_line(q, poly, 1.0) else (1 if in_poly(q, poly) else 0)
        judge(f'{stage} kept outline', sols, [x0, y0, 0], [x0 + 256, y0 + 256, 16], lambda p: (p[0], p[1]), kh, True, [0, 0, 1])
        ents = {kv.get('id') for kv, s in pieces_in([x0, y0, 0], [x0 + 256, y0 + 256, 16])}
        check(len(ents) == 1 and all(kv.get('rh_cut') == '1' for kv, s in pieces_in([x0, y0, 0], [x0 + 256, y0 + 256, 16])), f'{stage}: the kept pieces are one func_detail marked as one cut: {ents}')

    judge_all('saved:')
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    x0, y0, z0 = A
    cam([x0 + 128.37, y0 - 430.41, 136.73], [6.3, 90.2])
    ed.call(cmd='tool', name='select')
    ed.inp({'move': px((x0 + 10, y0, 10))[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    check(len(sel()['ids']) == result.get('saved:A'), f'reopened: a click takes the {result.get("saved:A")} pieces of the round hole: {len(sel()["ids"])}')
    ed.key('Escape')
    cam([x0 + 128, y0 - 300, 96], [0, 90])
    ed.shot('reopen_a')
finally:
    ed.stop()


# h_vbsp.py compiles into its own fixed folder, not under WF_HOUSE_SB
VBSP_OUT = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse/vbsp'


def compile_(path):
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), path], capture_output=True, text=True, errors='replace')
    bsp = f'{VBSP_OUT}/' + os.path.splitext(os.path.basename(path))[0] + '.bsp'
    return r, (lumps(bsp) if os.path.exists(bsp) else None)


r0, l0 = compile_(BASE)
r1, l1 = compile_(MAP)
print(r1.stdout[-1200:])
check(r1.returncode == 0, 'vbsp++ on the saved map: no leak, no bad or tiny brush, no warning')
if l0 and l1:
    d = l1['primindices'] - l0['primindices']
    for name, p in STAGES:
        print(f'info: primindices after case {name}:', (compile_(p)[1] or {}).get('primindices'))
    print(f'info: primindices before the cuts {l0["primindices"]}, after {l1["primindices"]}; brushes {l0["brushes"]} -> {l1["brushes"]}')
    check(d <= 0, f'no new t-junction patches in the BSP (lump 39): {d:+d}')
else:
    check(False, f'both maps compiled: {bool(l0)} {bool(l1)}')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
