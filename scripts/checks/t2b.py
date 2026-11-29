"""The «Рельеф» brush does not sculpt through a floor (review N09), through input. The sandbox map gets a wooden
floor (a plain brush) 64 units over the generator's ground; the brush over that floor shows no ring and a stroke
there changes nothing, while the same stroke on open ground beside it raises the ground.
usage: python t2b.py <tag>"""
import math, os, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't2b'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
pri = open(W + '/pristine/rp_widowsfield_a1.vmf', encoding='utf-8').read()
tr = T.Terrain(W + '/pristine/rp_widowsfield_a1.vmf')
X0, Y0, X1, Y1 = -1450, 5200, -1100, 5550
top = max(tr.height(x, y) for x in range(X0, X1 + 1, 25) for y in range(Y0, Y1 + 1, 25)) + 64
Z0, Z1 = round(top), round(top) + 16
sides = [f'({X0} {Y1} {Z1}) ({X1} {Y1} {Z1}) ({X1} {Y0} {Z1})', f'({X0} {Y0} {Z0}) ({X1} {Y0} {Z0}) ({X1} {Y1} {Z0})',
         f'({X0} {Y1} {Z1}) ({X0} {Y0} {Z1}) ({X0} {Y0} {Z0})', f'({X1} {Y1} {Z0}) ({X1} {Y0} {Z0}) ({X1} {Y0} {Z1})',
         f'({X1} {Y1} {Z1}) ({X0} {Y1} {Z1}) ({X0} {Y1} {Z0})', f'({X1} {Y0} {Z0}) ({X0} {Y0} {Z0}) ({X0} {Y0} {Z1})']
floor = '\tsolid\n\t{\n\t\t"id" "2200000"\n' + ''.join(
    f'\t\tside\n\t\t{{\n\t\t\t"id" "{2200001 + k}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "WIDOWSFIELD/WOOD_PLANKS"\n'
    f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n'
    for k, p in enumerate(sides)) + '\t}\n'
at = pri.index('\n}\n', pri.index('\nworld\n')) + 1
for f in (VMF, W + '/edit/.snapshot.vmf'):
    open(f, 'w', encoding='utf-8', newline='\n').write(pri[:at] + floor + pri[at:])
shutil.copy2(f'{W}/pristine/.snapshot.json', f'{W}/edit/.snapshot.json')
if os.path.exists(f'{W}/owner_edits.json'):
    os.remove(f'{W}/owner_edits.json')
print(f'floor {X0},{Y0} .. {X1},{Y1} at {Z1}')

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2

    def look(x, y, z):
        pitch, dist = 40, 900
        a = math.radians(pitch)
        e.call(cmd='camera', pos=[x - dist * math.cos(a), y, z + dist * math.sin(a)], ang=[pitch, 0])
        e.settle(10)

    def stroke():
        u0 = e.call(cmd='status')['undo']
        e.call(cmd='input', steps=[{'move': [cx - 40, cy]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [cx + 40, cy], 'frames': 30}}, {'wait': 3}, {'release': 'left'}])
        while e.call(cmd='status')['input_pending']:
            time.sleep(0.05)
        e.settle(8)
        return e.call(cmd='status')['undo'] - u0

    mx, my = (X0 + X1) / 2, (Y0 + Y1) / 2
    look(mx, my, Z1)
    e.inp({'move': [cx, cy]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'Рельеф: лепить'}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)
    check(e.ui().get('tool') == 'Terrain', f'tool from Ctrl+K: {e.ui().get("tool")}')
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    tt = e.ui()['terrain_tool']
    print('over the floor:', tt.get('at'))
    print(e.shot('floor'))
    check(tt.get('at') is None, f'over the floor the brush finds no ground: {tt.get("at")}')
    check(stroke() == 0, 'a stroke over the floor changes nothing')
    gx, gy = mx, Y1 + 600
    look(gx, gy, tr.height(gx, gy))
    e.inp({'move': [cx + 2, cy]}, {'move': [cx, cy]}, frames=6)
    tt = e.ui()['terrain_tool']
    check(tt.get('at') is not None and abs(tt['at'][1] - gy) < 60, f'open ground beside it: brush at {tt.get("at")}')
    check(stroke() == 1, 'a stroke on open ground is one undo step')
    print(e.shot('open'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
