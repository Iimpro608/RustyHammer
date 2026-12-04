"""«Рельеф» brush through real input: tool from Ctrl+K, wheel and Shift+wheel, a raise stroke across patches of
different power (T-junctions), seams closed in the saved file, only the touched rows rewritten, things on the
ground follow, one undo step brings the file back. Then a paint stroke changes only alphas."""
import json, math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T
import seams

tag = sys.argv[1] if len(sys.argv) > 1 else 't2'
# `grid`: the same strokes with «Сетка на земле» on, which follows the ground
grid = 'grid' in sys.argv[2:]
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
for f in ('owner_edits.json',):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
orig_text = open(VMF, encoding='utf-8').read()
C = (-1216.0, 5504.0)         # plateau where patches of 32- and 64-unit spacing meet
R = 256.0
BOX = (C[0] - R - 70, C[1] - R - 70, C[0] + R + 70, C[1] + R + 70)
tr0 = T.Terrain(VMF)
z0 = tr0.height(*C)
pairs0 = seams.pairs(VMF, BOX)


def solids(text):
    out = {}
    for m in re.finditer(r'\n(\t)solid\n\t\{\n\t\t"id" "(\d+)"\n', text):
        end = text.find('\n\t}\n', m.end())
        out[m.group(2)] = text[m.start():end]
    return out


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    s = None
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            # the report window over the map: read it, then «Понятно»
            e.settle(4)
            u = e.ui()
            if (u.get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)
    # what held it: still working, or waiting on a window nobody answered
    print('last status:', {k: s.get(k) for k in ('busy', 'unsaved', 'msg', 'status', 'modal', 'window')} if s else None)
    print('windows open:', sorted(k for k in (e.ui().get('rects') or {}) if k.endswith(':window') or ':ok' in k or ':yes' in k)[:20])
    print(e.shot('save_stuck'))
    raise RuntimeError('save did not finish')


sp = W + '/settings.json'
st0 = json.load(open(sp, encoding='utf-8')) if os.path.exists(sp) else {}
st0['ground_grid'] = grid
json.dump(st0, open(sp, 'w', encoding='utf-8'), ensure_ascii=False, indent=2)
e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    # the camera draws the whole window behind the panels: its centre is the window's
    rects = e.ui().get('rects') or {}
    ww, wh = e.window()
    cx, cy = ww / 2, wh / 2

    # things standing in the brush area, before
    ents = e.call(cmd='list', expr='class=prop_static', limit=20000)['entities']
    near = {q['id']: q for q in ents if (q['origin'][0] - C[0]) ** 2 + (q['origin'][1] - C[1]) ** 2 < (R * 0.9) ** 2}
    print('things near the centre:', len(near))
    # setup: a barrel standing at the centre of the stroke
    barrel = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[C[0] + 20, C[1], z0 + 40], ground=True)['id']
    bz0 = [q for q in e.call(cmd='list', expr=f'id={barrel}')['entities']][0]['origin'][2]
    undo_setup = e.call(cmd='status')['undo']

    pitch, dist = 40, 900
    a = math.radians(pitch)
    e.call(cmd='camera', pos=[C[0] - dist * math.cos(a), C[1], z0 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    u = e.ui()
    check(u.get('tool') == 'Terrain', f'tool from Ctrl+K: {u.get("tool")}')
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    tt = e.ui()['terrain_tool']
    at = tt.get('at') or [0, 0, 0]
    check(abs(at[0] - C[0]) < 40 and abs(at[1] - C[1]) < 40, f'brush on the ground under the cursor: {at}')

    e.inp({'wheel': 2}, frames=4)
    r2 = e.ui()['terrain_tool']['radius']
    e.inp({'key_down': 'Shift'}, {'wheel': 1}, {'key_up': 'Shift'}, frames=4)
    tt = e.ui()['terrain_tool']
    check(abs(r2 - 256 * 1.15 ** 2) < 1 and abs(tt['radius'] - r2) < 1e-3 and tt['strength'] == 40, f'wheel: radius 256 -> {r2:.1f}, Shift+wheel: strength 35 -> {tt["strength"]}, radius kept {tt["radius"]:.1f}')
    e.inp({'wheel': -2}, {'key_down': 'Shift'}, {'wheel': -1}, {'key_up': 'Shift'}, frames=4)
    tt = e.ui()['terrain_tool']
    check(abs(tt['radius'] - 256) < 0.5 and tt['strength'] == 35, f'back to 256 / 35: {tt["radius"]:.1f} / {tt["strength"]}')
    print(e.shot('brush'))

    if grid:
        gg = e.ui().get('ground_grid') or {}
        check(gg.get('on') and (gg.get('lines') or 0) > 0, f'the ground grid is drawn: {gg}')
    undo0 = e.call(cmd='status')['undo']
    check(undo0 == undo_setup, 'nothing else in the history')
    # a raise stroke: press, drag across, let go
    e.call(cmd='input', steps=[{'move': [cx - 60, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 60, cy], 'ms': 833}}, {'wait': 4}, {'release': 'left'}])
    fps = []
    while e.call(cmd='status')['input_pending']:
        s = e.call(cmd='status')
        if s.get('fps'):
            fps.append(s['fps'])
        time.sleep(0.05)
    e.settle(10)
    st = e.call(cmd='status')
    tt = e.ui()['terrain_tool']
    check(st['undo'] == undo0 + 1, f'one stroke, one undo step: {undo0} -> {st["undo"]}')
    check(tt['dabs'] > 20 and not tt['stroking'], f'dabs {tt["dabs"]}, stroke over')
    print('fps during the stroke:', fps[-10:])
    late = fps[len(fps) // 3:]
    check(late and sum(late) / len(late) >= 30, f'frame rate while sculpting (at least 30): mean {sum(late) / max(1, len(late)):.0f}, min {min(late) if late else None}')
    bz1 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    e.call(cmd='camera', pos=[C[0] - 700, C[1] - 120, z0 + 120], ang=[6, 8])
    e.settle(30)
    print(e.shot('raised_low'))
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Показать рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=10)
    e.call(cmd='camera', pos=[C[0] - 560, C[1] - 260, z0 + 60], ang=[4, 22])
    e.settle(30)
    print(e.shot('raised_tint_low'))
    e.call(cmd='camera', pos=[C[0] - 120, C[1] - 700, z0 + 900], ang=[52, 80])
    e.settle(30)
    print(e.shot('raised_tint_high'))
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Показать рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=10)

    save(e)
    text1 = open(VMF, encoding='utf-8').read()
    shutil.copy2(VMF, W + '/sculpted.vmf')        # for the round-trip check (rt.py)
    tr1 = T.Terrain(VMF)
    z1 = tr1.height(*C)
    check(z1 - z0 > 20, f'ground at the centre raised: {z0:.1f} -> {z1:.1f}')
    pairs1 = seams.pairs(VMF, BOX)
    new = seams.opened(pairs0, pairs1)
    w0, t0, n0 = seams.worst(pairs0)
    w1, t1, n1 = seams.worst(pairs1)
    print(f'seams around the stroke: before weld {w0:.3f} tjoint {t0:.3f} ({n0} gaps), after weld {w1:.3f} tjoint {t1:.3f} ({n1})')
    check(not new, f'no seam opened or widened ({len(pairs0)} meetings of patches checked): {new[:4]}')
    s0, s1 = solids(orig_text), solids(text1)
    changed = [k for k in s0 if s0[k] != s1.get(k)]
    rows_only = all(all(re.fullmatch(r'\t*"row\d+" "[^"]*"', x) for x, y in zip(s0[k].split('\n'), s1[k].split('\n')) if x != y) and s0[k].count('\n') == s1[k].count('\n') for k in changed)
    check(changed and rows_only and len(s0) == len(s1), f'{len(changed)} brushes changed, only their rows: {rows_only}')
    outside = [k for k in changed if 'dispinfo' not in s0[k]]
    check(not outside, f'only terrain brushes touched: {outside[:5]}')
    moved = e.call(cmd='list', expr='class=prop_static', limit=20000)['entities']
    moved = {q['id']: q for q in moved if q['id'] in near}
    follow = []
    for i, q in near.items():
        o0, o1 = q['origin'], moved[i]['origin']
        g0, g1 = tr0.height(o0[0], o0[1]), tr1.height(o0[0], o0[1])
        if g0 is not None and g1 is not None:
            follow.append((round(o1[2] - o0[2], 1), round(g1 - g0, 1)))
    print('things: moved by / ground moved by', follow)
    check(all(abs(m - g) < 1.5 for m, g in follow), 'things near the centre went up with the ground')
    gb0, gb1 = tr0.height(C[0] + 20, C[1]), tr1.height(C[0] + 20, C[1])
    check(abs((bz1 - bz0) - (gb1 - gb0)) < 2.0, f'the barrel went up with the ground: {bz1 - bz0:.1f} vs ground {gb1 - gb0:.1f}')

    # one undo brings it all back
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    bz2 = e.call(cmd='list', expr=f'id={barrel}')['entities'][0]['origin'][2]
    check(abs(bz2 - bz0) < 0.01, f'Ctrl+Z put the barrel back too: {bz2:.2f} vs {bz0:.2f}')
    e.call(cmd='undo')
    save(e)
    text2 = open(VMF, encoding='utf-8').read()
    check(text2 == orig_text, 'after Ctrl+Z (and the setup undone) the saved file is byte for byte the original')

    # paint: only alphas
    e.call(cmd='camera', pos=[C[0] - dist * math.cos(a), C[1], z0 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, frames=4)
    e.click('terrain:brush:paint')
    tt = e.ui()['terrain_tool']
    check(tt['brush'] == 'paint' and tt['pair'], f'paint brush, textures under it: {tt["pair"]}')
    print(e.shot('paint_card'))
    e.call(cmd='input', steps=[{'move': [cx - 40, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 40, cy], 'ms': 500}}, {'wait': 3}, {'release': 'left'}])
    e.settle(10)
    save(e)
    text3 = open(VMF, encoding='utf-8').read()
    c = solids(text3)
    ch = [k for k in s0 if s0[k] != c.get(k)]
    def block_of(s, name):
        return re.findall(r'\t*' + name + r'\n\t*\{\n(.*?)\n\t*\}', s, re.S)
    only_alpha = all(block_of(s0[k], 'distances') == block_of(c[k], 'distances') and block_of(s0[k], 'normals') == block_of(c[k], 'normals') and block_of(s0[k], 'alphas') != block_of(c[k], 'alphas') for k in ch)
    check(ch and only_alpha, f'paint changed alphas only, in {len(ch)} brushes')
    e.call(cmd='camera', pos=[C[0] - 500, C[1], z0 + 300], ang=[30, 0])
    e.settle(20)
    print(e.shot('painted'))

    # a stroke over a T-junction: 32-unit patches against 64-unit ones on the surface
    C2 = (800.0, 4352.0)
    BOX2 = (C2[0] - 330, C2[1] - 330, C2[0] + 330, C2[1] + 330)
    pa = seams.pairs(VMF, BOX2)
    z2 = T.Terrain(VMF).height(*C2)
    e.click('terrain:brush:raise')
    e.call(cmd='camera', pos=[C2[0] - dist * math.cos(a), C2[1], z2 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=4)
    print('brush at', e.ui()['terrain_tool']['at'])
    e.call(cmd='input', steps=[{'move': [cx - 30, cy - 20]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 30, cy + 20], 'ms': 500}}, {'wait': 3}, {'release': 'left'}])
    e.settle(10)
    save(e)
    pb = seams.pairs(VMF, BOX2)
    new = seams.opened(pa, pb)
    tj_a = {k: g for k, g in pa.items() if k[0] == 'tjoint' and g < seams.NEAR}
    moved = [k for k in tj_a if pb.get(k) is not None and abs(pb[k] - tj_a[k]) > 1e-6 or k in tj_a and tj_a[k] > 0.01 and pb.get(k, 1) <= 0.01]
    closed = [k for k in tj_a if tj_a[k] > 0.01 and pb.get(k, 1) <= 0.01]
    print(f'T-junction meetings in the box: {len(tj_a)}, changed {len(moved)}, gaps closed by the stroke {len(closed)}')
    check(not new, f'T-junction stroke: no seam opened or widened: {new[:4]}')
    check(T.Terrain(VMF).height(*C2) - z2 > 10, 'T-junction stroke raised the ground')
    e.call(cmd='camera', pos=[C2[0] - 520, C2[1] - 200, z2 + 90], ang=[8, 20])
    e.settle(20)
    print(e.shot('tjoint_low'))

    # holding the button in one place stops at a capped height; Shift held smooths the bump away
    C3 = (C[0], C[1] + 140)
    z3 = T.Terrain(VMF).height(*C3)
    e.call(cmd='camera', pos=[C3[0] - dist * math.cos(a), C3[1], z3 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=4)
    t0 = time.time()
    e.call(cmd='input', steps=[{'move': [cx, cy]}, {'wait': 2}, {'press': 'left'}, {'sleep': 10000}, {'release': 'left'}])
    while e.call(cmd='status')['input_pending']:
        time.sleep(0.05)
    held = time.time() - t0
    e.settle(10)
    save(e)
    z3h = T.Terrain(VMF).height(*C3)
    print(f'held {held:.1f} s in one place: ground {z3:.1f} -> {z3h:.1f}')
    check(60 < z3h - z3 <= 96.05, f'a long stationary press stops at the cap (96 units): +{z3h - z3:.2f} in {held:.1f} s')
    e.call(cmd='camera', pos=[C3[0] - 560, C3[1] - 200, z3 + 70], ang=[6, 20])
    e.settle(20)
    print(e.shot('hold_low'))
    e.call(cmd='camera', pos=[C3[0] - dist * math.cos(a), C3[1], z3 + dist * math.sin(a)], ang=[pitch, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, frames=4)
    e.call(cmd='input', steps=[{'key_down': 'Shift'}, {'move': [cx - 40, cy]}, {'wait': 2}, {'press': 'left'},
                               {'drag': {'to': [cx + 40, cy], 'ms': 1000}}, {'drag': {'to': [cx - 40, cy], 'ms': 1000}},
                               {'wait': 3}, {'release': 'left'}, {'key_up': 'Shift'}])
    smooth_seen = False
    while e.call(cmd='status')['input_pending']:
        tt = e.ui()['terrain_tool']
        smooth_seen |= bool(tt.get('stroking') and tt.get('smoothing'))
        time.sleep(0.05)
    e.settle(10)
    check(smooth_seen and e.ui()['terrain_tool']['brush'] == 'raise', 'Shift held: the stroke smoothed, the chosen brush stayed «Поднять»')
    save(e)
    z3s = T.Terrain(VMF).height(*C3)
    print(f'after the Shift stroke: {z3h:.1f} -> {z3s:.1f}')
    check(z3s < z3h - 3, f'Shift stroke lowered the bump: {z3h - z3:.1f} -> {z3s - z3:.1f} above the old ground')
    e.call(cmd='camera', pos=[C3[0] - 560, C3[1] - 200, z3 + 70], ang=[6, 20])
    e.settle(20)
    print(e.shot('smoothed_low'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
