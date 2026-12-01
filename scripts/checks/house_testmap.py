"""A small sealed test map for the build tools: grass floor with a slope, a sky box, a player start."""
import sys

out = sys.argv[1]
ids = [1]


def nid():
    ids[0] += 1
    return ids[0]


def side(p, mat, u, v):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{nid()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat}"\n'
            f'\t\t\t"uaxis" "[{u} 0] 0.25"\n\t\t\t"vaxis" "[{v} 0] 0.25"\n\t\t\t"rotation" "0"\n'
            f'\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')


def box(x0, y0, z0, x1, y1, z1, mat):
    s = f'\tsolid\n\t{{\n\t\t"id" "{nid()}"\n'
    s += side(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mat, '1 0 0', '0 -1 0')
    s += side(f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', mat, '1 0 0', '0 -1 0')
    s += side(f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', mat, '0 1 0', '0 0 -1')
    s += side(f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})', mat, '0 1 0', '0 0 -1')
    s += side(f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', mat, '1 0 0', '0 0 -1')
    s += side(f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})', mat, '1 0 0', '0 0 -1')
    return s + '\t}\n'


def ramp(x0, y0, x1, y1, z0, zt, mat):
    """A wedge rising along +x from z0 at x0 to zt at x1."""
    s = f'\tsolid\n\t{{\n\t\t"id" "{nid()}"\n'
    s += side(f'({x0} {y1} {z0}) ({x1} {y1} {zt}) ({x1} {y0} {zt})', mat, '1 0 0', '0 -1 0')
    s += side(f'({x0} {y0} {z0 - 64}) ({x1} {y0} {z0 - 64}) ({x1} {y1} {z0 - 64})', mat, '1 0 0', '0 -1 0')
    s += side(f'({x0} {y1} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z0 - 64})', mat, '0 1 0', '0 0 -1')
    s += side(f'({x1} {y1} {z0 - 64}) ({x1} {y0} {z0 - 64}) ({x1} {y0} {zt})', mat, '0 1 0', '0 0 -1')
    s += side(f'({x1} {y1} {zt}) ({x0} {y1} {z0}) ({x0} {y1} {z0 - 64})', mat, '1 0 0', '0 0 -1')
    s += side(f'({x1} {y0} {z0 - 64}) ({x0} {y0} {z0 - 64}) ({x0} {y0} {z0})', mat, '1 0 0', '0 0 -1')
    return s + '\t}\n'


G = 'DE_CBBLE/GROUNDDIRT'
SKY = 'TOOLS/TOOLSSKYBOX'
R = 2048
world = box(-R, -R, -64, R, R, 0, G)
world += ramp(512, -R, 1536, R, 0, 96, G)
world += box(1536, -R, -64, R, R, 96, G)
for b in [(-R - 16, -R, -64, -R, R, 1024), (R, -R, -64, R + 16, R, 1024), (-R, -R - 16, -64, R, -R, 1024),
          (-R, R, -64, R, R + 16, 1024), (-R - 16, -R - 16, 1024, R + 16, R + 16, 1040), (-R - 16, -R - 16, -80, R + 16, R + 16, -64)]:
    world += box(*b, SKY)
vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8873"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
       'visgroups\n{\n}\nviewsettings\n{\n\t"bSnapToGrid" "1"\n\t"bShowGrid" "1"\n\t"nGridSpacing" "16"\n}\n'
       f'world\n{{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n{world}}}\n'
       f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-256 -256 16"\n}}\n'
       f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "light_environment"\n\t"_light" "200 190 170 300"\n\t"_ambient" "80 90 110 120"\n\t"angles" "-50 30 0"\n\t"pitch" "-50"\n\t"origin" "0 0 512"\n}}\n'
       'cameras\n{\n\t"activecamera" "-1"\n}\ncordons\n{\n\t"active" "0"\n}\n')
open(out, 'w', newline='\r\n').write(vmf)
print(out, ids[0])
