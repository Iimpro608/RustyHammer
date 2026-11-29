"""T-junctions: a small map where a 64-unit terrain patch meets eight 32-unit ones along one border. A raise
stroke over that border through real input must leave every fine border vertex on the coarse edge, and the
saved file must change only the rows of the patches the brush reached."""
import math, os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import seams

tag = sys.argv[1] if len(sys.argv) > 1 else 't2t'
D = W + '/tj'
os.makedirs(D, exist_ok=True)
VMF = D + '/tj.vmf'
MAT = 'WIDOWSFIELD/FIELD_G'


def f(x, y):
    # linear in y along x = 1024, so the fine border vertices start exactly on the coarse edge
    return 40 + 0.05 * y + 30 * math.sin(x / 300.0)


def fmt(v):
    t = f'{v:.3f}'.rstrip('0').rstrip('.')
    return '0' if t == '-0' else t


ids = iter(range(2, 100000))


def box(x0, y0, x1, y1, power):
    zt, zb = 0, -64
    n = (1 << power) + 1
    sid = next(ids)
    sides = [
        (f'({x0} {y1} {zt}) ({x1} {y1} {zt}) ({x1} {y0} {zt})', True),
        (f'({x0} {y0} {zb}) ({x1} {y0} {zb}) ({x1} {y1} {zb})', False),
        (f'({x0} {y1} {zt}) ({x0} {y0} {zt}) ({x0} {y0} {zb})', False),
        (f'({x1} {y0} {zt}) ({x1} {y1} {zt}) ({x1} {y1} {zb})', False),
        (f'({x1} {y1} {zt}) ({x0} {y1} {zt}) ({x0} {y1} {zb})', False),
        (f'({x0} {y0} {zt}) ({x1} {y0} {zt}) ({x1} {y0} {zb})', False),
    ]
    out = [f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n']
    for plane, top in sides:
        out.append(f'\t\tside\n\t\t{{\n\t\t\t"id" "{next(ids)}"\n\t\t\t"plane" "{plane}"\n\t\t\t"material" "{MAT if top else "TOOLS/TOOLSNODRAW"}"\n'
                   f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "32"\n\t\t\t"smoothing_groups" "0"\n')
        if top:
            rows = lambda fn: ''.join(f'\t\t\t\t\t"row{r}" "{fn(r)}"\n' for r in range(n))
            xs = lambda c: x0 + (x1 - x0) * c / (n - 1)
            ys = lambda r: y0 + (y1 - y0) * r / (n - 1)
            out.append(f'\t\t\tdispinfo\n\t\t\t{{\n\t\t\t\t"power" "{power}"\n\t\t\t\t"startposition" "[{x0} {y0} {zt}]"\n\t\t\t\t"flags" "0"\n\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n')
            out.append('\t\t\t\tnormals\n\t\t\t\t{\n' + rows(lambda r: ' '.join(['0 0 1'] * n)) + '\t\t\t\t}\n')
            out.append('\t\t\t\tdistances\n\t\t\t\t{\n' + rows(lambda r: ' '.join(fmt(f(xs(c), ys(r))) for c in range(n))) + '\t\t\t\t}\n')
            out.append('\t\t\t\toffsets\n\t\t\t\t{\n' + rows(lambda r: ' '.join(['0 0 0'] * n)) + '\t\t\t\t}\n')
            out.append('\t\t\t\toffset_normals\n\t\t\t\t{\n' + rows(lambda r: ' '.join(['0 0 1'] * n)) + '\t\t\t\t}\n')
            out.append('\t\t\t\talphas\n\t\t\t\t{\n' + rows(lambda r: ' '.join(['0'] * n)) + '\t\t\t\t}\n')
            out.append('\t\t\t\ttriangle_tags\n\t\t\t\t{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{" ".join(["9"] * (2 * (n - 1)))}"\n' for r in range(n - 1)) + '\t\t\t\t}\n')
            out.append('\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "-1 -1 -1 -1 -1 -1 -1 -1 -1 -1"\n\t\t\t\t}\n\t\t\t}\n')
        out.append('\t\t}\n')
    out.append('\t}\n')
    return ''.join(out)


solids = box(0, 0, 1024, 1024, 4) + ''.join(box(1024, y, 1152, y + 128, 2) for y in range(0, 1024, 128))
text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8000"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + solids + '}\n'
        'entity\n{\n\t"id" "99999"\n\t"classname" "info_player_start"\n\t"origin" "512 512 128"\n\t"angles" "0 0 0"\n}\n')
open(VMF, 'w', encoding='utf-8', newline='\n').write(text)
p0 = seams.pairs(VMF)
tj0 = {k: g for k, g in p0.items() if k[0] == 'tjoint'}
print('T meetings in the made map:', len(tj0), 'worst', max(tj0.values()))
assert len(tj0) == 8 * 2 and max(tj0.values()) < 0.002

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='open', path=VMF, force=True)
    time.sleep(1)
    e.wait_loaded()
    e.settle(30)
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    C = (1024.0, 500.0)
    z = f(*C)
    a = math.radians(45)
    e.call(cmd='camera', pos=[C[0] - 900 * math.cos(a), C[1], z + 900 * math.sin(a)], ang=[45, 0])
    e.settle(10)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=4)
    at = e.ui()['terrain_tool']['at']
    check(at and abs(at[0] - C[0]) < 30 and abs(at[1] - C[1]) < 30, f'brush on the border: {at}')
    u = e.ui()
    print('before the stroke: tool', u.get('tool'), 'over_ui', u.get('over_ui'), 'popup', u.get('popup_open'), 'tour', u.get('tour'), 'pick', u.get('pick'))
    print(e.shot('before'))
    e.call(cmd='input', steps=[{'move': [cx, cy - 30]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx, cy + 90], 'frames': 40}}, {'wait': 3}, {'release': 'left'}])
    seen = set()
    while e.call(cmd='status')['input_pending']:
        u = e.ui()
        seen.add((u['terrain_tool']['stroking'], u['terrain_tool']['dabs'] > 0, u.get('over_ui'), (u.get('water_draw') or {}).get('drawing')))
        time.sleep(0.05)
    print('during the stroke (stroking, dabs, over_ui, water drawing):', seen)
    e.settle(10)
    st = e.call(cmd='status')
    print('stroke: dabs', e.ui()['terrain_tool']['dabs'], 'undo', st['undo'], 'unsaved', st['unsaved'])
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while e.call(cmd='status')['unsaved'] and time.time() - t0 < 60:
        time.sleep(0.2)
    p1 = seams.pairs(VMF)
    tj1 = {k: g for k, g in p1.items() if k[0] == 'tjoint'}
    import terrain_h as T
    t1 = T.Terrain(VMF)
    rise = t1.height(*C) - z
    check(rise > 5, f'the border raised by {rise:.1f}')
    check(len(tj1) == len(tj0) and max(tj1.values()) < 0.002, f'all {len(tj1)} T-junction vertices still on the coarse edge: worst gap {max(tj1.values()):.4f}')
    w1 = max(g for k, g in p1.items() if k[0] == 'weld')
    check(w1 < 0.002, f'shared corners equal: worst {w1:.4f}')
    e.call(cmd='camera', pos=[C[0] - 500, C[1] - 420, z + 70], ang=[8, 40])
    e.settle(20)
    print(e.shot('low'))
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Показать рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=10)
    e.call(cmd='camera', pos=[C[0] + 380, C[1] - 380, z + 160], ang=[18, 135])
    e.settle(20)
    print(e.shot('low_tint'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
