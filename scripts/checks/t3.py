"""Faces into terrain through real input («Грани» tool, card block «Рельеф»): a 1024×512 box top becomes two
squares of power 3; a second box 8 units higher and power 4 is made next to it; «Сшить» brings their shared
border to one height (corners and T-junctions); «Убрать рельеф» gives the box back byte for byte; a triangle face,
a func_detail face and a nodraw face are refused in Russian; Ctrl+Z walks it all back; the result compiles."""
import math, os, re, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T
import seams

tag = sys.argv[1] if len(sys.argv) > 1 else 't3'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
GM = 'WIDOWSFIELD/FIELD_G'
X0, Y0, Z = -1600.0, 4800.0, 700.0          # in the air over the plateau, clear of everything
nid = [990000]


def i():
    nid[0] += 1
    return nid[0]


def side(p, m):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{m}"\n'
            f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')


def box(lo, hi, mats=None):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    m = mats or {}
    planes = [('top', f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})'), ('bottom', f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})'),
              ('w', f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})'), ('e', f'({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})'),
              ('n', f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})'), ('s', f'({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})')]
    sid = i()
    return sid, f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n' + ''.join(side(p, m.get(k, GM)) for k, p in planes) + '\t}\n'


def wedge(lo, hi):
    """A prism whose west and east ends are triangles."""
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    ym = (y0 + y1) / 2
    planes = [f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})',          # bottom
              f'({x0} {y0} {z0}) ({x0} {ym} {z1}) ({x1} {ym} {z1})',          # south slope
              f'({x1} {y1} {z0}) ({x1} {ym} {z1}) ({x0} {ym} {z1})',          # north slope
              f'({x0} {y1} {z0}) ({x0} {ym} {z1}) ({x0} {y0} {z0})',          # west triangle
              f'({x1} {y0} {z0}) ({x1} {ym} {z1}) ({x1} {y1} {z0})']          # east triangle
    sid = i()
    return sid, f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n' + ''.join(side(p, GM) for p in planes) + '\t}\n'


A, ta = box((X0, Y0, Z - 64), (X0 + 1024, Y0 + 512, Z))
B, tb = box((X0 + 1024, Y0, Z - 56), (X0 + 1536, Y0 + 512, Z + 8))
Wd, tw = wedge((X0, Y0 - 700, Z - 64), (X0 + 256, Y0 - 444, Z + 64))
N, tn = box((X0 + 400, Y0 - 700, Z - 64), (X0 + 656, Y0 - 444, Z), {'top': 'TOOLS/TOOLSNODRAW'})
D, td = box((X0 + 800, Y0 - 700, Z - 64), (X0 + 1056, Y0 - 444, Z))
text = open(VMF, encoding='utf-8').read()
w = text.index('\nworld\n')
end = text.index('\n}\n', w)
text = text[:end + 1] + ta + tb + tw + tn + text[end + 1:]
text = text.rstrip('\n') + f'\nentity\n{{\n\t"id" "{i()}"\n\t"classname" "func_detail"\n' + '\n'.join('\t' + l for l in td.rstrip('\n').split('\n')) + '\n}\n'
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(text)
orig = text


def solid_text(t, sid):
    m = re.search(r'\n(\t+)solid\n\1\{\n\1\t"id" "' + str(sid) + r'"\n.*?\n\1\}\n', t, re.S)
    return m.group(0) if m else None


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


def ctrl(e, k):
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Грани'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui().get('tool') == 'Faces', f'«Грани» from Ctrl+K: {e.ui().get("tool")}')

    def look_at(x, y, z, dist=900):
        e.call(cmd='camera', pos=[x, y, z + dist], ang=[89, 90])
        e.settle(12)

    def pick(x, y, z, add=False):
        look_at(x, y, z)
        steps = [{'move': [cx, cy]}, {'wait': 2}]
        if add:
            steps += [{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}]
        else:
            steps += [{'click': 'left'}]
        e.inp(*steps, frames=8)
        return e.call(cmd='disp', op='info')

    # refusals first: triangle, nodraw, func_detail
    a = math.radians(60)
    tri = (X0 - 1, Y0 - 572, Z)
    e.call(cmd='camera', pos=[X0 - 500, Y0 - 572, Z + 20], ang=[2, 0])
    e.settle(12)
    e.inp({'move': [cx, cy]}, {'wait': 2}, {'click': 'left'}, frames=8)
    r = e.call(cmd='disp', op='info')
    print('triangle pick:', r)
    check(r['faces'] and r['faces'][0][0] == Wd and r['ready'] == 0 and any('углов' in x for x in r['refusals']), f'the triangle end is refused: {r["refusals"]}')
    print(e.shot('refuse_triangle'))
    r = pick(X0 + 528, Y0 - 572, Z)
    check(r['faces'] and r['faces'][0][0] == N and any('служебная' in x for x in r['refusals']), f'the nodraw top is refused: {r["refusals"]}')
    r = pick(X0 + 928, Y0 - 572, Z)
    check(r['faces'] and r['faces'][0][0] == D and any('func_detail' in x for x in r['refusals']), f'the func_detail top is refused: {r["refusals"]}')
    print(e.shot('refuse_detail'))
    check(e.rect('disp:make') is None, 'no «Сделать рельефом» for a refused face')
    try:
        bad = e.call(cmd='disp', op='make')
    except Exception as x:
        bad = {'error': str(x)}
    check('error' in bad and 'func_detail' in json.dumps(bad, ensure_ascii=False), f'the port refuses it too: {bad}')

    # A: 1024×512 → two squares, power 3
    u0 = e.call(cmd='status')['undo']
    r = pick(X0 + 512, Y0 + 256, Z)
    check(r['faces'] == [[A, 0]] and r['ready'] == 1 and r['tiles'] == 2, f'box A top: ready, two squares: {r}')
    print(e.shot('card_a'))
    e.click('disp:make', frames=12)
    r = e.call(cmd='disp', op='info')
    t1 = save(e)
    sa = re.findall(r'"power" "(\d)"', solid_text(t1, A) or '')
    newids = [int(x) for x in re.findall(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"', t1)]
    tiles = [s for s in r['faces']]
    check(len(tiles) == 2 and r['displaced'] == 2 and sa == ['3'], f'two squares of power 3, both selected: {r["faces"]}, A powers {sa}')
    check(e.call(cmd='status')['undo'] == u0 + 1, 'one undo step')
    # B: power 4
    pick(X0 + 1280, Y0 + 256, Z + 8)
    e.click('disp:power4', frames=6)
    e.click('disp:make', frames=12)
    t2 = save(e)
    check(re.findall(r'"power" "(\d)"', solid_text(t2, B) or '') == ['4'], 'box B top is power 4')
    pa = seams.pairs(VMF, (X0 - 10, Y0 - 10, X0 + 1546, Y0 + 522))
    gaps = {k: g for k, g in pa.items() if 0.01 < g <= seams.NEAR}
    print('meetings before «Сшить»:', len(pa), 'apart:', len(gaps))
    look_at(X0 + 1024, Y0 + 256, Z, dist=1300)
    e.call(cmd='camera', pos=[X0 + 700, Y0 - 500, Z + 200], ang=[18, 60])
    e.settle(20)
    print(e.shot('before_sew'))
    # select the square of A next to B and B, then «Сшить»
    pick(X0 + 768, Y0 + 256, Z)
    pick(X0 + 1280, Y0 + 256, Z + 8, add=True)
    r = e.call(cmd='disp', op='info')
    check(r['displaced'] == 2, f'two terrain faces selected: {r["faces"]}')
    e.click('disp:sew', frames=12)
    t3 = save(e)
    shutil.copy2(VMF, W + '/made.vmf')        # for rt_disp.py and the compile
    open(W + '/made_base.vmf', 'w', encoding='utf-8', newline='\n').write(orig)
    pb = seams.pairs(VMF, (X0 - 10, Y0 - 10, X0 + 1546, Y0 + 522))
    open_ = {k: g for k, g in pb.items() if 0.01 < g <= seams.NEAR}
    # the ground far below the boxes is no seam of theirs and stays as it was
    def others(t):
        for s in (B, tiles[1][0]):
            t = t.replace(solid_text(t, s) or '\0', '\n')
        return t
    check(others(t3) == others(t2), 'only the two sewn squares changed in the file')
    check(gaps and not open_, f'«Сшить» closed every meeting on the border: before {len(gaps)} apart, after {len(open_)}')
    e.call(cmd='camera', pos=[X0 + 700, Y0 - 500, Z + 200], ang=[18, 60])
    e.settle(20)
    print(e.shot('after_sew'))
    # «Убрать рельеф» on B
    pick(X0 + 1280, Y0 + 256, Z + 8)
    e.click('disp:remove', frames=12)
    t4 = save(e)
    check(solid_text(t4, B) == solid_text(orig, B), 'B without its terrain is the original brush byte for byte')
    hist = [h['label'] for h in e.call(cmd='history')['items']][-4:] if 'items' in e.call(cmd='history') else e.call(cmd='history')
    print('history:', hist)
    for _ in range(4):
        ctrl(e, 'z')
    t5 = save(e)
    check(t5 == orig, 'Ctrl+Z ×4 gives the file back byte for byte')
    for _ in range(4):
        ctrl(e, 'y')
    t6 = save(e)
    check(t6 == t4, 'Ctrl+Y ×4 brings it all back')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
