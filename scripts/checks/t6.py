"""Terrain in the limits window: a box top made into terrain of power 4 through real input raises the estimate of
«Displacement-поверхности» by 1, «Вершины рельефа» by 289 and «Треугольники рельефа» by 512; Ctrl+Z takes them
back. The window is opened from the status bar chip and shot."""
import os, shutil, sys
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *

tag = sys.argv[1] if len(sys.argv) > 1 else 't6'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{W}/pristine/{f}', f'{W}/edit/{f}')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
X0, Y0, Z = -1600, 4800, 700
planes = [f'({X0} {Y0 + 512} {Z}) ({X0 + 512} {Y0 + 512} {Z}) ({X0 + 512} {Y0} {Z})', f'({X0} {Y0} {Z - 64}) ({X0 + 512} {Y0} {Z - 64}) ({X0 + 512} {Y0 + 512} {Z - 64})',
          f'({X0} {Y0 + 512} {Z}) ({X0} {Y0} {Z}) ({X0} {Y0} {Z - 64})', f'({X0 + 512} {Y0} {Z}) ({X0 + 512} {Y0 + 512} {Z}) ({X0 + 512} {Y0 + 512} {Z - 64})',
          f'({X0 + 512} {Y0 + 512} {Z}) ({X0} {Y0 + 512} {Z}) ({X0} {Y0 + 512} {Z - 64})', f'({X0} {Y0} {Z}) ({X0 + 512} {Y0} {Z}) ({X0 + 512} {Y0} {Z - 64})']
box = '\tsolid\n\t{\n\t\t"id" "990001"\n' + ''.join(
    f'\t\tside\n\t\t{{\n\t\t\t"id" "{990002 + k}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "WIDOWSFIELD/FIELD_G"\n'
    '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n'
    for k, p in enumerate(planes)) + '\t}\n'
text = open(VMF, encoding='utf-8').read()
end = text.index('\n}\n', text.index('\nworld\n'))
text = text[:end + 1] + box + text[end + 1:]
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(text)


def est(e):
    # the port's own `id` field numbers the requests, so the whole table is read
    rows = {r['id']: r['estimate'] for r in e.call(cmd='limits')['limits']}
    return {k: rows[k] for k in ('dispinfo', 'dispverts', 'disptris')}


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2
    before = est(e)
    print('before:', before)
    check(all(v is not None for v in before.values()), 'every terrain row has an estimate')
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Грани'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    e.call(cmd='camera', pos=[X0 + 256, Y0 + 256, Z + 900], ang=[89, 90])
    e.settle(12)
    e.inp({'move': [cx, cy]}, {'wait': 2}, {'click': 'left'}, frames=8)
    e.click('disp:power4', frames=6)
    e.click('disp:make', frames=12)
    after = est(e)
    print('after:', after)
    check([after[k] - before[k] for k in ('dispinfo', 'dispverts', 'disptris')] == [1, 289, 512], 'power 4: +1 surface, +289 vertices, +512 triangles')
    e.click('status:limits', frames=12)
    print(e.shot('limits'))
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    check(est(e) == before, 'Ctrl+Z brings the estimates back')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
