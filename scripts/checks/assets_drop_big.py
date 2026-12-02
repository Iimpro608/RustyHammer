"""How long «Уронить» takes to gather the still world on a map the size of Widow's Field: 1600 displacement tiles
of power 4 (about 820 000 ground triangles), 5000 brushes and 2000 drums standing about. A drum in the middle is
dropped through the control port; the time to gather what stands round it is read from the editor's own report
and from the call. It lands on the ground. Usage: assets_drop_big.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'dropbig_{str(scale).replace(".", "")}'
install_copy()
GROUND = 'NATURE/BLENDGRASSGRAVEL001A'
TILE, N, POWER = 256, 40, 4
HALF = TILE * N // 2


def disp_top(solid, start, power=POWER):
    n = 2 ** power + 1
    rows = lambda name, row, k: f'\t\t\t\t{name}\n\t\t\t\t{{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{row}"\n' for r in range(k)) + '\t\t\t\t}\n'
    d = ('\t\t\tdispinfo\n\t\t\t{\n' + f'\t\t\t\t"power" "{power}"\n\t\t\t\t"startposition" "[{start[0]} {start[1]} {start[2]}]"\n'
         '\t\t\t\t"flags" "0"\n\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
         + rows('normals', ' '.join(['0 0 1'] * n), n) + rows('distances', ' '.join(['0'] * n), n)
         + rows('offsets', ' '.join(['0 0 0'] * n), n) + rows('offset_normals', ' '.join(['0 0 1'] * n), n)
         + rows('alphas', ' '.join(['0'] * n), n) + rows('triangle_tags', ' '.join(['9'] * (2 * (n - 1))), n - 1)
         + '\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "-1 -1 -1 -1 -1 -1 -1 -1 -1 -1"\n\t\t\t\t}\n\t\t\t}\n')
    first = solid.index('\t\t}\n')
    return solid[:first] + d + solid[first:]


sid = [10000]


def nid():
    sid[0] += 1
    return sid[0]


world = []
for i in range(N):
    for j in range(N):
        x, y = -HALF + i * TILE, -HALF + j * TILE
        world.append(disp_top(box(x, y, -16, x + TILE, y + TILE, 0, GROUND, nid()), (x, y, 0)))
for k in range(5000):
    x, y = -HALF + 64 + (k % 70) * 144, -HALF + 64 + (k // 70) * 144
    if abs(x) < 200 and abs(y) < 200:
        continue
    world.append(box(x, y, 0, x + 48, y + 48, 64 + (k % 5) * 16, WALL, nid()))
props = ''.join(f'entity\n{{\n\t"id" "{20000 + k}"\n\t"classname" "prop_physics"\n\t"model" "models/props_c17/oildrum001.mdl"\n'
                f'\t"angles" "0 {k * 13 % 360} 0"\n\t"origin" "{-HALF + 100 + (k % 45) * 225} {-HALF + 100 + (k // 45) * 225} 64"\n}}\n' for k in range(2000))
drum = 'entity\n{\n\t"id" "19999"\n\t"classname" "prop_physics"\n\t"model" "models/props_c17/oildrum001.mdl"\n\t"angles" "10 0 20"\n\t"origin" "0 0 150"\n}\n'
vmf = make_map('rhdropbig', props + drum, roof=False)
text = open(vmf, encoding='utf-8').read()
at = text.index('}\nentity\n{\n\t"id" "100"')
text = text[:at] + ''.join(world) + text[at:]
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(text)
print('map', os.path.getsize(vmf) >> 20, 'MB', flush=True)

ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded(timeout=900)
    ed.settle(60)
    ed.call(cmd='camera', pos=[0, -300, 260], ang=[30, 90])
    ed.settle(10)
    runs = []
    for n in range(3):
        t0 = time.time()
        r = ed.call(cmd='drop', op='start', ids=[19999])
        call_ms = (time.time() - t0) * 1000
        still = r.get('still') or {}
        last = {}
        t1 = time.time()
        while time.time() - t1 < 60:
            s = ed.call(cmd='drop', op='status')
            if not s.get('active') and s.get('last'):
                last = s['last']
                break
            time.sleep(0.1)
        runs.append((still.get('ms'), call_ms, still))
        print('start', n, json.dumps(still), f'call {call_ms:.0f} ms', 'landed', json.dumps(last.get('bodies')), flush=True)
        if n == 0:
            ed.shot('1_dropped')
        ed.ctrl('z', frames=10)
    gather = min(r[0] for r in runs if r[0] is not None)
    call = min(r[1] for r in runs)
    st = runs[-1][2]
    check(st.get('ground_tris', 0) > 0 and st.get('solids', 0) > 0 and st.get('models', 0) > 0, f'the ground, brushes and drums round it are taken in: {st}')
    check(gather < 100, f'gathering the still world round the drum takes under 100 ms: best {gather:.1f} ms of {[round(r[0] or 0, 1) for r in runs]}')
    print(f'the whole start call over the control port: best {call:.0f} ms', flush=True)
    b = (last.get('bodies') or [{}])[0]
    check(abs((b.get('low') or 99)) < 1.0, f'the drum lands on the ground: lowest point z {b.get("low")}')
finally:
    ed.stop()
finish()
if not FAILS:
    shutil.rmtree(f'{MAPS}/rhdropbig', ignore_errors=True)
