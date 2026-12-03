"""«Что это?»: the label next to the cursor says «Рельеф», «Вода» or «Блок», a model keeps its own name, the
status line names terrain after a click, and «Показать рельеф» (Ctrl+K) tints the patches. Real input."""
import math, os, re, sys
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't1'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
tr = T.Terrain(VMF)
text = open(VMF, encoding='utf-8', errors='replace').read()
water = None
for m in re.finditer(r'"plane" "\(([^)]*)\) \(([^)]*)\) \(([^)]*)\)"\s*\n\s*"material" "[^"]*WATER', text, re.I):
    pts = [list(map(float, m.group(k).split())) for k in (1, 2, 3)]
    if len({p[2] for p in pts}) != 1:
        continue
    c = [sum(p[0] for p in pts) / 3, sum(p[1] for p in pts) / 3, pts[0][2]]
    h = tr.height(c[0], c[1])
    if h is not None and h < c[2] - 16:
        water = c
        break

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='tool', name='select')
    # centre of the 3D view between the tool strip and the side panel (logical pixels, 1600x900 window)
    v = e.rect('view') or [88, 38, 1228, 873]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def aim(p, dist=500, pitch=35, yaw=0):
        a, y = math.radians(pitch), math.radians(yaw)
        pos = [p[0] - dist * math.cos(a) * math.cos(y), p[1] - dist * math.cos(a) * math.sin(y), p[2] + dist * math.sin(a)]
        e.call(cmd='camera', pos=pos, ang=[pitch, yaw])
        e.settle(8)
        e.inp({'move': [cx + 3, cy]}, {'move': [cx, cy]}, frames=10)
        return e.ui()

    # terrain at the hump
    x, y = 1000, 4250
    u = aim([x, y, tr.height(x, y)])
    s = u.get('surface') or {}
    check(s.get('kind') == 'terrain' and s.get('text', '').startswith('Рельеф') and not u.get('hover'), f'terrain under the cursor: {s}, hover {u.get("hover")}')
    check(u.get('surface_label') is True, 'the label is drawn')
    print(e.shot('terrain'))
    e.inp({'sleep': 600}, frames=4)
    # the map's ground is taken by a click: no refusal on the status line, and the click selects it
    note = (e.call(cmd='explain') or {}).get('note') or {}
    check('Рельеф' not in ((note.get('why') or {}).get('text') or ''), f'no «cannot be selected» after resting: {note}')
    e.inp({'click': 'left'}, frames=6)
    g = e.call(cmd='ground_sel', op='info')
    check(g.get('count', 0) > 0 and g.get('seed') == s.get('solid'), f'a click takes the ground under the cursor: {g.get("count")} squares, seed {g.get("seed")}')
    e.key('Escape', frames=4)

    # a rock model: its own name, no surface label
    rocks = e.call(cmd='list', expr='class=prop_static & model~rock', limit=400)['entities']
    trees = e.call(cmd='list', expr='layer=trees', limit=20000)['entities']
    def lonely(q):
        o = q['origin']
        return all((t['origin'][0] - o[0]) ** 2 + (t['origin'][1] - o[1]) ** 2 > 700 ** 2 for t in trees)
    r = next(q for q in sorted(rocks, key=lambda q: -(q['box'][1][2] - q['box'][0][2])) if lonely(q))
    b = r['box']
    # a cluster of stones has ground between them in the middle of its box: aim at points across the top
    # until the cursor is on stone, the way a hand would
    for fx, fy in [(0.5, 0.5), (0.35, 0.5), (0.65, 0.5), (0.5, 0.35), (0.5, 0.65), (0.3, 0.3), (0.7, 0.7), (0.3, 0.7), (0.7, 0.3)]:
        u = aim([b[0][0] + (b[1][0] - b[0][0]) * fx, b[0][1] + (b[1][1] - b[0][1]) * fy, b[1][2] - 4], dist=500, pitch=70)
        if u.get('hover'):
            break
    check(u.get('hover') and 'камень' in u['hover'][0].lower() and u.get('surface_label') is False, f'rock model: hover {u.get("hover")}, surface label {u.get("surface_label")}')
    print(e.shot('rock'))

    # water
    u = aim(water, dist=600, pitch=45)
    s = u.get('surface') or {}
    check(s.get('kind') == 'water' and s.get('text') == 'Вода', f'water: {s}')
    print(e.shot('water'))

    # a roof: a block
    u = aim([-9300, 12000, 786], dist=500, pitch=50)
    s = u.get('surface') or {}
    check(s.get('kind') == 'block' and s.get('text', '').startswith('Блок'), f'roof: {s}, hover {u.get("hover")}')
    print(e.shot('block'))

    # «Показать рельеф» through the command finder, seen from a low camera
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Показать рельеф'}, frames=4)
    e.inp({'key': 'Enter'}, frames=10)
    u = e.ui()
    check(u.get('terrain_view') is True, f'«Рельеф» view on: {u.get("terrain_view")}')
    e.call(cmd='camera', pos=[x - 1400, y - 300, tr.height(x, y) + 160], ang=[6, 10])
    e.settle(20)
    print(e.shot('tint_low'))
    e.call(cmd='camera', pos=[x - 2500, y, tr.height(x, y) + 1800], ang=[35, 0])
    e.settle(20)
    print(e.shot('tint_high'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
