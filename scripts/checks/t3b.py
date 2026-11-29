"""The terrain budget through real input (review N14). The sandbox map is filled with small terrain squares far
below the play area until it is 2 under GMod's limit of 16384, and gets two boxes in the air: A, 1024×512 (its top
makes 2 squares) and B, 1536×512 (3 squares). «Сделать рельефом» on B is refused with the Russian limit message
and changes nothing; on A it fills the map exactly to the limit; then «Новый рельеф» over open ground is refused.
usage: python t3b.py <tag>"""
import json, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *

tag = sys.argv[1] if len(sys.argv) > 1 else 't3b'
LIMIT = 16384
VMF = W + '/edit/rp_widowsfield_a1.vmf'
pri = open(W + '/pristine/rp_widowsfield_a1.vmf', encoding='utf-8').read()
have = len(re.findall(r'\n\t+dispinfo\n', pri))
fill = LIMIT - 2 - have
nid = [2_000_000]


def i():
    nid[0] += 1
    return nid[0]


def side(p, m, disp=''):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{m}"\n'
            f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n{disp}\t\t}}\n')


def rows(name, row, n):
    return f'\t\t\t\t{name}\n\t\t\t\t{{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{row}"\n' for r in range(n)) + '\t\t\t\t}\n'


DISP2 = ('\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t"power" "2"\n\t\t\t\t"startposition" "[@x @y @z]"\n\t\t\t\t"flags" "0"\n'
         '\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
         + rows('normals', ' '.join(['0 0 1'] * 5), 5) + rows('distances', ' '.join(['0'] * 5), 5)
         + rows('offsets', ' '.join(['0 0 0'] * 5), 5) + rows('offset_normals', ' '.join(['0 0 1'] * 5), 5)
         + rows('alphas', ' '.join(['0'] * 5), 5) + rows('triangle_tags', ' '.join(['9'] * 8), 4)
         + '\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "' + ' '.join(['-1'] * 10) + '"\n\t\t\t\t}\n\t\t\t}\n')


def box(x0, y0, z0, x1, y1, z1, top, disp=False):
    d = DISP2.replace('@x', str(x0)).replace('@y', str(y0)).replace('@z', str(z1)) if disp else ''
    s = f'\tsolid\n\t{{\n\t\t"id" "{i()}"\n'
    s += side(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', top, d)
    s += side(f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', 'TOOLS/TOOLSNODRAW')
    s += side(f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', 'TOOLS/TOOLSNODRAW')
    s += side(f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})', 'TOOLS/TOOLSNODRAW')
    s += side(f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', 'TOOLS/TOOLSNODRAW')
    s += side(f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})', 'TOOLS/TOOLSNODRAW')
    return s + '\t}\n'


GM = 'WIDOWSFIELD/FIELD_G'
X0, Y0, Z = -1600, 4800, 700
extra = [box(X0, Y0, Z - 64, X0 + 1024, Y0 + 512, Z, GM), box(X0, Y0 + 1024, Z - 64, X0 + 1536, Y0 + 1536, Z, GM)]
A, B = int(re.search(r'"id" "(\d+)"', extra[0]).group(1)), int(re.search(r'"id" "(\d+)"', extra[1]).group(1))
for k in range(fill):
    x, y = -14000 + (k % 400) * 64, -14000 + (k // 400) * 64
    extra.append(box(x, y, -9000, x + 32, y + 32, -8992, GM, disp=True))
at = pri.index('\n}\n', pri.index('\nworld\n')) + 1
text = pri[:at] + ''.join(extra) + pri[at:]
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(text)
for f in ('.snapshot.json',):
    shutil.copy2(f'{W}/pristine/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
print(f'map: {have} + {fill} = {have + fill} terrain squares; A={A} B={B}')

e = Ed(tag)
try:
    e.wait_loaded(timeout=900)
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Грани'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui().get('tool') == 'Faces', f'«Грани» from Ctrl+K: {e.ui().get("tool")}')

    def pick(x, y, z):
        e.call(cmd='camera', pos=[x, y, z + 900], ang=[89, 90])
        e.settle(12)
        e.inp({'move': [cx, cy]}, {'wait': 2}, {'click': 'left'}, frames=8)
        return e.call(cmd='disp', op='info')

    u0 = e.call(cmd='status')['undo']
    r = pick(X0 + 768, Y0 + 1280, Z)
    print('B:', r)
    check(r['faces'] == [[B, 0]] and r['tiles'] == 3, f'B top picked, 3 squares: {r}')
    e.click('disp:make', frames=12)
    e.settle(6)
    print(e.shot('b_refused'))
    r = e.call(cmd='disp', op='info')
    check(r['displaced'] == 0 and e.call(cmd='status')['undo'] == u0, 'B: nothing made, no undo step')
    log = open(f'{W}/{tag}.err', encoding='utf-8', errors='replace').read()
    check(f'предел GMod — {LIMIT} участков, сейчас {LIMIT - 2}, добавилось бы 3' in log, 'the limit message, in Russian, with the numbers')
    r = pick(X0 + 512, Y0 + 256, Z)
    check(r['faces'] == [[A, 0]] and r['tiles'] == 2, f'A top picked, 2 squares: {r}')
    e.click('disp:make', frames=12)
    e.settle(6)
    r = e.call(cmd='disp', op='info')
    check(r['displaced'] == 2 and e.call(cmd='status')['undo'] == u0 + 1, f'A: exactly to the limit, made: {r}')
    ok, res = e.try_call(cmd='disp', op='new', rect=[-14000, 9000, -13936, 9064], at=-8992)
    print('new terrain at the limit:', ok, res)
    check(not ok and 'предел GMod' in res and e.call(cmd='status')['undo'] == u0 + 1, 'then «Новый рельеф» is refused too')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
