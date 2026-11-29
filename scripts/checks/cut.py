"""Compiles a piece of a map with vbsp++ in the sandbox: the world brushes inside a box, sealed in a skybox hull,
with a player start above the ground. Proves sculpted displacements compile: no displacement errors, no leak.
usage: python cut.py <vmf> <x0,y0,x1,y1> <out dir>   (prints the verdict; exit 1 on a problem)"""
import os, re, subprocess, sys
sys.path.insert(0, os.path.dirname(__file__))
import terrain_h as T

VBSP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows/vbsp++.exe'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'

src, box, out = sys.argv[1], tuple(map(float, sys.argv[2].split(','))), sys.argv[3]
os.makedirs(out, exist_ok=True)
text = open(src, encoding='utf-8', errors='replace').read()
w0 = text.index('\nworld\n')
w1 = text.index('\nentity\n', w0) if '\nentity\n' in text[w0:] else len(text)
world = text[w0:w1]

solids, lo, hi = [], [1e9] * 3, [-1e9] * 3
for m in re.finditer(r'\n\tsolid\n\t\{\n.*?\n\t\}(?=\n)', world, re.S):
    body = m.group(0)
    pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
    if not pts:
        continue
    bl = [min(p[k] for p in pts) for k in range(3)]
    bh = [max(p[k] for p in pts) for k in range(3)]
    if bl[0] >= box[0] and bh[0] <= box[2] and bl[1] >= box[1] and bh[1] <= box[3] and 'TOOLS/TOOLSSKYBOX' not in body.upper():
        solids.append(body)
        lo = [min(a, b) for a, b in zip(lo, bl)]
        hi = [max(a, b) for a, b in zip(hi, bh)]
assert solids, 'no brushes in the box'
ndisp = sum(b.count('dispinfo') for b in solids)

nid = [900000]


def next_id():
    nid[0] += 1
    return nid[0]


def block(x0, y0, z0, x1, y1, z1, mat):
    planes = [f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})',
              f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', f'({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})',
              f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', f'({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})']
    s = f'\n\tsolid\n\t{{\n\t\t"id" "{next_id()}"\n'
    for p in planes:
        s += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{next_id()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat}"\n'
              f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')
    return s + '\t}'


x0, y0, z0 = [int(v) - 64 for v in lo]
x1, y1, z1 = [int(v) + 64 for v in hi]
t, S = 16, 'TOOLS/TOOLSSKYBOX'
hull = [block(x0 - t, y0 - t, z0 - t, x1 + t, y1 + t, z0, S), block(x0 - t, y0 - t, z1, x1 + t, y1 + t, z1 + t, S),
        block(x0 - t, y0 - t, z0, x0, y1 + t, z1, S), block(x1, y0 - t, z0, x1 + t, y1 + t, z1, S),
        block(x0, y0 - t, z0, x1, y0, z1, S), block(x0, y1, z0, x1, y1 + t, z1, S)]

ter = T.Terrain(src)
cx, cy = (box[0] + box[2]) / 2, (box[1] + box[3]) / 2
gz = ter.height(cx, cy)
pz = min((gz if gz is not None else lo[2]) + 64, z1 - 80)
name = os.path.splitext(os.path.basename(src))[0] + '_cut'
vmf = os.path.join(out, name + '.vmf')
head = text[:text.index('\nworld\n')]
wh = re.match(r'\nworld\n\{\n(?:\t"[^"]*" "[^"]*"\n)*', world).group(0)
doc = (head + wh + ''.join(solids) + ''.join(hull) + '\n}\n'
       f'entity\n{{\n\t"id" "{next_id()}"\n\t"classname" "info_player_start"\n\t"origin" "{cx} {cy} {pz}"\n\t"angles" "0 0 0"\n}}\n'
       f'entity\n{{\n\t"id" "{next_id()}"\n\t"classname" "light_environment"\n\t"origin" "{cx} {cy} {z1 - 32}"\n\t"angles" "-60 30 0"\n'
       '\t"_light" "255 255 255 200"\n\t"_ambient" "128 128 128 50"\n\t"pitch" "-60"\n}\n')
open(vmf, 'w', encoding='utf-8', newline='\n').write(doc)
log = os.path.join(out, name + '.vbsp.log')
sys.path.insert(0, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen')
from sites.pipeline import search_dirs     # the map's own materials, as the generator's compile finds them
p = subprocess.run([VBSP, '-game', GAME, '-insert_search_path', ','.join(str(d) for d in search_dirs()), '-nodisp4virtualmesh', vmf[:-4]], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)
txt = p.stdout.decode('utf-8', 'replace')
open(log, 'w', encoding='utf-8').write(txt)
bad = [ln for ln in txt.splitlines() if re.search(r'displac|leak|error|\*\*\*|failed', ln, re.I) and 'Finding displacement neighbors' not in ln]
leaked = 'LEAKED' in txt.upper() or os.path.exists(vmf[:-4] + '.lin')
bsp = os.path.exists(vmf[:-4] + '.bsp')
print(f'{name}: {len(solids)} brushes, {ndisp} displacements; exit {p.returncode}; bsp {bsp}; leak {leaked}')
for ln in bad[:12]:
    print('   ', ln)
print('log', log)
ok = p.returncode == 0 and bsp and not leaked and not bad
print('CUT OK' if ok else 'CUT FAIL')
sys.exit(0 if ok else 1)
