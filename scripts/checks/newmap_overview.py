"""The first view of a map without info_player_start, on small maps written into the sandbox:
- a tall map (a tower 8000 high): every corner of the map's box lands inside the 3D view;
- a map of terrain only (displacements in a sky shell of tool brushes): the camera looks at the ground, which fills
  a good part of the view, instead of standing at the default place;
- a map with a 3D sky room far away around a sky_camera: the camera looks at the playable part, which fills a good
  part of the view, and the sky room stays out of it;
- the same map with info_player_deathmatch and info_player_teamspawn: the view stands at the deathmatch spawn.
Each map is opened through «Файл → Открыть» semantics (the control `app open`), the camera read from `status` and
the map's corners projected with the camera's own field of view and window size.
Usage: newmap_overview.py [scale]. Exits nonzero on any failure."""
import math, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmov{int(scale * 10)}'
# a fresh folder each run, so no remembered view of an earlier run is taken for the first one
D = W + f'/overview{int(scale * 10)}_{int(time.time())}'
os.makedirs(D)
install_copy()

nid = [1000]


def i():
    nid[0] += 1
    return nid[0]


def side(p, m, disp=''):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{i()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{m}"\n'
            f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n{disp}\t\t}}\n')


def rows(name, row, n):
    return f'\t\t\t\t{name}\n\t\t\t\t{{\n' + ''.join(f'\t\t\t\t\t"row{r}" "{row}"\n' for r in range(n)) + '\t\t\t\t}\n'


def disp(x, y, z):
    return ('\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t"power" "2"\n' f'\t\t\t\t"startposition" "[{x} {y} {z}]"\n' '\t\t\t\t"flags" "0"\n'
            '\t\t\t\t"elevation" "0"\n\t\t\t\t"subdiv" "0"\n'
            + rows('normals', ' '.join(['0 0 1'] * 5), 5) + rows('distances', ' '.join(['0'] * 5), 5)
            + rows('offsets', ' '.join(['0 0 0'] * 5), 5) + rows('offset_normals', ' '.join(['0 0 1'] * 5), 5)
            + rows('alphas', ' '.join(['0'] * 5), 5) + rows('triangle_tags', ' '.join(['9'] * 8), 4)
            + '\t\t\t\tallowed_verts\n\t\t\t\t{\n\t\t\t\t\t"10" "' + ' '.join(['-1'] * 10) + '"\n\t\t\t\t}\n\t\t\t}\n')


def box(x0, y0, z0, x1, y1, z1, mat, top_disp=False, sides=None):
    sides = sides or mat
    s = f'\tsolid\n\t{{\n\t\t"id" "{i()}"\n'
    s += side(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mat, disp(x0, y0, z1) if top_disp else '')
    s += side(f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', sides)
    for p in (f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})',
              f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})'):
        s += side(p, sides)
    return s + '\t}\n'


def shell(lo, hi, t=32):
    """Six toolsskybox slabs around the inside lo..hi."""
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    m = 'TOOLS/TOOLSSKYBOX'
    return ''.join([
        box(x0 - t, y0 - t, z0 - t, x1 + t, y1 + t, z0, m), box(x0 - t, y0 - t, z1, x1 + t, y1 + t, z1 + t, m),
        box(x0 - t, y0 - t, z0, x0, y1 + t, z1, m), box(x1, y0 - t, z0, x1 + t, y1 + t, z1, m),
        box(x0, y0 - t, z0, x1, y0, z1, m), box(x0, y1, z0, x1, y1 + t, z1, m)])


def ent(cls, origin, **kv):
    s = f'entity\n{{\n\t"id" "{i()}"\n\t"classname" "{cls}"\n\t"origin" "{origin[0]} {origin[1]} {origin[2]}"\n'
    s += ''.join(f'\t"{k}" "{v}"\n' for k, v in kv.items())
    return s + '}\n'


def vmf(solids, ents=''):
    return ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8000"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
            'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
            + solids + '}\n' + ents + 'cameras\n{\n\t"activecamera" "-1"\n}\n')


def write(name, text):
    p = f'{D}/{name}/{name}.vmf'
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'w', encoding='utf-8', newline='\n').write(text)
    return p


CONC = 'CONCRETE/CONCRETEFLOOR001A'
GRASS = 'NATURE/BLENDGRASSGRASS001A'
NODRAW = 'TOOLS/TOOLSNODRAW'

TALL_BOX = ((0, 0, -64), (1024, 1024, 8000))
tall = write('ov_tall', vmf(box(0, 0, -64, 1024, 1024, 0, CONC) + box(384, 384, 0, 640, 640, 8000, CONC)))

GROUND_BOX = ((-512, -512, -64), (512, 512, 0))
terrain = write('ov_terrain', vmf(''.join(box(x, y, -64, x + 512, y + 512, 0, GRASS, top_disp=True, sides=NODRAW) for x in (-512, 0) for y in (-512, 0))
                                  + shell((-512, -512, -64), (512, 512, 3072))))

# the playable part with its own shell; a sky room in a corner of the world, 16 times smaller, as maps have it
MAIN_BOX = ((-1024, -1024, -64), (1024, 1024, 256))
SKY_ROOM = ((-9024, 8000, -12000), (-8000, 9024, -11000))
main = box(-1024, -1024, -64, 1024, 1024, 0, CONC) + box(-128, -128, 0, 128, 128, 256, CONC) + shell((-1024, -1024, -64), (1024, 1024, 2048))
room = box(-9024, 8000, -12000, -8000, 9024, -11968, GRASS) + box(-8600, 8400, -11968, -8400, 8600, -11700, CONC) + shell(*SKY_ROOM)
sky_cam = ent('sky_camera', (-8512, 8512, -11900), scale='16', angles='0 0 0', fogenable='0')
skyroom = write('ov_skyroom', vmf(main + room, sky_cam))
DM = (-300, 200, 0)
spawns = write('ov_spawns', vmf(main + room, sky_cam + ent('info_player_teamspawn', (500, 500, 0), angles='0 0 0')
                                + ent('info_player_deathmatch', DM, angles='0 90 0')))


def corners(lo, hi):
    return [[hi[k] if c >> k & 1 else lo[k] for k in range(3)] for c in range(8)]


def project(st, pts):
    """Window pixels (y down) of Source points as the main camera sees them; None for a point behind it."""
    eye, (pitch, yaw) = st['camera']['pos'], st['camera']['ang']
    fov, (w, h) = st['camera_view']['fov'], st['camera_view']['size']
    p, y = math.radians(pitch), math.radians(yaw)
    f = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p))
    r = (math.sin(y), -math.cos(y), 0.0)
    u = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
    ty = math.tan(math.radians(fov) / 2)
    tx = ty * w / h
    out = []
    for q in pts:
        v = [q[k] - eye[k] for k in range(3)]
        z = sum(v[k] * f[k] for k in range(3))
        if z <= 1:
            out.append(None)
            continue
        x, yy = sum(v[k] * r[k] for k in range(3)), sum(v[k] * u[k] for k in range(3))
        out.append(((x / (z * tx) + 1) / 2 * w, (1 - yy / (z * ty)) / 2 * h))
    return out


def inside(pts, rect):
    return all(p is not None and rect[0] <= p[0] <= rect[2] and rect[1] <= p[1] <= rect[3] for p in pts)


def open_map(e, path):
    e.call(cmd='app', op='open', path=path, force=True)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if s.get('loaded') and s.get('file', '').replace('\\', '/').lower() == path.lower():
            break
        time.sleep(0.3)
    else:
        raise RuntimeError(f'{path} not loaded')
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        time.sleep(0.2)
    e.settle(6)
    st = e.call(cmd='status')
    view = e.ui()['view_rect']
    print(f'  camera {st["camera"]["pos"]} ang {st["camera"]["ang"]}, view {st["camera_view"]}, 3D view {view}')
    return st, view


def fill(pts, view):
    xs = [p[0] for p in pts]
    return (max(xs) - min(xs)) / (view[2] - view[0])


e = Ed(tag, scale=scale)
try:
    e.settle(10)

    print('tall map')
    st, view = open_map(e, tall)
    pts = project(st, corners(*TALL_BOX))
    check(inside(pts, view), f'tall: every corner of the 8000-high map is inside the 3D view {view}: {[tuple(round(c) for c in p) if p else None for p in pts]}')
    print(e.shot('tall'))

    print('terrain only')
    st, view = open_map(e, terrain)
    pts = project(st, corners(*GROUND_BOX))
    check(st['camera']['pos'] != [0.0, 0.0, 2000.0], f'terrain: the camera does not stay at the default place: {st["camera"]["pos"]}')
    check(inside(pts, view), 'terrain: the whole ground is inside the 3D view')
    check(inside(pts, view) and fill(pts, view) > 0.35, f'terrain: the ground takes a good part of the view, not the tool shell around it: {fill(pts, view) if inside(pts, view) else None}')
    print(e.shot('terrain'))

    print('3D sky room')
    st, view = open_map(e, skyroom)
    pts = project(st, corners(*MAIN_BOX))
    room_c = [(SKY_ROOM[0][k] + SKY_ROOM[1][k]) / 2 for k in range(3)]
    rp = project(st, [room_c])[0]
    room = (e.call(cmd='world', op='info').get('shown') or {}).get('room')
    check(bool(room) and all(abs(room['lo'][k] - SKY_ROOM[0][k]) < 1 and abs(room['hi'][k] - SKY_ROOM[1][k]) < 1 for k in range(3)),
          f'sky room: the editor finds the sky room this map is about: {room}')
    check(inside(pts, view), 'sky room: the playable part is inside the 3D view')
    check(inside(pts, view) and fill(pts, view) > 0.35, f'sky room: the playable part takes a good part of the view: {fill(pts, view) if inside(pts, view) else None}')
    check(rp is None or not inside([rp], view), f'sky room: the sky room is not in the view: {rp}')
    mc = project(st, [[(MAIN_BOX[0][k] + MAIN_BOX[1][k]) / 2 for k in range(3)]])[0]
    vw, vh = view[2] - view[0], view[3] - view[1]
    check(mc is not None and abs(mc[0] - (view[0] + view[2]) / 2) < vw * 0.05 and abs(mc[1] - (view[1] + view[3]) / 2) < vh * 0.05,
          f'sky room: the camera aims at the playable part: its centre at {mc}, the middle of the 3D view at {((view[0] + view[2]) / 2, (view[1] + view[3]) / 2)}')
    print(e.shot('skyroom'))

    print('deathmatch spawn')
    st, view = open_map(e, spawns)
    pos, ang = st['camera']['pos'], st['camera']['ang']
    check(all(abs(pos[k] - (DM[k] + (64 if k == 2 else 0))) < 1 for k in range(3)) and abs(ang[0]) < 1 and abs(ang[1] - 90) < 1,
          f'spawns: the view stands at info_player_deathmatch, eye height, facing its angles: {pos} {ang}')
    print(e.shot('spawns'))
finally:
    e.stop()
if not FAILS:
    shutil.rmtree(D, ignore_errors=True)
finish()
