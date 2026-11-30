"""«На землю» (End) under a terrain ceiling (review N10), through input. The sandbox map gets, in the air, a floor
box (top 640) and above it a box whose bottom face is a displacement (a cave ceiling at 690). A barrel set down
from inside that gap must land on the floor, not be sent up through the ceiling; a barrel sunk into the
generator's hill must still come up onto it (g0 checks that one too).
usage: python g1.py <tag>"""
import os, re, shutil, sys
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 'g1'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
pri = open(W + '/pristine/rp_widowsfield_a1.vmf', encoding='utf-8').read()
nid = [2_100_000]


def i():
    nid[0] += 1
    return nid[0]


def side(p, m, disp=''):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{m}"\n'
            f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n{disp}\t\t}}\n')


def rows(name, row, n):
    return f'\t\t\t\t{name}\n\t\t\t\t{{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{row}"\n' for r in range(n)) + '\t\t\t\t}\n'


def disp(x, y, z):
    return ('\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t"power" "2"\n' f'\t\t\t\t"startposition" "[{x} {y} {z}]"\n' '\t\t\t\t"flags" "0"\n'
            '\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
            + rows('normals', ' '.join(['0 0 -1'] * 5), 5) + rows('distances', ' '.join(['0'] * 5), 5)
            + rows('offsets', ' '.join(['0 0 0'] * 5), 5) + rows('offset_normals', ' '.join(['0 0 -1'] * 5), 5)
            + rows('alphas', ' '.join(['0'] * 5), 5) + rows('triangle_tags', ' '.join(['1'] * 8), 4)
            + '\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "' + ' '.join(['-1'] * 10) + '"\n\t\t\t\t}\n\t\t\t}\n')


def box(x0, y0, z0, x1, y1, z1, mat, bottom_disp=False):
    s = f'\tsolid\n\t{{\n\t\t"id" "{i()}"\n'
    s += side(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mat)
    s += side(f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', mat, disp(x0, y0, z0) if bottom_disp else '')
    for p in (f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})',
              f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})'):
        s += side(p, 'TOOLS/TOOLSNODRAW')
    return s + '\t}\n'


X0, Y0 = -1600, 4800
FLOOR, CEIL = 640, 690
extra = [box(X0, Y0, 576, X0 + 512, Y0 + 512, FLOOR, 'WIDOWSFIELD/FIELD_G'),
         box(X0, Y0, CEIL, X0 + 512, Y0 + 512, CEIL + 64, 'WIDOWSFIELD/CAVE_ROCK', bottom_disp=True)]
at = pri.index('\n}\n', pri.index('\nworld\n')) + 1
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(pri[:at] + ''.join(extra) + pri[at:])
shutil.copy2(f'{W}/pristine/.snapshot.json', f'{W}/edit/.snapshot.json')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
tr = T.Terrain(W + '/pristine/rp_widowsfield_a1.vmf')

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='tool', name='select')
    barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']

    def ent(n):
        return e.call(cmd='list', expr=f'id={n}', limit=1)['entities'][0]

    def end_key(n, name, cam):
        e.call(cmd='select', ids=[n])
        e.call(cmd='camera', pos=cam, ang=[8, 0])
        e.settle(8)
        e.inp({'move': [700, 400]}, {'key': 'End'}, frames=6)
        e.settle(6)
        print(e.shot(name))
        return ent(n)

    cx, cy = X0 + 256, Y0 + 256
    b = e.call(cmd='place', model=barrel, pos=[cx, cy, FLOOR + 6], ground=False)['id']
    q0 = ent(b)
    h = q0['box'][1][2] - q0['box'][0][2]
    print(f'barrel {h:.0f} high, base {q0["box"][0][2]:.1f}; gap {CEIL - FLOOR}')
    check(q0['box'][1][2] < CEIL, 'the barrel fits in the gap')
    q = end_key(b, 'cave', [cx - 360, cy, FLOOR + 30])
    check(abs(q['box'][0][2] - FLOOR) < 1.0, f'under the terrain ceiling: base {q["box"][0][2]:.1f} on the floor {FLOOR}')

    # sunk into the generator's hill: still comes up
    hx, hy = -1280, 5376
    gh = tr.height(hx, hy)
    s = e.call(cmd='place', model=barrel, pos=[hx, hy, gh - 30], ground=False)['id']
    q = end_key(s, 'buried', [hx - 360, hy, gh + 120])
    bx = q['box']
    hs = [tr.height((bx[0][0] + bx[1][0]) / 2 + dx, (bx[0][1] + bx[1][1]) / 2 + dy) for dx in (-8, 0, 8) for dy in (-8, 0, 8)]
    g = max(v for v in hs if v is not None)
    check(abs(bx[0][2] - g) < 6, f'sunk into the hill comes up: base {bx[0][2]:.1f}, ground {g:.1f}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
