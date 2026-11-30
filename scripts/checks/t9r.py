"""«Новый рельеф» over ground that is already there, through real input: the drag is shown red, the release asks
whether to replace it, «Заменить землю» gives the ground inside the new-land shape (the Coons blend of its border,
computed here from the file independently), leaves the border and everything outside as it was, keeps the paint,
carries a barrel standing there, is one undo step, opens no seam; Ctrl+Z gives the file back byte for byte."""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import seams
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't9r'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{W}/pristine/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
# rolling field, one layer of ground, four patches meeting inside
X0, Y0, X1, Y1 = 10240, -2048, 10944, -1344
BOX = (X0 - 300, Y0 - 300, X1 + 300, Y1 + 300)
tr0 = T.Terrain(VMF)
pairs0 = seams.pairs(VMF, BOX)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return open(VMF, 'rb').read()
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def coons(x, y):
    """New land's start shape from the border of the rectangle in the file before the edit."""
    u, v = (x - X0) / (X1 - X0), (y - Y0) / (Y1 - Y0)
    S, N, Wf, E = tr0.height(x, Y0), tr0.height(x, Y1), tr0.height(X0, y), tr0.height(X1, y)
    c00, c10, c01, c11 = tr0.height(X0, Y0), tr0.height(X1, Y0), tr0.height(X0, Y1), tr0.height(X1, Y1)
    return (1 - v) * S + v * N + (1 - u) * Wf + u * E - ((1 - u) * (1 - v) * c00 + u * (1 - v) * c10 + (1 - u) * v * c01 + u * v * c11)


def inside(x, y):
    return X0 + 0.5 < x < X1 - 0.5 and Y0 + 0.5 < y < Y1 - 0.5


def alphas(text):
    return re.findall(r'\t+alphas\n\t+\{\n(?:\t+"row\d+" "[^"]*"\n)+', text)


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    cx, cy = e.centre()
    zc = tr0.height((X0 + X1) / 2, (Y0 + Y1) / 2)
    barrel = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[X0 + 200, Y0 + 260, zc + 60], ground=True)['id']
    # the drop to the ground lands as its own step once the model is in: wait for the history to settle
    n, t0 = -1, time.time()
    while time.time() - t0 < 20:
        e.settle(10)
        k = e.call(cmd='status')['undo']
        if k == n:
            break
        n = k
        time.sleep(0.5)
    b0 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin']
    before = save(e)
    u0 = e.call(cmd='status')['undo']
    e.call(cmd='camera', pos=[(X0 + X1) / 2, (Y0 + Y1) / 2, zc + 1900], ang=[89, 90])
    e.settle(16)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Новый рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui()['terrain_new']['drawing'], 'Ctrl+K «Новый рельеф» arms the drawing')

    def at(px, py):
        e.inp({'move': [px, py]}, {'wait': 2}, frames=4)
        return e.ui()['terrain_new']['cur']

    def aim(x, y):
        q = [cx, cy]
        for _ in range(10):
            h0, h1, h2 = at(*q), at(q[0] + 20, q[1]), at(q[0], q[1] + 20)
            j = [[(h1[0] - h0[0]) / 20, (h2[0] - h0[0]) / 20], [(h1[1] - h0[1]) / 20, (h2[1] - h0[1]) / 20]]
            det = j[0][0] * j[1][1] - j[0][1] * j[1][0]
            ex, ey = x - h0[0], y - h0[1]
            if abs(ex) < 4 and abs(ey) < 4:
                return q
            q = [q[0] + (ex * j[1][1] - ey * j[0][1]) / det, q[1] + (j[0][0] * ey - j[1][0] * ex) / det]
        raise RuntimeError(f'could not aim at {x} {y}: last {q} {at(*q)}')

    def drag(a_, b_):
        e.call(cmd='input', steps=[{'move': a_}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b_, 'ms': 500}}, {'wait': 4}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(4)
        return e.ui()['terrain_new']

    def release():
        e.call(cmd='input', steps=[{'release': 'left'}, {'wait': 6}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(10)
        return e.ui()['terrain_new']

    a_, b_ = aim(X0 - 3, Y0 - 3), aim(X1 + 3, Y1 + 3)
    tn = drag(a_, b_)
    check(tn.get('rect') == [X0, Y0, X1, Y1], f'the rectangle on the grid: {tn.get("rect")}')
    check(tn.get('overlap') and e.rect('terrain_new:overlap') is not None, f'the ground under it is shown red, and the line says it: {tn.get("overlap")}')
    print(e.shot('dragging'))
    tn = release()
    ask = tn.get('ask') or {}
    check(ask.get('rect') == [X0, Y0, X1, Y1] and not ask.get('partly_empty'), f'released over ground: asked, all of it ground: {ask}')
    check(e.rect('terrain_new:ask') and e.rect('terrain_new:replace') and e.rect('terrain_new:keep') and e.rect('terrain_new:partly_empty') is None, 'the question and its two buttons show')
    check(e.call(cmd='status')['undo'] == u0, 'nothing changes while asking')
    print(e.shot('ask'))
    e.click('terrain_new:replace', frames=10)
    t0 = time.time()
    while e.call(cmd='status')['busy'] and time.time() - t0 < 60:
        time.sleep(0.1)
    e.settle(6)
    tn = e.ui()['terrain_new']
    check(not tn['drawing'] and tn.get('ask') is None and tn.get('last') == 'заменено', f'«Заменить землю»: done, the drawing is over: {tn}')
    st = e.call(cmd='status')
    check(st['undo'] == u0 + 1, f'one undo step: {u0} -> {st["undo"]}')
    e.call(cmd='camera', pos=[(X0 + X1) / 2, Y0 - 700, zc + 900], ang=[50, 90])
    e.settle(20)
    print(e.shot('replaced'))
    after = save(e)
    shutil.copy2(VMF, W + '/replaced.vmf')

    tr1 = T.Terrain(VMF)
    worst_in, worst_out, n_in, rough0, rough1 = 0.0, 0.0, 0, 0.0, 0.0
    for p0, p1 in zip(tr0.patches, tr1.patches):
        for r in range(p0.n):
            for c in range(p0.n):
                x, y, z0 = p0.pos[r][c]
                z1 = p1.pos[r][c][2]
                if inside(x, y):
                    n_in += 1
                    g = coons(x, y)
                    worst_in = max(worst_in, abs(z1 - g))
                    rough0 += abs(z0 - g)
                    rough1 += abs(z1 - g)
                else:
                    worst_out = max(worst_out, abs(z1 - z0))
    print(f'vertices inside {n_in}: off the blend at most {worst_in:.3f}; mean off before {rough0 / max(1, n_in):.2f}, after {rough1 / max(1, n_in):.3f}; outside moved at most {worst_out:.4f}')
    check(n_in > 50 and worst_in < 0.1, f'inside: the new-land shape (Coons blend of the border), worst {worst_in:.3f}')
    check(rough0 / max(1, n_in) > 3, 'the ground there was not that shape before')
    check(worst_out < 0.01, f'the border and everything outside stay: {worst_out:.4f}')
    text0, text1 = before.decode('utf-8'), after.decode('utf-8')
    check(alphas(text0) == alphas(text1) and len(alphas(text0)) > 10, 'the paint (every alphas block) is the same')
    pairs1 = seams.pairs(VMF, BOX)
    new = seams.opened(pairs0, pairs1)
    check(not new, f'no seam opened ({len(pairs0)} meetings checked): {new[:4]}')
    b1 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin']
    g1 = tr1.height(b1[0], b1[1])
    g0 = tr0.height(b0[0], b0[1])
    print('barrel', b0, '->', b1, 'ground', g0, '->', g1)
    check(abs((b1[2] - g1) - (b0[2] - g0)) < 1.0 and abs(g1 - g0) > 2, f'the barrel stays on the ground: {b0[2] - g0:.1f} -> {b1[2] - g1:.1f} above it')

    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    back = save(e)
    check(back == before, 'Ctrl+Z gives the file back byte for byte')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
