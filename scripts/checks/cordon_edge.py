"""Build areas on the hard cases: real draft builds, each without a leak, the BSP checked for what is in it.

One area, and across its edge:
- a long rotating gate whose hinge stands out within the reach (the room takes the hinge in, the gate is built)
  and one whose hinge is far past it (not built, the window names it);
- a window: its areaportal is off, the glass it names stays;
- a trigger with one brush inside and one far out, its origin between them (set on the brush that stays);
- a slanted wall far off whose box covers the area (not built) and one slanted right through it (built);
- a nodraw func_brush on the edge (kept);
- a house cut in two by the reach with an areaportal in its door (the portal is off, the window says so).
Then four areas: two far apart over one long floor (nothing between them is built) and an L over a square
floor (its crook stays empty).

usage: cordon_edge.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, math, os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import uxlib
from uxlib import Ed, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
root = os.path.dirname(os.path.abspath(uxlib.SHOTS))
NEXT = [900000]


def nid():
    NEXT[0] += 1
    return NEXT[0]


def sub(a, b):
    return [a[i] - b[i] for i in range(3)]


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def unit(a):
    n = math.sqrt(sum(x * x for x in a))
    return [x / n for x in a]


def side(q, n, mat):
    """A side through q facing n: three points with (p2 - p0) x (p1 - p0) along n, as Source reads them."""
    n = unit(n)
    t = [0, 0, 1] if abs(n[2]) < 0.9 else [1, 0, 0]
    a = unit(cross(n, t))
    b = cross(a, n)
    p0, p1, p2 = q, [q[i] + a[i] * 128 for i in range(3)], [q[i] + b[i] * 128 for i in range(3)]
    f = lambda p: '(%s)' % ' '.join('%g' % round(v, 3) for v in p)
    return ('\t\tside\n\t\t{\n\t\t\t"id" "%d"\n\t\t\t"plane" "%s %s %s"\n\t\t\t"material" "%s"\n'
            '\t\t\t"uaxis" "[%g %g %g 0] 0.25"\n\t\t\t"vaxis" "[%g %g %g 0] 0.25"\n\t\t\t"rotation" "0"\n'
            '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n') % (nid(), f(p0), f(p1), f(p2), mat, a[0], a[1], a[2], -b[0], -b[1], -b[2])


def prism(c, u, h, mat):
    """A box round c along the unit axes u (three of them), half sizes h."""
    s = '\tsolid\n\t{\n\t\t"id" "%d"\n' % nid()
    for k in range(3):
        for sg in (1, -1):
            n = [u[k][i] * sg for i in range(3)]
            s += side([c[i] + n[i] * h[k] for i in range(3)], n, mat)
    return s + '\t}\n'


def box(lo, hi, mat):
    c = [(lo[i] + hi[i]) / 2 for i in range(3)]
    return prism(c, [[1, 0, 0], [0, 1, 0], [0, 0, 1]], [(hi[i] - lo[i]) / 2 for i in range(3)], mat)


def slant(a, b, x0, x1, z0, z1, mat):
    """A wall standing on x + y between a and b, from x0 to x1."""
    r = math.sqrt(0.5)
    xm, m = (x0 + x1) / 2, (a + b) / 2
    c = [xm, m - xm, (z0 + z1) / 2]
    along = [r, -r, 0]
    half_len = (x1 - x0) / r / 2
    return prism(c, [[r, r, 0], along, [0, 0, 1]], [(b - a) * r / 2, half_len, (z1 - z0) / 2], mat)


def thing(kv, solids):
    s = 'entity\n{\n\t"id" "%d"\n' % nid() + ''.join('\t"%s" "%s"\n' % x for x in kv.items())
    return s + ''.join(solids) + '}\n'


def build(label):
    t0 = time.time()
    r = e.try_call(cmd='compile', op='start', mode='draft')
    e.check('error' not in r, f'{label}: the build starts ({r.get("error")})')
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job.get('running'):
            break
        time.sleep(1)
    lines = ' '.join(job.get('lines') or []) if job else ''
    e.check(job and job.get('exit') == 0 and not job.get('error'), f'{label}: the build finished ({job and (job.get("exit"), job.get("error"))}, {time.time() - t0:.0f} s)')
    leak = 'leak' in lines.lower() or any(os.path.getmtime(p) > t0 for p in glob.glob(root + '/**/*.lin', recursive=True))
    e.check(not leak, f'{label}: no leak, no areaportal leak ({[l for l in (job.get("lines") or []) if "leak" in l.lower()][:3] if job else ""})')
    bsps = [p for p in glob.glob(root + '/**/*.bsp', recursive=True) if os.path.getmtime(p) > t0]
    if not e.check(bool(bsps), f'{label}: a BSP came out'):
        return None
    data = open(max(bsps, key=os.path.getmtime), 'rb').read()

    def lump(i):
        ofs, ln = struct.unpack_from('<ii', data, 8 + i * 16)
        return data[ofs:ofs + ln]
    ents = [dict(re.findall(r'"([^"]+)" "([^"]*)"', x)) for x in re.findall(r'\{[^{}]*\}', lump(0).decode('latin1', 'replace'))]
    names = lump(43).decode('latin1', 'replace').upper()
    v = lump(3)
    verts = [struct.unpack_from('<3f', v, i) for i in range(0, len(v) - 11, 12)]
    words = ((job.get('shown') or {}).get('area') or '')
    return ents, names, verts, words, lump


def fresh(name):
    new_map(e, name)
    e.settle(30)
    e.call(cmd='settings', set={'simple': False})
    return e.call(cmd='status').get('map')


def reopen(path, add):
    """Saved, the text `add` put at the end of its file, opened again."""
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
    until(lambda: not e.call(cmd='status').get('unsaved'), 30)
    t = open(path, 'r', encoding='utf-8', newline='').read()
    open(path, 'w', encoding='utf-8', newline='').write(t + add)
    e.call(cmd='open', path=path, force=True)
    e.wait_loaded()
    e.settle(20)


def wbox(lo, hi, mat='DEV/DEV_MEASUREGENERIC01B'):
    r = e.try_call(cmd='brush', op='box', lo=lo, hi=hi, material=mat, detail=False)
    e.check('error' not in r, f'a block {lo}..{hi} ({r.get("error")})')


# ---------------------------------------------------------------- one area and what crosses its edge
g = 0
path = fresh('cordedge')
AREA = ([-700, -700, -256], [700, 700, 1024])
# the house: x 300..2500, past the reach (700 + 1024); its door in the near wall has the portal
H0, H1, Y0, Y1, TOP = 300, 2500, 300, 900, 240
for lo, hi in (([H0, Y0, g], [500, Y0 + 16, g + TOP]), ([600, Y0, g], [H1, Y0 + 16, g + TOP]), ([500, Y0, g + 128], [600, Y0 + 16, g + TOP]),
               ([H0, Y1 - 16, g], [H1, Y1, g + TOP]), ([H0, Y0 + 16, g], [H0 + 16, Y1 - 16, g + TOP]), ([H1 - 16, Y0 + 16, g], [H1, Y1 - 16, g + TOP]),
               ([H0, Y0, g + TOP], [H1, Y1, g + TOP + 16])):
    wbox(lo, hi)
add = ''
add += thing({'classname': 'func_areaportal', 'target': 'housedoor', 'StartOpen': '1', 'PortalVersion': '1'}, [box([500, Y0, g], [600, Y0 + 16, g + 128], 'TOOLS/TOOLSAREAPORTAL')])
add += thing({'classname': 'func_door_rotating', 'targetname': 'gate', 'origin': '1690 -396 64', 'distance': '90', 'speed': '100', 'spawnflags': '0'}, [box([600, -404, g], [1900, -388, g + 128], 'DEV/DEV_MEASUREWALL01A')])
add += thing({'classname': 'func_door_rotating', 'targetname': 'fargate', 'origin': '4000 -300 64', 'distance': '90', 'speed': '100', 'spawnflags': '0'}, [box([100, -308, g], [300, -292, g + 128], 'DEV/DEV_MEASURECRATE01')])
add += thing({'classname': 'func_brush', 'targetname': 'glass', 'Solidity': '0'}, [box([-100, -604, g], [0, -600, g + 128], 'DEV/DEV_MEASURECRATE02')])
add += thing({'classname': 'func_areaportalwindow', 'target': 'glass', 'FadeStartDist': '128', 'FadeDist': '512', 'TranslucencyLimit': '0', 'PortalVersion': '1'}, [box([-100, -604, g], [0, -600, g + 128], 'TOOLS/TOOLSAREAPORTAL')])
add += thing({'classname': 'trigger_multiple', 'targetname': 'trig', 'origin': '1532 -468 32', 'spawnflags': '1', 'wait': '1'}, [box([0, -500, g], [64, -436, g + 64], 'TOOLS/TOOLSTRIGGER'), box([3000, -500, g], [3064, -436, g + 64], 'TOOLS/TOOLSTRIGGER')])
add += thing({'classname': 'func_brush', 'targetname': 'nb', 'Solidity': '2'}, [box([650, 500, g], [750, 520, g + 128], 'TOOLS/TOOLSNODRAW')])
add += thing({'classname': 'func_detail'}, [slant(3300, 3332, -600, 3900, g, g + 128, 'DEV/DEV_MEASUREWALL01C')])
add += thing({'classname': 'func_detail'}, [slant(-300, -268, -1500, 1200, g, g + 128, 'DEV/DEV_MEASUREGENERIC01')])
reopen(path, add)
e.check('func_areaportal' in open(path, encoding='utf-8').read(), 'the map holds the portal and the other brush things')
e.call(cmd='cordon', op='add', lo=AREA[0], hi=AREA[1])
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
r = build('edge')
if r:
    ents, names, verts, words, lump = r
    by = {x.get('classname'): x for x in ents}
    e.check('func_areaportal' not in by and 'func_areaportalwindow' not in by, 'BSP: the portals of the cut house and of the window are off')
    e.check(any(x.get('targetname') == 'glass' and x.get('model', '').startswith('*') for x in ents) and 'DEV/DEV_MEASURECRATE02' in names, 'BSP: the glass the window names is built')
    e.check(not any(x.get('targetname') == 'fargate' for x in ents) and 'DEV/DEV_MEASURECRATE01' not in names, 'BSP: the gate with its hinge far past the reach is not built')
    e.check('fargate' in words and 'слишком далеко' in words, f'the build window names it ({words})')
    e.check('Разделение видимости' in words, f'the build window says so ({words})')
    gate = by.get('func_door_rotating') or {}
    e.check(gate.get('origin', '').split()[:1] == ['1690'], f'BSP: the gate is built, its hinge where it was ({gate.get("origin")})')
    mins = struct.unpack_from('<3f', lump(14), 0)
    maxs = struct.unpack_from('<3f', lump(14), 12)
    e.check(maxs[0] >= 1690 + 16 - 0.5, f'BSP: the room takes the hinge in ({mins} .. {maxs})')
    trig = by.get('trigger_multiple') or {}
    o = [float(v) for v in trig.get('origin', '1e9 0 0').split()]
    e.check(all(mins[k] < o[k] < maxs[k] for k in range(3)), f'BSP: the trigger stands inside the sky ({o})')
    e.check(any(x.get('targetname') == 'nb' for x in ents), 'BSP: the nodraw func_brush on the edge is kept')
    e.check('DEV/DEV_MEASUREWALL01C' not in names, 'BSP: the slanted wall far off is not built')
    e.check('DEV/DEV_MEASUREGENERIC01' in names.replace('DEV/DEV_MEASUREGENERIC01B', ''), 'BSP: the slanted wall through the area is')
    e.check(all(abs(c) <= 16384 for c in mins + maxs), 'BSP: inside the engine\'s edge')

# ---------------------------------------------------------------- two areas apart over one floor, and an L
path2 = fresh('cordedge2')
FZ = 200
wbox([0, 3000, FZ], [4200, 3200, FZ + 16])
wbox([-3000, -3000, FZ], [0, 0, FZ + 16])
e.call(cmd='cordon', op='add', lo=[0, 3000, -256], hi=[200, 3200, 1024])
e.call(cmd='cordon', op='add', lo=[4000, 3000, -256], hi=[4200, 3200, 1024])
e.call(cmd='cordon', op='add', lo=[-3000, -200, -256], hi=[0, 0, 1024])
e.call(cmd='cordon', op='add', lo=[-200, -3000, -256], hi=[0, 0, 1024])
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
r = build('apart')
if r:
    ents, names, verts, words, lump = r
    gap = [v for v in verts if 1600 < v[0] < 2400 and 2900 < v[1] < 3300]
    e.check(not gap, f'BSP: nothing between the two areas over one floor ({gap[:4]})')
    crook = [v for v in verts if v[0] < -1700 and v[1] < -1700 and FZ - 40 < v[2] < FZ + 60]
    e.check(not crook, f'BSP: the crook of the L stays empty ({crook[:4]})')
    e.check('DEV/DEV_MEASUREGENERIC01B' in names, 'BSP: the floors are built where the areas are')

# ---------------------------------------------------------------- two areas that overlap, over a wall and a func_brush
path3 = fresh('cordedge3')
wbox([-600, -600, 0], [600, 600, 16])
wbox([-400, 100, 16], [400, 116, 200], 'DEV/DEV_MEASUREWALL01D')
add = thing({'classname': 'func_brush', 'targetname': 'overbrush', 'Solidity': '2'}, [box([-50, -300, 16], [50, -200, 144], 'DEV/DEV_MEASURECRATE02')])
reopen(path3, add)
# the second area covers the right half of the first and goes on past it; the wall and the func_brush lie in both
e.call(cmd='cordon', op='add', lo=[-500, -500, -64], hi=[200, 500, 512])
e.call(cmd='cordon', op='add', lo=[-100, -400, -64], hi=[600, 400, 512])
e.check(len((e.ui().get('cordon') or {}).get('list') or []) == 2, 'two areas')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
until(lambda: not e.call(cmd='status').get('unsaved'), 30)
r = build('overlap')
if r:
    ents, names, verts, words, lump = r
    e.check('DEV/DEV_MEASUREWALL01D' in names, 'BSP: the wall across both areas is built')
    fb = [x for x in ents if x.get('targetname') == 'overbrush']
    e.check(len(fb) == 1 and fb[0].get('model', '').startswith('*'), f'BSP: the func_brush in both areas is built once ({len(fb)})')
    wall = [v for v in verts if 99 <= v[1] <= 117 and 15 <= v[2] <= 201]
    xs = sorted({round(v[0]) for v in wall})
    e.check(bool(xs) and xs[0] <= -400 and xs[-1] >= 400, f'BSP: the wall is whole from one end to the other ({xs[:3]} .. {xs[-3:]})')
    mins = struct.unpack_from('<3f', lump(14), 0)
    maxs = struct.unpack_from('<3f', lump(14), 12)
    e.check(mins[0] <= -500 and maxs[0] >= 600, f'BSP: the sky goes round both areas ({mins} .. {maxs})')

sys.exit(1 if e.done() else 0)
