"""«Проём» through real input on a new map. For a rectangle, an arch, a circle and an oval, each on its own block:
- the block's card, the bar over it and the command search have «Проём…»; it switches to the tool, a shape chip picks the shape, a drag on the block's face
  cuts the hole in one undo step;
- the saved pieces are valid convex brushes (every side has a face) on whole units, none thinner than a unit;
- together they are the block minus the shape: sample points inside the shape are in no brush, points of the block
  round it in exactly one;
- the outer faces keep their material and texture axes, the faces in the hole take the block's edge material;
- Ctrl+Z gives back the block exactly, Ctrl+Y the cut;
- the card lists the opening by its shape; ▶ moves it along the wall, the width field resizes it, «Заделать» fills
  it in (the block is whole again);
- a right press during a drag cancels it; a drag off the wall stays on the wall;
- save → reopen keeps the holes and the card lists them; vbsp++ on the saved map reports nothing.
Then the same four shapes on blocks turned 45°, 30° and 17°: each new plane of the pieces goes through whole-unit
points (the block's own sides are kept as they are), the pieces are valid, the union is the block minus the
shape, the finish outside stays, the card lists each, ▶ moves one, Ctrl+Z gives one back exactly, and save → reopen
→ vbsp++ is quiet about them.
usage: cut_shapes.py [scale] [look]   (look: open the card and the tool, take shots, stop)"""
import glob, os, re, subprocess, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import check, FAILS

SB = nmlib.SB
SBC = os.environ.get('SBC_DIR') or SB + '/sbcut'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBC, SBC + '/shots', SBC + '/maps', SBC + '/bin/wfcut.exe'
BUILT = os.environ.get('SBC_EXE') or SB + '/housetarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
look = len(sys.argv) > 2 and sys.argv[2] == 'look'
tag = f'cut{int(round(scale * 100))}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBC}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBC}/{f}'):
        os.remove(f'{SBC}/{f}')
nmlib.install_copy(BUILT)

W, T, H = 256, 16, 192
# (shape, x of the block, drag from (x, z) to (x, z) on its face, relative to the block's corner)
SHAPES = [
    ('rect', 0, (96, 48), (160, 112)),
    ('arch', 600, (88, 0), (168, 128)),
    ('circle', 1200, (80, 32), (176, 128)),
    ('oval', 1800, (40, 64), (216, 128)),
]
OUT_MATS = ['BRICK/BRICKWALL001A', 'DEV/DEV_MEASUREWALL01A', 'DEV/DEV_MEASUREWALL01C']
IN_MATS = ['PLASTER/PLASTERWALL003A', 'DEV/DEV_MEASUREWALL01D', 'DEV/DEV_MEASUREGENERIC01']
EDGE = 'DEV/DEV_MEASUREGENERIC01B'


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click_when(e, name, wait=20, **kw):
    t0 = time.time()
    while e.rect(name) is None and time.time() - t0 < wait:
        e.settle(3)
    e.click(name, **kw)


def cam(e, pos, ang):
    e.call(cmd='camera', pos=pos, ang=ang)
    e.settle(8)


def info(e):
    return e.call(cmd='brush', op='info')


def undo_n(e):
    return e.call(cmd='status')['undo']


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} {u.get('status_msg') or ''}"


def drag(e, a, b, frames=16):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(6)


def click_at(e, p, shift=False):
    a = px(e, p)[0]
    if shift:
        e.inp({'move': a}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    else:
        e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(4)


def keys(e, *ks):
    steps = []
    for k in ks[:-1]:
        steps.append({'key_down': k})
    steps.append({'key': ks[-1]})
    for k in reversed(ks[:-1]):
        steps.append({'key_up': k})
    e.inp(*steps, frames=8)
    e.settle(6)


def save(e):
    keys(e, 'Control', 's')
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            break
        time.sleep(0.3)
    check(not e.call(cmd='status')['unsaved'], 'saved')
    files = sorted(glob.glob(SBC + '/maps/**/*.vmf', recursive=True), key=os.path.getmtime)
    return files[-1] if files else None


def solids(vmf):
    """{solid id: [(normal out, dist, material, uaxis, vaxis)]} of a VMF text."""
    out = {}
    lines = [l.strip() for l in vmf.replace('\r\n', '\n').split('\n')]
    i = 0
    while i < len(lines):
        if lines[i] == 'solid' and i + 2 < len(lines) and lines[i + 1] == '{':
            m = re.match(r'"id" "(\d+)"', lines[i + 2])
            depth, j, sides, cur = 0, i + 1, [], None
            while j < len(lines):
                t = lines[j]
                if t == '{':
                    depth += 1
                elif t == '}':
                    depth -= 1
                    if depth == 1 and cur is not None:
                        sides.append(cur)
                        cur = None
                    if depth == 0:
                        break
                elif t == 'side' and depth == 1:
                    cur = {}
                elif cur is not None and depth == 2:
                    kv = re.match(r'"([^"]+)" "([^"]*)"', t)
                    if kv:
                        cur[kv.group(1)] = kv.group(2)
                j += 1
            if m:
                res = []
                for s in sides:
                    pts = [[float(x) for x in p.split()] for p in re.findall(r'\(([^)]*)\)', s.get('plane', ''))]
                    if len(pts) != 3:
                        continue
                    u = [pts[1][k] - pts[0][k] for k in range(3)]
                    v = [pts[2][k] - pts[0][k] for k in range(3)]
                    n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
                    ln = sum(x * x for x in n) ** 0.5 or 1
                    # VMF planes wind so that this cross product points into the solid
                    n = [-x / ln for x in n]
                    d = sum(n[k] * pts[0][k] for k in range(3))
                    res.append((n, d, s.get('material', '').upper(), s.get('uaxis', ''), s.get('vaxis', '')))
                out[int(m.group(1))] = res
            i = j
        i += 1
    return out


def det3(m):
    return (m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]))


def corners(sides):
    """Corners of the solid the sides' planes bound, and for each side how many corners lie on it."""
    pl = [(s[0], s[1]) for s in sides]
    pts = []
    for a in range(len(pl)):
        for b in range(a + 1, len(pl)):
            for c in range(b + 1, len(pl)):
                m = [pl[a][0], pl[b][0], pl[c][0]]
                dt = det3(m)
                if abs(dt) < 1e-9:
                    continue
                r = [pl[a][1], pl[b][1], pl[c][1]]
                p = []
                for k in range(3):
                    mk = [row[:] for row in m]
                    for i2 in range(3):
                        mk[i2][k] = r[i2]
                    p.append(det3(mk) / dt)
                if all(sum(n[k] * p[k] for k in range(3)) - d < 1e-3 for n, d in pl) and not any(max(abs(p[k] - q[k]) for k in range(3)) < 1e-3 for q in pts):
                    pts.append(p)
    on = [sum(1 for p in pts if abs(sum(n[k] * p[k] for k in range(3)) - d) < 1e-3) for n, d in pl]
    return pts, on


def inside(sides, p, m=1e-4):
    return all(sum(n[k] * p[k] for k in range(3)) - d < -m for n, d, *_ in sides)


def shape_has(shape, lo, hi, q, grow):
    """Whether (x, z) point q is inside the ideal shape in the box lo..hi grown by `grow`."""
    (u0, v0), (u1, v1) = lo, hi
    x, z = q
    if shape == 'rect':
        return u0 - grow < x < u1 + grow and v0 - grow < z < v1 + grow
    if shape in ('circle', 'oval'):
        cx, cz, rx, rz = (u0 + u1) / 2, (v0 + v1) / 2, (u1 - u0) / 2 + grow, (v1 - v0) / 2 + grow
        return rx > 0 and rz > 0 and ((x - cx) / rx) ** 2 + ((z - cz) / rz) ** 2 < 1
    rx = (u1 - u0) / 2
    ry = min(rx, v1 - v0)
    spring = v1 - ry
    if not (u0 - grow < x < u1 + grow and v0 - grow < z):
        return False
    if z < spring:
        return True
    cx = (u0 + u1) / 2
    return ((x - cx) / (rx + grow)) ** 2 + ((z - spring) / (ry + grow)) ** 2 < 1


def wall_solids(sol, x0):
    out = {}
    for sid, sides in sol.items():
        pts, _ = corners(sides)
        if pts and all(x0 - 0.01 <= p[0] <= x0 + W + 0.01 and -0.01 <= p[1] <= T + 0.01 and -0.01 <= p[2] <= H + 0.01 for p in pts):
            out[sid] = sides
    return out


def one_period(axis):
    """A texture axis with its shift brought into the first 4096 texels: pieces meeting in one plane are told
    apart for vbsp by whole periods of shift, which do not show."""
    m = re.match(r'\[\s*(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s*\]\s*(\S+)', axis or '')
    if not m:
        return axis
    sh = round(float(m.group(4)) % 4096, 3) % 4096
    return f'[{m.group(1)} {m.group(2)} {m.group(3)} {sh:.3f}] {m.group(5)}'


def faces_on(ws, normal, dist):
    out = set()
    for sides in ws.values():
        for n, d, mat, u, v in sides:
            if sum(n[k] * normal[k] for k in range(3)) > 0.999 and abs(d - dist) < 0.01:
                out.add((mat, one_period(u), one_period(v)))
    return out


def covered(ws, sid, n, d):
    """Whether another piece has a side on the same plane facing the other way: a joint, never seen."""
    return any(o != sid and any(sum(n[k] * m[k] for k in range(3)) < -0.999 and abs(d + e) < 0.01 for m, e, *_ in sides)
               for o, sides in ws.items())


def judge(label, ws, shape, x0, lo, hi, looks, edge):
    """The pieces of one block after a hole of `shape` in lo..hi (x, z relative to the block)."""
    bad = []
    for sid, sides in ws.items():
        pts, on = corners(sides)
        if len(pts) < 4 or min(on) < 3:
            bad.append(f'{sid}: a side without a face ({on})')
        if any(abs(c - round(c)) > 1e-3 for p in pts for c in p):
            bad.append(f'{sid}: corner off whole units')
        thick = min(max(d - sum(n[k] * p[k] for k in range(3)) for p in pts) for n, d, *_ in sides) if pts else 0
        if thick < 1 - 1e-6:
            bad.append(f'{sid}: {thick:.2f} thick')
    check(ws and not bad, f'{label}: {len(ws)} pieces, all valid convex brushes on whole units, none under a unit: {bad[:4]}')
    lo_w, hi_w = (x0 + lo[0], lo[1]), (x0 + hi[0], hi[1])
    wrong, n_in, n_out = [], 0, 0
    for i in range(64):
        for j in range(48):
            # off the whole units the pieces meet on
            q = (x0 + (i + 0.37) * W / 64, (j + 0.53) * H / 48)
            if shape is not None and shape_has(shape, lo_w, hi_w, q, 2.5) and not shape_has(shape, lo_w, hi_w, q, -2.5):
                continue
            p = (q[0], T / 2, q[1])
            k = sum(1 for s in ws.values() if inside(s, p))
            want = 0 if shape is not None and shape_has(shape, lo_w, hi_w, q, 0) else 1
            n_in += want == 0
            n_out += want == 1
            if k != want:
                wrong.append((round(q[0]), round(q[1]), k))
    check(not wrong and n_out > 1500 and (shape is None or n_in > 20), f'{label}: points in the hole are in no brush ({n_in}), round it in one ({n_out}): wrong {wrong[:6]}')
    if looks:
        want = tuple({(m, one_period(u), one_period(v)) for m, u, v in s} for s in looks)
        out1, in1 = faces_on(ws, [0, -1, 0], 0), faces_on(ws, [0, 1, 0], T)
        check(out1 == want[0] and in1 == want[1], f'{label}: outside and inside keep material and texture axes: {want} -> {out1} / {in1}')
    if edge and shape is not None:
        rev, open_joints = set(), []
        for sid, sides in ws.items():
            pts, _ = corners(sides)
            for n, d, mat, *_ in sides:
                if abs(n[1]) > 0.999:
                    continue
                on = [p for p in pts if abs(sum(n[k] * p[k] for k in range(3)) - d) < 1e-3]
                c = [sum(p[k] for p in on) / len(on) for k in range(3)]
                if x0 + 0.5 < c[0] < x0 + W - 0.5 and 0.5 < c[2] < H - 0.5:
                    if covered(ws, sid, n, d):
                        if mat not in (edge, 'TOOLS/TOOLSNODRAW'):
                            open_joints.append((sid, mat))
                    else:
                        rev.add(mat)
        check(rev == {edge} and not open_joints, f'{label}: faces in the hole wear the edge material {edge}, joints it or nodraw: {rev} {open_joints[:3]}')


def set_look(e, ray, mats, shift):
    e.call(cmd='face', op='select', ray=ray)
    got = None
    for m in mats:
        ok, _ = e.try_call(cmd='face', op='material', material=m)
        if ok:
            got = m
            break
    e.call(cmd='face', op='set', shift_u=shift[0], shift_v=shift[1])
    e.call(cmd='face', op='clear')
    return got


def plane_texts(vmf):
    """{solid id: [plane text of each side]}."""
    out = {}
    for m in re.finditer(r'\n\t*solid\s*\{\s*"id" "(\d+)"(.*?)\n\t*editor', vmf.replace('\r\n', '\n'), re.S):
        out[int(m.group(1))] = re.findall(r'"plane" "([^"]*)"', m.group(2))
    return out


ANGLES = [45, 30, 17]
ROWS = {45: 900, 30: 1700, 17: 2500, 23: 3400}
# one thick block at an awkward angle: the hole must still run square through it
THICK = (23, 'circle', 256)


class Turned:
    """A W×T×H block at (x0, y0) turned by `deg` round its middle: local (x, y, z) in the block's own box."""

    def __init__(self, x0, y0, deg, th=T):
        import math
        self.th = th
        self.c = (x0 + W / 2, y0 + th / 2)
        self.deg = deg
        self.cs, self.sn = math.cos(math.radians(deg)), math.sin(math.radians(deg))

    def world(self, p):
        x, y = p[0] - W / 2, p[1] - self.th / 2
        return (self.c[0] + self.cs * x - self.sn * y, self.c[1] + self.sn * x + self.cs * y, p[2])

    def local(self, p):
        x, y = p[0] - self.c[0], p[1] - self.c[1]
        return (self.cs * x + self.sn * y + W / 2, -self.sn * x + self.cs * y + self.th / 2, p[2])

    def normal(self, n):
        return [self.cs * n[0] - self.sn * n[1], self.sn * n[0] + self.cs * n[1], n[2]]

    def view(self, e):
        p = self.world((W / 2 + 0.37, -430.41, H / 2 + 40.73))
        cam(e, list(p), [6.3, 90.2 + self.deg])

    def solids(self, sol):
        out = {}
        for sid, sides in sol.items():
            pts, _ = corners(sides)
            if pts:
                loc = [self.local(q) for q in pts]
                if all(-0.6 <= q[0] <= W + 0.6 and -0.6 <= q[1] <= self.th + 0.6 and -0.01 <= q[2] <= H + 0.01 for q in loc):
                    out[sid] = sides
        return out


def judge_turned(label, tw, ws, planes, own, shape, lo, hi, look_out):
    bad = []
    for sid, sides in ws.items():
        pts, on = corners(sides)
        if len(pts) < 4 or min(on) < 3:
            bad.append(f'{sid}: a side without a face ({on})')
        thick = min(max(d - sum(n[k] * p[k] for k in range(3)) for p in pts) for n, d, *_ in sides) if pts else 0
        if thick < 1 - 1e-6:
            bad.append(f'{sid}: {thick:.2f} thick')
    check(ws and not bad, f'{label}: {len(ws)} pieces, all valid convex brushes, none under a unit: {bad[:4]}')
    frac = []
    for sid in ws:
        for (n, d, *_), pl in zip(ws[sid], planes.get(sid, [])):
            if any(sum(n[k] * o[0][k] for k in range(3)) > 0.99999 and abs(d - o[1]) < 0.01 for o in own):
                continue
            if any(abs(float(x) - round(float(x))) > 1e-9 for x in re.findall(r'-?[\d.]+(?:e-?\d+)?', pl)):
                frac.append(pl)
    check(not frac, f'{label}: every plane the cut added goes through whole-unit points: {frac[:3]}')
    # where each added upright plane meets the front face and the back face, along the wall
    nf = tw.normal([0, -1, 0])
    tt = [-nf[1], nf[0], 0]
    wf = [d for n, d in own if sum(n[k] * nf[k] for k in range(3)) > 0.9999]
    wb = [-d for n, d in own if sum(n[k] * nf[k] for k in range(3)) < -0.9999]
    shift = 0.0
    if wf and wb:
        for sides in ws.values():
            for n, d, *_ in sides:
                if abs(n[2]) > 1e-9 or abs(sum(n[k] * tt[k] for k in range(3))) < 0.5:
                    continue
                if any(sum(n[k] * o[0][k] for k in range(3)) > 0.99999 and abs(d - o[1]) < 0.01 for o in own):
                    continue
                at = lambda w: (d - w * sum(n[k] * nf[k] for k in range(3))) / sum(n[k] * tt[k] for k in range(3))
                shift = max(shift, abs(at(wf[0]) - at(wb[0])))
    check(wf and wb and shift < 0.5, f'{label}: the hole at the back face is where it is at the front: off by {shift:.4f} across {tw.th:.0f}')
    wrong, n_in, n_out = [], 0, 0
    for i in range(64):
        for j in range(48):
            q = ((i + 0.37) * W / 64, (j + 0.53) * H / 48)
            if shape is not None and shape_has(shape, lo, hi, q, 2.5) and not shape_has(shape, lo, hi, q, -2.5):
                continue
            # off the ends: the turned block's own ends are kept as they were
            if q[0] < 1.5 or q[0] > W - 1.5:
                continue
            p = tw.world((q[0], tw.th / 2, q[1]))
            k = sum(1 for sd in ws.values() if inside(sd, p))
            want = 0 if shape is not None and shape_has(shape, lo, hi, q, 0) else 1
            n_in += want == 0
            n_out += want == 1
            if k != want:
                wrong.append((round(q[0]), round(q[1]), k))
    check(not wrong and n_out > 1400 and (shape is None or n_in > 20), f'{label}: points in the hole are in no brush ({n_in}), round it in one ({n_out}): wrong {wrong[:6]}')
    nout = tw.normal([0, -1, 0])
    face = tw.world((W / 2, 0, 0))
    got = faces_on(ws, nout, sum(nout[k] * face[k] for k in range(3)))
    look_out = {(m, one_period(u), one_period(v)) for m, u, v in look_out}
    check(got == look_out, f'{label}: the outside keeps its material and texture axes: {look_out} -> {got}')


def hole_box(tw, c):
    """The hole's (x, z) box in the block's own coordinates, from the card."""
    m = tw.local(c['at'])
    return (m[0] - c['w'] / 2, c['z0']), (m[0] + c['w'] / 2, c['z0'] + c['h'])


def open_tool(e):
    """«Проём…» on the card, once; then wait until the editor reports the tool on."""
    e.click('brush:cut', frames=8)
    t0 = time.time()
    while not tool_now(e).get('shape') and time.time() - t0 < 10:
        e.settle(2)


def pick_shape(e, shape, hold=0):
    """The shape chip, pressed and let go after `hold` ms; the editor has to report that shape."""
    r = e.wait_rect(f'cut:shape:{shape}')
    c = [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'sleep': hold}, {'release': 'left'}, frames=4)
    t0 = time.time()
    while tool_now(e).get('shape') != shape and time.time() - t0 < 5:
        e.settle(2)
    return tool_now(e).get('shape')


def tool_now(e):
    return (e.ui().get('cut') or {})


def view_at(e, x0):
    cam(e, [x0 + W / 2 + 0.37, -430.41, H / 2 + 40.73], [6.3, 90.2])


e = nmlib.Ed(tag, scale=scale)
vmf_path = None
holes_before_reopen = None
turned = {}
try:
    e.settle(10)
    click_when(e, 'start:new', frames=6)
    click_when(e, 'newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Проём'}, frames=4)
    click_when(e, 'newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)

    walls = {}
    for shape, x0, a, b in SHAPES:
        made = e.call(cmd='brush', op='box', lo=[x0, 0, 0], hi=[x0 + W, T, H], material=EDGE).get('created')
        walls[shape] = made
        o = set_look(e, [x0 + 30, -300, 150, 0, 1, 0], OUT_MATS, (37, 11))
        i = set_look(e, [x0 + 30, 300, 150, 0, -1, 0], IN_MATS, (5, 3))
        check(o and i and o != i, f'{shape}: the block has a finish outside and inside: {o} / {i}')
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.settle(4)
    vmf_path = save(e)
    before = solids(open(vmf_path, encoding='utf-8', errors='replace').read())
    looks = {}
    orig = {}
    for shape, x0, a, b in SHAPES:
        ws = wall_solids(before, x0)
        orig[shape] = sorted(map(repr, ws.values()))
        looks[shape] = (faces_on(ws, [0, -1, 0], 0), faces_on(ws, [0, 1, 0], T))
        check(len(ws) == 1 and len(looks[shape][0]) == 1 and len(looks[shape][1]) == 1, f'{shape}: one block with one look a side before: {len(ws)} {looks[shape]}')

    if look:
        shape, x0, a, b = SHAPES[2]
        view_at(e, x0)
        click_at(e, (x0 + 20, 0, 100))
        check(info(e).get('selected') == 1, 'the block is selected')
        r = e.rect('brush:cut')
        check(r is not None, f'the card has «Проём…»: {r}')
        print(e.shot('look_card'))
        e.click('brush:cut', frames=8)
        click_when(e, 'cut:shape:circle', frames=6)
        pa, pb = px(e, (x0 + a[0], -0.5, a[1]), (x0 + b[0], -0.5, b[1]))
        e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 6}, frames=8)
        print(e.shot('look_dragging'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(10)
        print(e.shot('look_cut'))
        click_when(e, 'cut:done', frames=6)
        click_at(e, (x0 + 20, 0, 100))
        e.settle(6)
        print(e.shot('look_list'))
        raise SystemExit

    for shape, x0, a, b in SHAPES:
        view_at(e, x0)
        click_at(e, (x0 + 20, 0, 100))
        i = info(e)
        check(i.get('selected') == 1 and walls[shape] in (i.get('ids') or []), f'{shape}: the block picked by a click: {i.get("ids")}')
        check(e.rect('brush:cut') is not None, f'{shape}: the card has «Проём…»')
        # three ways in: the card, the bar over the selection, the command search
        if shape == 'arch':
            check(e.rect('bar:cut') is not None, 'arch: the bar over the selection has «Проём…»')
            print(e.shot('arch_bar'))
            e.click('bar:cut', frames=8)
        elif shape == 'oval':
            e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
            for ch in 'проём':
                e.inp({'text': ch}, frames=2)
            e.settle(4)
            e.key('Enter', frames=10)
        else:
            e.click('brush:cut', frames=8)
        t0 = time.time()
        while not tool_now(e).get('shape') and time.time() - t0 < 10:
            e.settle(2)
        got = pick_shape(e, shape)
        check(got == shape, f'{shape}: the tool is on with the shape picked: {tool_now(e)}')
        if shape == 'rect':
            # a right press in the middle of a drag drops it; nothing is cut
            n0 = undo_n(e)
            pa, pb = px(e, (x0 + a[0], -0.5, a[1]), (x0 + b[0], -0.5, b[1]))
            e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 10}}, {'wait': 3}, frames=6)
            mid = tool_now(e)
            e.inp({'press': 'right'}, {'wait': 2}, {'release': 'right'}, {'wait': 2}, {'release': 'left'}, frames=8)
            e.settle(6)
            check(mid.get('dragging') and not tool_now(e).get('dragging') and undo_n(e) == n0, f'rect: a right press drops the drag: {mid.get("rect")} undo {n0}->{undo_n(e)}')
            # dragged past the block's top and end, the hole stays on the block, 4 units in
            pa, pb = px(e, (x0 + 200, -0.5, 120), (x0 + W + 90, -0.5, H + 90))
            e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 10}}, {'wait': 3}, frames=6)
            r = tool_now(e).get('rect')
            e.inp({'press': 'right'}, {'wait': 2}, {'release': 'right'}, {'wait': 2}, {'release': 'left'}, frames=8)
            e.settle(6)
            check(r and r[1][0] <= x0 + W - 4 and r[1][1] <= H - 4, f'rect: a drag off the block stays 4 units inside it: {r}')
        n0 = undo_n(e)
        # a press right on the bottom edge could hit the ground; 3 units up still snaps to it
        pa, pb = px(e, (x0 + a[0], -0.5, max(a[1], 3)), (x0 + b[0], -0.5, b[1]))
        e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, frames=8)
        mid = tool_now(e)
        print(e.shot(f'{shape}_drag'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(10)
        print(shape, 'drag', mid.get('rect'), mid.get('corners'), mid.get('why'), '|', say(e)[-160:])
        check(mid.get('rect') == [[x0 + a[0], a[1]], [x0 + b[0], b[1]]], f'{shape}: the drag gives the box on the grid: {mid.get("rect")}')
        check(undo_n(e) == n0 + 1, f'{shape}: one undo step: {n0} -> {undo_n(e)}')
        cuts = info(e).get('cuts') or []
        print(shape, 'cuts', cuts)
        want = {'rect': 'окно', 'arch': 'арка', 'circle': 'круг', 'oval': 'овал'}[shape]
        check(len(cuts) == 1 and cuts[0]['name'] == want and abs(cuts[0]['w'] - (b[0] - a[0])) < 0.5 and abs(cuts[0]['h'] - (b[1] - a[1])) < 0.5,
              f'{shape}: the card lists one {want} {b[0] - a[0]}×{b[1] - a[1]}: {[(c["name"], c["w"], c["h"], c["sides"]) for c in cuts]}')
        print(e.shot(f'{shape}_cut'))
        click_when(e, 'cut:done', frames=6)
        check(tool_now(e) == {}, f'{shape}: «Готово» leaves the tool')

    # the pieces in the saved map
    vmf_path = save(e)
    sol = solids(open(vmf_path, encoding='utf-8', errors='replace').read())
    for shape, x0, a, b in SHAPES:
        judge(f'{shape} saved', wall_solids(sol, x0), shape, x0, a, b, looks[shape], EDGE)

    # undo gives the block back exactly; redo cuts again
    shape, x0, a, b = SHAPES[-1]
    keys(e, 'Control', 'z')
    p = save(e)
    ws = wall_solids(solids(open(p, encoding='utf-8', errors='replace').read()), x0)
    check(sorted(map(repr, ws.values())) == orig[shape], f'{shape}: Ctrl+Z gives back the block exactly: {len(ws)} solids')
    keys(e, 'Control', 'y')
    p = save(e)
    ws = wall_solids(solids(open(p, encoding='utf-8', errors='replace').read()), x0)
    judge(f'{shape} after Ctrl+Y', ws, shape, x0, a, b, looks[shape], EDGE)

    # the card: move the circle, resize it, fill the oval in
    shape, x0, a, b = SHAPES[2]
    view_at(e, x0)
    click_at(e, (x0 + 20, 0, 100))
    cuts = info(e).get('cuts') or []
    check(len(cuts) == 1 and cuts[0]['name'] == 'круг', f'circle: picking a piece shows the opening on the card: {cuts}')
    n0 = undo_n(e)
    click_when(e, 'hole:0:right', frames=8)
    e.settle(6)
    cuts2 = info(e).get('cuts') or []
    print('moved', cuts2, say(e)[-120:])
    check(undo_n(e) == n0 + 1 and len(cuts2) == 1 and abs(cuts2[0]['at'][0] - cuts[0]['at'][0] - 16) < 0.5, f'circle: ▶ moves it 16 along: {cuts[0]["at"]} -> {cuts2[0]["at"] if cuts2 else None}')
    print(e.shot('circle_moved'))
    r = e.wait_rect('hole:0:size0')
    e.click('hole:0:size0', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '128'}, {'key': 'Enter'}, frames=8)
    e.settle(8)
    cuts3 = info(e).get('cuts') or []
    print('resized', cuts3, say(e)[-120:])
    check(len(cuts3) == 1 and abs(cuts3[0]['w'] - 128) < 0.5 and cuts3[0]['name'] in ('овал', 'круг'), f'circle: the width field makes it 128 wide: {cuts3}')
    print(e.shot('circle_resized'))
    shape, x0, a, b = SHAPES[3]
    view_at(e, x0)
    click_at(e, (x0 + 10, 0, 30))
    n0 = undo_n(e)
    click_when(e, 'hole:0:fill', frames=8)
    e.settle(6)
    check(undo_n(e) == n0 + 1 and not (info(e).get('cuts') or []), f'oval: «Заделать» fills it in: {info(e).get("cuts")}')
    vmf_path = save(e)
    sol = solids(open(vmf_path, encoding='utf-8', errors='replace').read())
    _, cx0, ca, cb = SHAPES[2]
    cx = (ca[0] + cb[0]) / 2 + 16
    w2 = 128
    judge('circle moved and resized', wall_solids(sol, cx0), 'oval', cx0, (cx - w2 / 2, ca[1]), (cx + w2 / 2, cb[1]), looks['circle'], EDGE)
    judge('oval filled in', wall_solids(sol, SHAPES[3][1]), None, SHAPES[3][1], a, b, looks['oval'], None)
    holes_before_reopen = {}
    for shape, x0, a, b in SHAPES[:3]:
        view_at(e, x0)
        click_at(e, (x0 + 10, 0, 30) if shape != 'rect' else (x0 + 20, 0, 100))
        holes_before_reopen[shape] = [(c['name'], round(c['w']), round(c['h']), round(c['z0'])) for c in info(e).get('cuts') or []]

    # blocks turned 45°, 30° and 17°
    turned = {}
    for deg in ANGLES:
        for shape, x0, a, b in SHAPES:
            tw = Turned(x0, ROWS[deg], deg)
            made = e.call(cmd='brush', op='box', lo=[x0, ROWS[deg], 0], hi=[x0 + W, ROWS[deg] + T, H], material=EDGE).get('created')
            set_look(e, [x0 + 30, ROWS[deg] - 300, 150, 0, 1, 0], OUT_MATS, (37, 11))
            set_look(e, [x0 + 30, ROWS[deg] + 300, 150, 0, -1, 0], IN_MATS, (5, 3))
            e.call(cmd='brush', op='select', brush=made)
            e.call(cmd='brush', op='rotate', deg=deg, pivot=[tw.c[0], tw.c[1], 0])
            turned[(deg, shape)] = (tw, made)
    deg, shape, th = THICK
    x0 = SHAPES[[s[0] for s in SHAPES].index(shape)][1]
    tw = Turned(x0, ROWS[deg], deg, th)
    made = e.call(cmd='brush', op='box', lo=[x0, ROWS[deg], 0], hi=[x0 + W, ROWS[deg] + th, H], material=EDGE).get('created')
    set_look(e, [x0 + 30, ROWS[deg] - 300, 150, 0, 1, 0], OUT_MATS, (37, 11))
    set_look(e, [x0 + 30, ROWS[deg] + th + 300, 150, 0, -1, 0], IN_MATS, (5, 3))
    e.call(cmd='brush', op='select', brush=made)
    e.call(cmd='brush', op='rotate', deg=deg, pivot=[tw.c[0], tw.c[1], 0])
    turned[(deg, shape)] = (tw, made)
    e.call(cmd='brush', op='clear')
    p = save(e)
    sol0 = solids(open(p, encoding='utf-8', errors='replace').read())
    own, looks_t, orig_t = {}, {}, {}
    for (deg, shape), (tw, made) in turned.items():
        ws = tw.solids(sol0)
        if len(ws) != 1:
            # the other way round
            tw.__init__(SHAPES[[s[0] for s in SHAPES].index(shape)][1], ROWS[deg], -deg, tw.th)
            ws = tw.solids(sol0)
        own[(deg, shape)] = [(n, d) for n, d, *_ in next(iter(ws.values()))] if ws else []
        orig_t[(deg, shape)] = sorted(map(repr, ws.values()))
        nout = tw.normal([0, -1, 0])
        face = tw.world((W / 2, 0, 0))
        looks_t[(deg, shape)] = faces_on(ws, nout, sum(nout[k] * face[k] for k in range(3)))
        check(len(ws) == 1 and len(looks_t[(deg, shape)]) == 1, f'{deg}° {shape}: one turned block with one look outside: {len(ws)} {looks_t[(deg, shape)]}')
    for (deg, shape), (tw, made) in turned.items():
        a, b = SHAPES[[s[0] for s in SHAPES].index(shape)][2:]
        tw.view(e)
        click_at(e, tw.world((20, 0, 100)))
        i = info(e)
        check(i.get('selected') == 1 and made in (i.get('ids') or []), f'{deg}° {shape}: the turned block picked by a click: {i.get("ids")}')
        open_tool(e)
        check(bool(tool_now(e).get('shape')), f'{deg}° {shape}: one press on «Проём…» turns the tool on: {tool_now(e)}')
        # a press held past egui's 0.8 s click limit stands in for a slow frame between press and release
        hold = 1000 if (deg, shape) == (30, 'rect') else 0
        got = pick_shape(e, shape, hold)
        check(got == shape, f'{deg}° {shape}: the chip takes the press (held {hold} ms): {got}')
        n0 = undo_n(e)
        pa, pb = px(e, tw.world((a[0], -0.5, max(a[1], 3))), tw.world((b[0], -0.5, b[1])))
        e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, frames=8)
        mid = tool_now(e)
        if (deg, shape) in ((17, 'circle'), (45, 'arch')):
            print(e.shot(f'a{deg}_{shape}_drag'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(10)
        cuts = info(e).get('cuts') or []
        r = mid.get('rect')
        print(deg, shape, 'drag', r, '| cuts', [(c['name'], c['w'], c['h'], c['z0'], c['sides']) for c in cuts], '|', say(e)[-140:])
        want = {'rect': 'окно', 'arch': 'арка', 'circle': 'круг', 'oval': 'овал'}[shape]
        check(undo_n(e) == n0 + 1 and len(cuts) == 1 and cuts[0]['name'] == want and r and abs(cuts[0]['w'] - (r[1][0] - r[0][0])) < 1 and abs(cuts[0]['h'] - (r[1][1] - r[0][1])) < 0.5,
              f'{deg}° {shape}: one undo step, the card lists one {want} the size dragged: {r} -> {[(c["name"], round(c["w"], 2), c["h"]) for c in cuts]}')
        if (deg, shape) in ((17, 'circle'), (45, 'arch'), (30, 'oval'), (23, 'circle')):
            print(e.shot(f'a{deg}_{shape}_cut'))
        click_when(e, 'cut:done', frames=6)
        turned[(deg, shape)] = (tw, made, cuts[0] if cuts else None)
    p = save(e)
    txt = open(p, encoding='utf-8', errors='replace').read()
    sol, planes = solids(txt), plane_texts(txt)
    for (deg, shape), (tw, made, c) in turned.items():
        if c is None:
            continue
        lo, hi = hole_box(tw, c)
        judge_turned(f'{deg}° {shape} saved', tw, tw.solids(sol), planes, own[(deg, shape)], shape, lo, hi, looks_t[(deg, shape)])

    # Ctrl+Z gives the last turned block back exactly
    keys(e, 'Control', 'z')
    p = save(e)
    last = list(turned)[-1]
    tw = turned[last][0]
    ws = tw.solids(solids(open(p, encoding='utf-8', errors='replace').read()))
    check(sorted(map(repr, ws.values())) == orig_t[last], f'{last[0]}° {last[1]}, {tw.th:.0f} thick: Ctrl+Z gives back the turned block exactly: {len(ws)} solids')
    keys(e, 'Control', 'y')

    # ▶ on the card moves the 30° circle along its wall
    tw, made, c = turned[(30, 'circle')]
    tw.view(e)
    click_at(e, tw.world((10, 0, 30)))
    before_mv = (info(e).get('cuts') or [None])[0]
    n0 = undo_n(e)
    click_when(e, 'hole:0:right', frames=8)
    e.settle(6)
    after_mv = (info(e).get('cuts') or [None])[0]
    moved = None
    if before_mv and after_mv:
        moved = sum((after_mv['at'][k] - before_mv['at'][k]) ** 2 for k in range(3)) ** 0.5
    print('30° circle moved', before_mv and before_mv['at'], after_mv and after_mv['at'], say(e)[-120:])
    check(undo_n(e) == n0 + 1 and moved is not None and abs(moved - 16) < 1, f'30° circle: ▶ moves it 16 along the wall: {moved}')
    print(e.shot('a30_circle_moved'))
    p = save(e)
    txt = open(p, encoding='utf-8', errors='replace').read()
    if after_mv:
        lo, hi = hole_box(tw, after_mv)
        judge_turned('30° circle moved', tw, tw.solids(solids(txt)), plane_texts(txt), own[(30, 'circle')], 'circle', lo, hi, looks_t[(30, 'circle')])
    vmf_path = p
    for (deg, shape), (tw, made, c) in turned.items():
        tw.view(e)
        click_at(e, tw.world((10, 0, 30)))
        holes_before_reopen[f'{deg}_{shape}'] = [(c['name'], round(c['w']), round(c['h']), round(c['z0'])) for c in info(e).get('cuts') or []]
    print('before reopen', holes_before_reopen)
except (RuntimeError, SystemExit) as x:
    if not isinstance(x, SystemExit):
        check(False, f'stopped at {x}')
finally:
    e.stop()

if not look and vmf_path:
    e = nmlib.Ed(tag + 'r', args=[vmf_path], scale=scale)
    try:
        e.wait_loaded()
        e.settle(10)
        t0 = time.time()
        while time.time() - t0 < 6:
            if e.ui().get('tour') is not None:
                e.key('Escape', frames=6)
                break
            e.settle(3)
        again = {}
        for shape, x0, a, b in SHAPES[:3]:
            view_at(e, x0)
            click_at(e, (x0 + 10, 0, 30) if shape != 'rect' else (x0 + 20, 0, 100))
            again[shape] = [(c['name'], round(c['w']), round(c['h']), round(c['z0'])) for c in info(e).get('cuts') or []]
        for (deg, shape), (tw, *_) in turned.items():
            tw.view(e)
            click_at(e, tw.world((10, 0, 30)))
            again[f'{deg}_{shape}'] = [(c['name'], round(c['w']), round(c['h']), round(c['z0'])) for c in info(e).get('cuts') or []]
            if (deg, shape) == (17, 'circle'):
                print(e.shot('a17_reopened'))
        print('after reopen', again)
        check(again == holes_before_reopen and all(again.values()), f'save → reopen: the card lists the same openings: {again}')
        print(e.shot('reopened'))
    except RuntimeError as x:
        check(False, f'reopen stopped at {x}')
    finally:
        e.stop()
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(__file__), 'h_vbsp.py'), vmf_path], capture_output=True, text=True, errors='replace')
    print(r.stdout[-1500:])
    check(r.returncode == 0, 'vbsp++ on the saved map: no leak, no bad brush, no warning')

nmlib.finish()
