"""A small dark night map for the game-light checks: dark moon, two lamps with a hard falloff, two oil drums,
fog with max density below 1 and a far clip, blocks at known distances for the fog formula.

Points the checks aim at (Source coordinates) are in POINTS; EYE_WALL and EYE_FOG are where they look from."""
import math, os

FOG = {'color': (70, 80, 100), 'start': 800.0, 'end': 3800.0, 'max': 0.8, 'farz': 4600.0}
MOON = {'_light': '60 70 100 60', '_ambient': '20 25 40 20', 'pitch': '-30'}
EYE_WALL = (0.0, -700.0, 72.0)
EYE_FOG = (0.0, -900.0, 72.0)
# blocks for the fog: (distance from EYE_FOG, bearing in degrees); the last one stands past the far clip
FOG_BLOCKS = [(500.0, 220.0), (1800.0, 250.0), (2300.0, 270.0), (3400.0, 290.0), (5200.0, 310.0)]
POINTS = {
    'wall_lit': (-700.0, -1.0, 96.0),
    'wall_dark': (700.0, -1.0, 96.0),
    'drum_lit': (-640.0, -76.0, 24.0),
    'drum_dark': (660.0, -76.0, 24.0),
}


def fog_points():
    out = []
    for d, b in FOG_BLOCKS:
        a = math.radians(b)
        out.append((d, (EYE_FOG[0] + d * math.cos(a), EYE_FOG[1] + d * math.sin(a), 128.0)))
    return out


def fog_factor(d):
    """Source's range fog: linear from start to end, capped at the max density (not scaled by it)."""
    f = (d - FOG['start']) / (FOG['end'] - FOG['start'])
    return max(0.0, min(FOG['max'], f, 1.0))


def write(path, kind='night'):
    """kind: 'night' — the map above; 'bare' — the same blocks with no lamp, no light_environment and no fog;
    'clip' — the night light, a plain fog controller first and the master one after it with its fog off but
    its far clip set (the game takes the master's: no fog, the view cut at farz)."""
    sid = [1000]

    def box(a, b, mat, mats=None):
        (x0, y0, z0), (x1, y1, z1) = a, b
        planes = [
            ((x0, y1, z1), (x1, y1, z1), (x1, y0, z1)), ((x0, y0, z0), (x1, y0, z0), (x1, y1, z0)),
            ((x0, y1, z1), (x0, y0, z1), (x0, y0, z0)), ((x1, y1, z0), (x1, y0, z0), (x1, y0, z1)),
            ((x1, y1, z1), (x0, y1, z1), (x0, y1, z0)), ((x1, y0, z0), (x0, y0, z0), (x0, y0, z1)),
        ]
        axes = [('[1 0 0 0] 0.25', '[0 -1 0 0] 0.25')] * 2 + [('[0 1 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2 + [('[1 0 0 0] 0.25', '[0 0 -1 0] 0.25')] * 2
        sid[0] += 1
        s = f'\tsolid\n\t{{\n\t\t"id" "{sid[0]}"\n'
        for k, p in enumerate(planes):
            sid[0] += 1
            m = (mats or {}).get(k, mat)
            s += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid[0]}"\n\t\t\t"plane" "({p[0][0]} {p[0][1]} {p[0][2]}) ({p[1][0]} {p[1][1]} {p[1][2]}) ({p[2][0]} {p[2][1]} {p[2][2]})"\n'
                  f'\t\t\t"material" "{m}"\n\t\t\t"uaxis" "{axes[k][0]}"\n\t\t\t"vaxis" "{axes[k][1]}"\n\t\t\t"lightmapscale" "16"\n\t\t}}\n')
        return s + '\t}\n'

    sky = 'tools/toolsskybox'
    X0, X1, Y0, Y1, TOP = -3200, 3200, -6400, 1600, 1600
    solids = [
        box((X0, Y0, -16), (X1, Y1, 0), 'concrete/concretefloor001a'),
        # the sky shell
        box((X0 - 32, Y0, -16), (X0, Y1, TOP), sky), box((X1, Y0, -16), (X1 + 32, Y1, TOP), sky),
        box((X0 - 32, Y0 - 32, -16), (X1 + 32, Y0, TOP), sky), box((X0 - 32, Y1, -16), (X1 + 32, Y1 + 32, TOP), sky),
        box((X0 - 32, Y0 - 32, TOP), (X1 + 32, Y1 + 32, TOP + 32), sky),
        # two walls, one beside the lamp, one far from it
        box((-1100, 0, 0), (-300, 32, 256), 'brick/brickwall001a'),
        box((300, 0, 0), (1100, 32, 256), 'brick/brickwall001a'),
    ]
    for d, (x, y, z) in fog_points():
        # the face toward the eye is the +y one at the aimed point
        solids.append(box((x - 128, y - 64, 0), (x + 128, y, 256), 'concrete/concretewall001a'))
    ents = [
        ('light_environment', {'origin': '0 -400 400', 'angles': '0 215 0', **MOON, '_lightHDR': '-1 -1 -1 1', '_ambientHDR': '-1 -1 -1 1'}),
        ('env_fog_controller', {'origin': '64 -400 400', 'angles': '0 0 0', 'fogenable': '1', 'fogblend': '0', 'fogcolor': '%d %d %d' % FOG['color'],
                                'fogcolor2': '%d %d %d' % FOG['color'], 'fogstart': '%g' % FOG['start'], 'fogend': '%g' % FOG['end'],
                                'fogmaxdensity': '%g' % FOG['max'], 'farz': '%g' % FOG['farz'], 'fogdir': '1 0 0', 'spawnflags': '1'}),
        ('light', {'origin': '-700 -120 128', '_light': '255 170 90 300', '_fifty_percent_distance': '200', '_zero_percent_distance': '520', '_hardfalloff': '1'}),
        ('light', {'origin': '-1800 -1700 160', '_light': '200 210 255 120', '_fifty_percent_distance': '100', '_zero_percent_distance': '300', '_hardfalloff': '1'}),
        ('prop_static', {'origin': '-640 -76 0', 'angles': '0 0 0', 'model': 'models/props_c17/oildrum001.mdl', 'solid': '6'}),
        ('prop_static', {'origin': '660 -76 0', 'angles': '0 0 0', 'model': 'models/props_c17/oildrum001.mdl', 'solid': '6'}),
        ('info_player_start', {'origin': '0 -700 16', 'angles': '0 90 0'}),
    ]
    if kind == 'bare':
        ents = [x for x in ents if x[0] not in ('light_environment', 'env_fog_controller', 'light')]
    elif kind == 'clip':
        fog = next(x for x in ents if x[0] == 'env_fog_controller')
        plain = ('env_fog_controller', {**fog[1], 'origin': '128 -400 400', 'fogcolor': '200 40 40', 'fogcolor2': '200 40 40', 'spawnflags': '0', 'farz': '-1'})
        master = ('env_fog_controller', {**fog[1], 'fogenable': '0'})
        ents = [plain if x is fog else x for x in ents] + [master]
    out = 'versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n\t"formatversion" "100"\n}\n'
    out += 'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_borealis01"\n' + ''.join(solids) + '}\n'
    for n, (cls, kv) in enumerate(ents):
        out += 'entity\n{\n\t"id" "%d"\n\t"classname" "%s"\n' % (100 + n, cls) + ''.join(f'\t"{k}" "{v}"\n' for k, v in kv.items()) + '}\n'
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'w', encoding='utf-8').write(out)


def aim(eye, p):
    """Source camera angles [pitch (down positive), yaw] looking from eye at p."""
    dx, dy, dz = p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]
    return [-math.degrees(math.atan2(dz, math.hypot(dx, dy))), math.degrees(math.atan2(dy, dx))]
