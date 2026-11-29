"""«Новый рельеф» through real input: one 512×512 piece of the generator's ground is taken out of the map, then the
hole is drawn over again with Ctrl+K → «Новый рельеф» and a mouse drag. The new terrain must meet its four
neighbours with no gap (every border vertex on the neighbour's edge), show the estimate while dragging, be one undo
step, and compile."""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import seams

tag = sys.argv[1] if len(sys.argv) > 1 else 't3n'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{W}/pristine/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
X0, Y0, X1, Y1 = -1536, 5120, -1024, 5632
text = open(VMF, encoding='utf-8').read()
m = re.search(r'"startposition" "\[' + str(X0) + r'(?:\.0+)? ' + str(Y0) + r'(?:\.0+)? ', text)
a = text.rindex('\n\tsolid\n', 0, m.start())
b = text.index('\n\t}\n', m.start()) + 3
hole = text[:a] + '\n' + text[b:]
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(hole)
BOX = (X0 - 300, Y0 - 300, X1 + 300, Y1 + 300)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return open(VMF, encoding='utf-8').read()
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    u0 = e.call(cmd='status')['undo']
    e.call(cmd='camera', pos=[(X0 + X1) / 2, (Y0 + Y1) / 2, 1900], ang=[89, 90])
    e.settle(16)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Новый рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui()['terrain_new']['drawing'], 'Ctrl+K «Новый рельеф» arms the drawing')

    def at(px, py):
        e.inp({'move': [px, py]}, {'wait': 2}, frames=4)
        return e.ui()['terrain_new']['cur']
    def aim(x, y, sx, sy):
        """The window point whose ground hit is (x, y): Newton steps on the measured hit, from the side (sx, sy) the
        ground is on (the hole itself has no ground under it)."""
        q = [cx + sx * 150, cy + sy * 150]
        for _ in range(8):
            h0, h1, h2 = at(*q), at(q[0] + 20 * sx, q[1]), at(q[0], q[1] + 20 * sy)
            if None in (h0, h1, h2):
                q = [q[0] + 40 * sx, q[1] + 40 * sy]
                continue
            j = [[(h1[0] - h0[0]) / (20 * sx), (h2[0] - h0[0]) / (20 * sy)], [(h1[1] - h0[1]) / (20 * sx), (h2[1] - h0[1]) / (20 * sy)]]
            det = j[0][0] * j[1][1] - j[0][1] * j[1][0]
            ex, ey = x - h0[0], y - h0[1]
            if abs(ex) < 4 and abs(ey) < 4:
                return q
            q = [q[0] + (ex * j[1][1] - ey * j[0][1]) / det, q[1] + (j[0][0] * ey - j[1][0] * ex) / det]
        raise RuntimeError(f'could not aim at {x} {y}: last {q} {at(*q)}')
    a_ = aim(X0 - 4, Y0 - 4, -1, 1)
    b_ = aim(X1 + 4, Y1 + 4, 1, -1)
    print('aimed', at(*a_), at(*b_))
    print('drag', a_, '->', b_)
    e.call(cmd='input', steps=[{'move': a_}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b_, 'frames': 30}}, {'wait': 4}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(4)
    print('while dragging', e.ui()['terrain_new'])
    est = e.rect('terrain_new:estimate')
    check(est is not None, 'the estimate shows while dragging')
    tn = e.ui()['terrain_new']
    check(tn.get('rect') == [X0, Y0, X1, Y1], f'the rectangle on the grid while dragging: {tn.get("rect")}')
    print(e.shot('dragging'))
    e.call(cmd='input', steps=[{'release': 'left'}, {'wait': 6}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    e.settle(10)
    tn = e.ui()['terrain_new']
    check(not tn['drawing'] and tn['last'] and tn['last'].isdigit(), f'released: made {tn["last"]}')
    check(e.call(cmd='status')['undo'] == u0 + 1, 'one undo step')
    t1 = save(e)
    sid = int(tn['last'])
    blk = t1[t1.index(f'\n\tsolid\n\t{{\n\t\t"id" "{sid}"\n'):]
    blk = blk[:blk.index('\n\t}\n')]
    check(re.findall(r'"power" "(\d)"', blk) == ['3'] and f'({X0} {Y1} ' in blk, 'one square of power 3 exactly over the hole')
    pr = seams.pairs(VMF, BOX)
    new_i = None
    import terrain_h as T
    ps = T.Terrain(VMF).patches
    for i, p in enumerate(ps):
        if abs(p.x0 - X0) < 0.01 and abs(p.y0 - Y0) < 0.01 and abs(p.x1 - X1) < 0.01 and abs(p.y1 - Y1) < 0.01:
            new_i = i
    mine = {k: g for k, g in pr.items() if new_i in (k[1], k[3])}
    apart = {k: g for k, g in mine.items() if 0.01 < g <= seams.NEAR}
    print('meetings of the new square:', len(mine), 'apart:', len(apart), sorted(apart.values())[-3:])
    check(len(mine) >= 9 and not apart, 'every border vertex meets the neighbours with no gap')
    shutil.copy2(VMF, W + '/new_terrain.vmf')
    e.call(cmd='camera', pos=[X1 + 700, (Y0 + Y1) / 2, 520], ang=[18, 180])
    e.settle(20)
    print(e.shot('low'))
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    t2 = save(e)
    check(t2 == hole, 'Ctrl+Z gives the file with the hole back byte for byte')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
