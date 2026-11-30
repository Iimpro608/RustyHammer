"""What the compile tools say about water the editor warns about, on three small sealed rooms:
  w2  two pools at different levels seen from one spot (one PVS)
  wv  a pool whose box goes through the hull into the void
  wo  a pool whose top stands over the ground on one side (an open edge)
Each is compiled with vbsp++ and vvis++ -fast, one tool at a time; every line that mentions water, leaks, errors or
warnings is printed. usage: python water_rules.py <out dir>"""
import os, re, subprocess, sys

T = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'
sys.path.insert(0, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen')
from sites.pipeline import search_dirs

out = '.'
WATER, NODRAW, SKY, GROUND = 'WIDOWSFIELD/RIVER_WATER', 'TOOLS/TOOLSNODRAW', 'TOOLS/TOOLSSKYBOX', 'WIDOWSFIELD/FIELD_G'
nid = [1]


def i():
    nid[0] += 1
    return nid[0]


def box(lo, hi, mats):
    """mats: {'top': m, 'default': m}."""
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    planes = [('top', f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})'), ('bottom', f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})'),
              ('w', f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})'), ('e', f'({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})'),
              ('n', f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})'), ('s', f'({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})')]
    s = f'\tsolid\n\t{{\n\t\t"id" "{i()}"\n'
    for k, p in planes:
        m = mats.get(k, mats['default'])
        s += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{m}"\n'
              f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')
    return s + '\t}\n'


def hull(lo, hi, t=16):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    S = {'default': SKY}
    return [box((x0 - t, y0 - t, z0 - t), (x1 + t, y1 + t, z0), S), box((x0 - t, y0 - t, z1), (x1 + t, y1 + t, z1 + t), S),
            box((x0 - t, y0 - t, z0), (x0, y1 + t, z1), S), box((x1, y0 - t, z0), (x1 + t, y1 + t, z1), S),
            box((x0, y0 - t, z0), (x1, y0, z1), S), box((x0, y1, z0), (x1, y1 + t, z1), S)]


def ground_with_pits(pits, lo=(-1024, -512, -256), hi=(1024, 512, 0)):
    """Ground blocks over the room floor with square pits cut out: pits = [(x0, y0, x1, y1, bottom)]."""
    out = []
    xs = sorted({lo[0], hi[0], *[p[0] for p in pits], *[p[2] for p in pits]})
    ys = sorted({lo[1], hi[1], *[p[1] for p in pits], *[p[3] for p in pits]})
    for a, b in zip(xs, xs[1:]):
        for c, d in zip(ys, ys[1:]):
            pit = next((p for p in pits if p[0] <= a and b <= p[2] and p[1] <= c and d <= p[3]), None)
            top = pit[4] if pit else hi[2]
            out.append(box((a, c, lo[2]), (b, d, top), {'default': GROUND}))
    return out


def water(lo, hi):
    return box(lo, hi, {'top': WATER, 'default': NODRAW})


def vmf(name, solids, start=(0, 0, 64)):
    doc = ('versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           f'world\n{{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
           + ''.join(solids) + '}\n'
           f'entity\n{{\n\t"id" "{i()}"\n\t"classname" "info_player_start"\n\t"origin" "{start[0]} {start[1]} {start[2]}"\n\t"angles" "0 0 0"\n}}\n'
           f'entity\n{{\n\t"id" "{i()}"\n\t"classname" "light_environment"\n\t"origin" "0 0 400"\n\t"angles" "-60 30 0"\n'
           '\t"_light" "255 255 255 200"\n\t"_ambient" "128 128 128 50"\n\t"pitch" "-60"\n}\n')
    p = os.path.join(out, name + '.vmf')
    open(p, 'w', encoding='utf-8', newline='\n').write(doc)
    return p[:-4]


if __name__ == '__main__':
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    ROOM = ((-1024, -512, -256), (1024, 512, 512))
    maps = {}
    # two pools 64 apart in level, both in sight of the start
    maps['w2'] = vmf('w2', hull(*ROOM) + ground_with_pits([(-768, -256, -256, 256, -192), (256, -256, 768, 256, -192)])
                     + [water((-768, -256, -192), (-256, 256, -96)), water((256, -256, -192), (768, 256, -32))])
    # a pool whose box runs out through the east wall of the hull into the void
    maps['wv'] = vmf('wv', hull(*ROOM) + ground_with_pits([(512, -256, 1024, 256, -192)])
                     + [water((512, -256, -192), (1200, 256, -32))])
    # a pool whose top stands 48 over the ground on its west side: an open edge
    maps['wo'] = vmf('wo', hull(*ROOM) + ground_with_pits([(-256, -256, 256, 256, -192)])
                     + [water((-384, -256, -192), (256, 256, 48))])

    search = ','.join(str(d) for d in search_dirs())
    for name, base in maps.items():
        print(f'==== {name}')
        for tool, args in (('vbsp++', ['-insert_search_path', search]), ('vvis++', ['-fast'])):
            if tool == 'vvis++' and not os.path.exists(base + '.bsp'):
                print('   no bsp, vvis skipped')
                continue
            p = subprocess.run([f'{T}/{tool}.exe', '-game', GAME, *args, base], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)
            txt = p.stdout.decode('utf-8', 'replace')
            open(f'{base}.{tool}.log', 'w', encoding='utf-8').write(txt)
            lines = [ln.strip() for ln in txt.splitlines() if re.search(r'water|leak|error|warning|\*\*\*|fail', ln, re.I)]
            print(f'   {tool}: exit {p.returncode}, bsp {os.path.exists(base + ".bsp")}, leak file {os.path.exists(base + ".lin")}')
            for ln in lines:
                print('     |', ln[:200])
