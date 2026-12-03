"""What hovering «Проём» over plain blocks costs on a big map: a copy of the sbhouse test map with 20,000 blocks
written into it, a 200-thick block in front of the camera. Frame times while the pointer sweeps across the
block's face (the cut is worked out again whenever its place changes) against the same sweep over the empty
sky, with the tool on. Stops if the disk has under 20 GB free; the copy is deleted after.
usage: same_perf.py [seconds]"""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

SECS = float(sys.argv[1]) if len(sys.argv) > 1 else 6.0
MAP = f'{W}/maps/same_perf.vmf'
if shutil.disk_usage(W).free < 20 * 1024 ** 3:
    print('STOP: under 20 GB free on the disk')
    sys.exit(2)

_n = iter(range(200000, 10 ** 7))


def box(lo, hi, mat='CONCRETE/CONCRETEWALL001'):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    f = [f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})',
         f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', f'({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})',
         f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', f'({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})']
    t = f'\tsolid\n\t{{\n\t\t"id" "{next(_n)}"\n'
    for pl in f:
        t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{next(_n)}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{mat}"\n'
              '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
              '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
    return t + '\t}\n'


blocks = [box((-400, -1500, 0), (-144, -1300, 160), 'BRICK/BRICKWALL001')]
k = 0
for i in range(142):
    for j in range(141):
        if len(blocks) > 20000:
            break
        x, y = -1980 + i * 28, -1000 + j * 21
        blocks.append(box((x, y, 0), (x + 14, y + 10, 48)))
src = open(TESTMAP, encoding='utf-8', newline='').read().replace('\r\n', '\n')
i = src.index('"skyname"')
i = src.index('\n', i) + 1
open(MAP, 'w', encoding='utf-8', newline='\n').write(src[:i] + ''.join(blocks) + src[i:])
print(f'map: {len(blocks)} blocks added, {os.path.getsize(MAP) // 1048576} MB')

install_copy()
ed = Ed('same_perf', {'WF_SCALE': '1.0'}, args=(MAP,))
out = {}
try:
    ed.wait_loaded(600)
    time.sleep(3)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Проём')
    ed.click('build:op:door')
    ed.call(cmd='camera', pos=[-272, -1950, 110], ang=[6, 90])
    ed.settle(10)
    face = ed.house(op='screen', pts=[[-372, -1500, 60], [-172, -1500, 60], [-372, -1500, 2000], [-172, -1500, 2000]])['px']

    def sweep(a, b, label):
        ed.settle(10)
        ed.call(cmd='perf', reset=True)
        t0 = time.time()
        n = 0
        while time.time() - t0 < SECS:
            # 24 points across, there and back: the snapped place changes every few steps
            for s in list(range(25)) + list(range(24, -1, -1)):
                p = [a[0] + (b[0] - a[0]) * s / 24, a[1] + (b[1] - a[1]) * s / 24]
                ed.call(cmd='input', steps=[{'move': p}, {'wait': 1}])
                n += 1
        while ed.call(cmd='status')['input_pending']:
            time.sleep(0.02)
        r = ed.call(cmd='perf')
        info = ed.house(op='info')
        print(f'  {label}: avg {r.get("ms_avg")} ms, p50 {r.get("ms_p50")}, p99 {r.get("ms_p99")}, max {r.get("ms_max")}, {r.get("frames")} frames, {n} moves; plain {info.get("plain")}')
        return r

    # the first sweep warms the editor up and is not counted
    sweep(face[2], face[3], 'warm-up')
    for k in range(2):
        out[f'sky{k}'] = sweep(face[2], face[3], 'over the sky (idle)')
        out[f'block{k}'] = sweep(face[0], face[1], 'over the 200-thick block (hover)')
finally:
    ed.stop()
    os.remove(MAP)
    print('map copy deleted')
print('RESULT', {k: (v.get('ms_avg'), v.get('ms_p99')) for k, v in out.items()})
