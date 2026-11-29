"""What vbsp++ does with a box whose top is a displacement: the same sealed room compiled with a plain box and with
the box's top made into a displacement as the editor writes it (power 3, flat). Prints the BSP face counts and the
compile lines about displacements, so the card's wording rests on what the compiler did.
usage: python disp_rules.py <out dir>"""
import os, re, struct, subprocess, sys
sys.path.insert(0, os.path.dirname(__file__))
import water_rules as WR

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
WR.out = out
G = WR.GROUND


def disp_top(solid, power=3, start=(-256, -256, 64)):
    n = 2 ** power + 1
    rows = lambda name, row, k: f'\t\t\t\t{name}\n\t\t\t\t{{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{row}"\n' for r in range(k)) + '\t\t\t\t}\n'
    d = ('\t\t\tdispinfo\n\t\t\t{\n' + f'\t\t\t\t"power" "{power}"\n\t\t\t\t"startposition" "[{start[0]} {start[1]} {start[2]}]"\n'
         '\t\t\t\t"flags" "0"\n\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
         + rows('normals', ' '.join(['0 0 1'] * n), n) + rows('distances', ' '.join(['0'] * n), n)
         + rows('offsets', ' '.join(['0 0 0'] * n), n) + rows('offset_normals', ' '.join(['0 0 1'] * n), n)
         + rows('alphas', ' '.join(['0'] * n), n) + rows('triangle_tags', ' '.join(['9'] * (2 * (n - 1))), n - 1)
         + '\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "-1 -1 -1 -1 -1 -1 -1 -1 -1 -1"\n\t\t\t\t}\n\t\t\t}\n')
    first = solid.index('\t\t}\n')            # the end of the first side, the top
    return solid[:first] + d + solid[first:]


def faces_of(bsp):
    b = open(bsp, 'rb').read()
    off, ln, _, _ = struct.unpack_from('<iiii', b, 8 + 16 * 7)
    doff, dln, _, _ = struct.unpack_from('<iiii', b, 8 + 16 * 26)
    return ln // 56, dln // 176


ROOM = ((-1024, -512, -256), (1024, 512, 512))
box = WR.box((-256, -256, 0), (256, 256, 64), {'default': G})
maps = {'plain': WR.vmf('plain', WR.hull(*ROOM) + [box]), 'disp': WR.vmf('disp', WR.hull(*ROOM) + [disp_top(box)])}
search = ','.join(str(d) for d in WR.search_dirs())
for name, base in maps.items():
    p = subprocess.run([f'{WR.T}/vbsp++.exe', '-game', WR.GAME, '-insert_search_path', search, base], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)
    txt = p.stdout.decode('utf-8', 'replace')
    open(base + '.vbsp.log', 'w', encoding='utf-8').write(txt)
    lines = [ln.strip() for ln in txt.splitlines() if re.search(r'displac|non-quad|error|warning|leak', ln, re.I) and 'Finding displacement neighbors' not in ln]
    f, d = faces_of(base + '.bsp') if os.path.exists(base + '.bsp') else (None, None)
    print(f'{name}: exit {p.returncode}, faces {f}, displacements {d}')
    for ln in lines:
        print('   |', ln[:200])
