"""Road by points, by real input on a fresh map with a hill.
  1. «Земля → Дорога», «бордюр» in its card, five clicks over the flank of a hill, Enter: one undo step. Along
     the whole middle line the road's top is 1–5 units over the ground, the ground is level across the road
     (left and right edge within 4 units, 2 % of the width), the road climbs the hill (it is not cut through it), the materials
     are the asphalt and the kerb;
  2. a click on the road takes all of it; its card switches the edge to «обочина»: one undo step, the shoulder's
     gravel appears; a point dragged away and back leaves the ground under and beside the road as it was, and
     «Удалить дорогу» with Ctrl+Z / Ctrl+Y leaves it as it was too;
  3. on a block platform a two-point road lies 3 units over the block top; a straight road on the flat costs
     a few pieces per 100 m, the hill road some tens (each under its budget);
  4. saved, reopened: the road shows its five points again, no bar of block tools over them; a point dragged
     rebuilds it as one undo step, the road is under the new place and gone from the old; saved, reopened, a
     second point dragged, saved, reopened: both moves kept, and between saves everything the moved road does
     not reach (the platform road, its block, far ground, other records) is byte for byte the same; a copy
     written right after the last reopen equals the file;
  5. a draft compile (vbsp++) of the saved map: no leak, no bad brush, no editor keys, the asphalt is in the bsp.
Shots from above and from low beside the road. usage: shape_road.py   env TER_EXE, SHAPE_PORT"""
import math, os, re, shutil, struct, subprocess, sys, time, zlib

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbshape')
os.environ.setdefault('TER_PORT', os.environ.get('SHAPE_PORT', '27893'))
os.environ.setdefault('TER_EXE', SB + '/shapetarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'shape_road'
ASPHALT, KERB, GRAVEL = 'CONCRETE/CONCRETEFLOOR037A', 'CONCRETE/CONCRETEFLOOR011A', 'NATURE/GRAVELFLOOR004A'
WIDTH = 192
HALF = WIDTH / 2
METRE = 52.49
# pieces per 100 m at most: the hill road with its kerbs and with its shoulders, and a straight road on the
# hill's gentle foot (15 units of fall over 26 m; on level ground the same road is one piece)
HILL_BUDGET, FLAT_BUDGET = 120, 20


def ctrl_to(e, n, key):
    """Ctrl and a key with the mouse left where it is, then the undo count by the clock."""
    e.inp({'key_down': 'Control'}, {'key': key}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 20 and steps(e) != n:
        time.sleep(0.2)
    e.settle(6)
    return steps(e)


def per_100m(rep):
    return rep.get('made', 0) * 100 / max(1e-9, (rep.get('length') or 0) / METRE)


def info(e):
    return e.call(cmd='shape', op='info')


def steps(e):
    return e.call(cmd='status').get('undo', 0)


def wait_steps(e, n0, want=1, t=30):
    t0 = time.time()
    while time.time() - t0 < t and steps(e) < n0 + want:
        e.settle(3)
    return steps(e) - n0


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if e.rect('report:ok'):
                e.click('report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def curve(pts, step=16.0):
    """The editor's Catmull-Rom through the points (points::curve), as (x, y) samples."""
    n = len(pts)
    at = lambda i: pts[max(0, min(n - 1, i))]
    out = [tuple(pts[0])]
    for i in range(n - 1):
        p0, p1, p2, p3 = at(i - 1), at(i), at(i + 1), at(i + 2)
        k = max(1, math.ceil(math.dist(p1, p2) / step))
        for j in range(1, k + 1):
            t = j / k
            out.append(tuple(0.5 * (2 * p1[a] + (p2[a] - p0[a]) * t + (2 * p0[a] - 5 * p1[a] + 4 * p2[a] - p3[a]) * t * t + (3 * p1[a] - p0[a] - 3 * p2[a] + p3[a]) * t ** 3) for a in range(2)))
    return out


def across(c, i):
    """The unit normal of the curve at sample i."""
    a, b = c[max(0, i - 1)], c[min(len(c) - 1, i + 1)]
    dx, dy = b[0] - a[0], b[1] - a[1]
    l = math.hypot(dx, dy) or 1
    return -dy / l, dx / l


def probe(e, pts):
    out = []
    for k in range(0, len(pts), 300):
        out += e.call(cmd='shape', op='probe', at=[list(p) for p in pts[k:k + 300]])['at']
    return out


def lies(e, clicked, name, kerb_edge=16, least=100):
    """The road over its ground: along the middle line its top within 1.25..5.25 units over the ground (it is laid
    3 over; between the ground's own corners its triangles may sag a little under a bend in the road's slope);
    across it, near both sides of the surface and on the edge pieces, the ground never comes up to the
    top, and the top stands no more than 7 over it: the middle's 5.25 and half the cross tilt the ground may keep
    (a kerb, 16 wide, stands 6 higher still)."""
    c = curve(clicked)
    inner = c[6:-6]
    r = probe(e, inner)
    gap = [p['top'] - p['ground'] for p in r if p['top'] is not None and p['ground'] is not None]
    missing = sum(1 for p in r if p['top'] is None)
    bad = [g for g in gap if not 1.25 <= g <= 5.25]
    if bad:
        print('   off at', [(round(q[0]), round(q[1]), round(p['top'] - p['ground'], 2)) for q, p in zip(inner, r) if p['top'] is not None and p['ground'] is not None and not 1.25 <= p['top'] - p['ground'] <= 5.25])
    print(f'   {name}: {len(gap)} samples, top over ground {min(gap):.2f}..{max(gap):.2f}, missing {missing}')
    check(missing == 0 and len(gap) > least and not bad, f'{name}: along the middle the top 1.25–5.25 units over the ground ({len(bad)} off, {missing} with no road)')
    # the first and last stretch left out: there this script's own curve and the editor's part by a few units
    sec = list(range(14, len(c) - 14, 2))
    worst = {}
    # on the inside of a tight bend the outer edge piece is pinched: fewer hits at the very edge
    kerb = 6.0 if kerb_edge == 16 else 0.0
    # the surface probed 20 inside its edge: this script's curve may sit some units off the editor's; a kerb on the
    # inside of a bend is pinched in that far, so with kerbs the surface probe may stand on one
    lim = {HALF - 8: 7.0 + kerb, HALF - kerb_edge - 20: 7.0 + kerb}
    lim.update({-k: v for k, v in list(lim.items())})
    for off in lim:
        pts = []
        for i in sec:
            nx, ny = across(c, i)
            pts.append((c[i][0] + nx * off, c[i][1] + ny * off))
        got = [(q, p['top'] - p['ground']) for q, p in zip(pts, probe(e, pts)) if p['top'] is not None and p['ground'] is not None]
        g = [x[1] for x in got]
        worst[off] = (round(min(g), 2), round(max(g), 2), len(g)) if g else (None, None, 0)
        if g and (min(g) <= 0.0 or max(g) > lim[off]):
            print(f'   {name}: offset {off} worst at', [(round(q[0]), round(q[1]), round(v, 2)) for q, v in got if v <= 0.0 or v > lim[off]][:6])
    print(f'   {name}: across (offset: min, max gap, samples)', worst)
    check(all(w[2] >= (0.7 if abs(k) == HALF - 8 else 0.9) * len(sec) and w[0] > 0.0 and w[1] <= lim[k] for k, w in worst.items()), f'{name}: across the road the ground stays under the top, the top no more than 7 over it ({worst})')
    # level across: ground at both edges (and under the kerbs) the same
    left, right, idx = [], [], list(range(6, len(c) - 6, 4))
    for i in idx:
        nx, ny = across(c, i)
        for off, lst in ((HALF - 8, left), (-(HALF - 8), right)):
            lst.append((c[i][0] + nx * off, c[i][1] + ny * off))
    gl, gr = probe(e, left), probe(e, right)
    tilt = [abs(a['ground'] - b['ground']) for a, b in zip(gl, gr) if a['ground'] is not None and b['ground'] is not None]
    worst = sorted(zip(tilt, idx), reverse=True)[:3]
    print('   worst tilt', [(round(t, 2), c[i]) for t, i in worst])
    check(len(tilt) == len(idx) and max(tilt) <= 4.0, f'{name}: ground level across the road (worst {max(tilt):.2f} units over {len(tilt)} sections)')
    return c, r


def chunks(text):
    """The file cut at each top-level block and each solid of the world: a change shows as a chunk that differs."""
    return re.split(r'(?m)^(?=(?:entity|world|versioninfo|visgroups|viewsettings|cameras|cordons?)\r?$|\tsolid\r?$)', text)


def ids_of(rec):
    v = ''.join(re.findall(r'"rh_ids(?:_\d+)?" "([^"]*)"', rec))
    return [x for x in v.split(';') if x]


def platform_parts(text):
    """The platform road's record (two points), the entity holding its pieces and the block it lies on."""
    out = []
    ch = chunks(text)
    for x in ch:
        m = re.search(r'"rh_pts" "([^"]*)"', x)
        if '"rh_shape" "road' in x and m and m.group(1).count(';') == 2:
            out.append(x)
            ids = set(ids_of(x))
            out += [y for y in ch if y.startswith('	solid') and (re.search(r'"id" "(\d+)"', y) or [0, 0])[1] in ids]
    out += [x for x in ch if 'CONCRETE/CONCRETEFLOOR001A' in x]
    return out


def bbox(x):
    xs, ys = [], []
    for a, b, _ in re.findall(r'\((-?[\d.e+-]+) (-?[\d.e+-]+) (-?[\d.e+-]+)\)', x):
        xs.append(float(a))
        ys.append(float(b))
    return (min(xs), min(ys), max(xs), max(ys)) if xs else None


def stable(old, new, keep, name, reach):
    """Everything of `old` the moved road does not reach is in `new` byte for byte: the platform road (`keep`),
    ground away from the road's old and new line (`reach`), the other records and the header."""
    nc = set(chunks(new))
    lost = [x for x in chunks(old) if x not in nc]
    kept_bad = [x[:120] for x in keep if x not in nc]
    check(not kept_bad, f'{name}: the platform road, its pieces and block are byte for byte as before ({len(kept_bad)} changed)')
    far = []
    for x in lost:
        if x.startswith(('versioninfo', 'viewsettings', 'cameras')):
            continue
        if x.startswith('entity') and '"rh_shape" "road' in x:
            continue
        # the entity of the moved road's pieces: every solid inside lies along the road
        b = bbox(x)
        near = b is not None and any(b[0] - 600 <= p[0] <= b[2] + 600 and b[1] - 600 <= p[1] <= b[3] + 600 for p in reach)
        if not near:
            far.append(x[:160])
    print(f'   {name}: {len(lost)} of {len(chunks(old))} chunks changed, {len(far)} away from the road')
    check(not far, f'{name}: nothing away from the moved road changed ({far[:3]})')


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
pic = W + '/road_hill.png'
os.makedirs(W, exist_ok=True)
N = 129
raw = b''.join(b'\x00' + b''.join(struct.pack('>H', round(65535 * math.exp(-(((x / (N - 1) - 0.5) * 4096) ** 2 + ((y / (N - 1) - 0.5) * 4096) ** 2) / (2 * 700.0 ** 2)))) for x in range(N)) for y in range(N))
chunk = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
open(pic, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', N, N, 16, 0, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))

e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='дороги', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    # the hill: a picture of heights, as «Земля → Из картинки» takes it
    e.call(cmd='heightmap', op='show', on=True)
    e.settle(6)
    e.call(cmd='heightmap', op='pick_result', what='image', path=pic)
    e.call(cmd='heightmap', op='set', height=384, smooth='none')
    e.call(cmd='heightmap', op='create')
    e.settle(20)
    e.call(cmd='heightmap', op='show', on=False)
    e.settle(6)
    hz = e.call(cmd='heightmap', op='sample', at=[[0, 0], [0, 380], [1800, 0]])['z']
    check(hz[0] - hz[2] > 300, f'a hill to drive over: {hz}')
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    tops = {}

    def top(c, h=4200):
        """Screen point of a ground point under a camera from above; measured while the tool is armed (the
        cursor's ground point is known then), the same camera later reuses it."""
        e.call(cmd='camera', pos=[c[0], c[1], h + 400], ang=[89.9, 90])
        e.settle(12)
        if (c, h) in tops:
            return tops[(c, h)]

        def at(sx, sy):
            for _ in range(6):
                e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = info(e).get('cur')
                if p is not None:
                    return p
                e.settle(4)
            raise RuntimeError('no ground under the cursor')
        # below the middle: the drawing panel over the top of the view grows with the road's material rows
        a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 120)
        m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 120], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 120]]
        det = m[0][0] * m[1][1] - m[0][1] * m[1][0]
        check(abs(det) > 1e-6, f'screen mapping from above at {c}')
        tops[(c, h)] = lambda p: [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                                  cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]
        return tops[(c, h)]

    def clicks(s, pts):
        for p in pts:
            e.inp({'move': s(p)}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 550}, frames=3)

    def low(name, c, yaw=0, back=900, h=None):
        a = math.radians(yaw)
        g = e.call(cmd='heightmap', op='sample', at=[[c[0] - back * math.cos(a), c[1] - back * math.sin(a)]])['z'][0] or 0
        e.call(cmd='camera', pos=[c[0] - back * math.cos(a), c[1] - back * math.sin(a), (h or 120) + g], ang=[8, yaw])
        e.settle(25)
        return e.shot(name)

    # 1: the tool from the «Земля» group, the kerb from its card
    e.call(cmd='select', clear=True)

    def road_tool():
        if not e.rect('tool:Дорога') and not e.rect('group:row:ground'):
            e.click('group:ground', frames=6)
        if not e.rect('tool:Дорога') and e.rect('group:more:ground'):
            e.click('group:more:ground', frames=6)
        if not e.rect('tool:Дорога'):
            print('   rects', sorted(k for k in (e.ui().get('rects') or {}) if k.startswith(('tool:', 'group:'))), e.shot('no_tool'))
        e.click('tool:Дорога', frames=8)
    road_tool()
    i = info(e)
    check(i['armed'] and i['what'] == 'road', f'«Дорога» starts drawing a road ({i["armed"]}, {i["what"]})')
    u = e.ui().get('rects') or {}
    check(all(k in u for k in ('shape:width', 'shape:mat:0', 'shape:mat:3', 'shape:edge:1')), f'road card: width, surface, edges ({sorted(k for k in u if k.startswith("shape:"))})')
    e.click('shape:edge:1', frames=4)
    check(info(e)['edge'] == 1, 'card: «бордюр» chosen')
    R = [(-1750, -150), (-800, 250), (0, 380), (800, 250), (1750, -150)]
    s = top((0, 0))
    clicks(s, R)
    i = info(e)
    check(len(i['pts']) == 5 and len(i['labels']) == 4, f'five points, four lengths shown ({len(i["pts"])}, {[t[1] for t in i["labels"]]})')
    e.shot('road_drawing')
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0) == 1, 'road: Enter lays it as one undo step')
    e.settle(10)
    i = info(e)
    rep = i['report'] or {}
    print('   report', {k: rep.get(k) for k in ('made', 'stations', 'moved', 'length', 'mats', 'warn', 'ms', 'ms_parts')})
    print('   last', i.get('last'))
    check(i['sel'] is not None and i['sel']['what'] == 'road' and rep.get('made', 0) > 20, f'road: made and selected ({rep.get("made")} pieces)')
    check(set(rep.get('mats') or []) == {ASPHALT, KERB}, f'road: asphalt with a kerb ({rep.get("mats")})')
    check((rep.get('moved') or 0) > 50, f'road: the ground under it was levelled ({rep.get("moved")} vertices)')
    check(per_100m(rep) <= HILL_BUDGET, f'road: {per_100m(rep):.0f} pieces per 100 m over the hill with kerbs (at most {HILL_BUDGET}; {rep.get("made")} pieces, {rep.get("stations")} sections)')
    e.shot('road_top')
    c, r = lies(e, R, 'road')
    mid = r[len(r) // 2]
    check(mid['ground'] is not None and mid['ground'] > hz[2] + 200, f'road: it climbs the hill (ground under its middle {mid["ground"]}, foot {hz[2]})')
    low('road_low_side', (0, 380), yaw=90, back=1100, h=180)
    low('road_low_along', (-800, 250), yaw=10, back=700, h=60)
    low('road_kerb', (-400, 330), yaw=95, back=260, h=40)

    # 2: a click on the road takes it whole; the card switches to a shoulder
    e.call(cmd='select', clear=True)
    e.settle(4)
    s = top((0, 0))
    p = c[len(c) // 3]
    e.inp({'move': s(p)}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(6)
    i = info(e)
    sel_n = e.call(cmd='brush', op='info').get('selected') or 0
    check(i['sel'] is not None and i['sel']['what'] == 'road' and sel_n == len(i['sel']['ids']), f'a click takes the whole road ({sel_n} of {i["sel"] and len(i["sel"]["ids"])})')
    u = e.ui().get('rects') or {}
    check(all(k in u for k in ('road:width', 'road:mat:1', 'road:edge:2', 'road:points', 'road:delete')), f'road card shown ({sorted(k for k in u if k.startswith("road:"))})')
    check(not any(k.startswith('bar:') for k in u), f'selected road: no bar of block tools over its points ({sorted(k for k in u if k.startswith("bar:"))})')
    e.shot('road_card')
    n0 = steps(e)
    e.click('road:edge:2', frames=8)
    check(wait_steps(e, n0) == 1, 'card: «обочина» rebuilds as one undo step')
    e.settle(8)
    # the keys right after a card button, the mouse still resting on it
    check(ctrl_to(e, n0, 'z') == n0 and (info(e).get('sel') or {}).get('edge') != 2, f'card: Ctrl+Z over «обочина» undoes it (edge {(info(e).get("sel") or {}).get("edge")})')
    check(ctrl_to(e, n0 + 1, 'y') == n0 + 1 and (info(e).get('sel') or {}).get('edge') == 2, f'card: Ctrl+Y over «обочина» brings it back (edge {(info(e).get("sel") or {}).get("edge")})')
    rep = info(e)['report'] or {}
    check(set(rep.get('mats') or []) == {ASPHALT, GRAVEL} and (info(e).get('sel') or {}).get('edge') == 2, f'shoulder: gravel beside the asphalt ({rep.get("mats")}), kept {rep.get("kept")} of {rep.get("made")}')
    check(per_100m(rep) <= HILL_BUDGET, f'shoulder: {per_100m(rep):.0f} pieces per 100 m over the hill (at most {HILL_BUDGET})')
    lies(e, R, 'road with shoulders', kerb_edge=48)
    low('road_shoulder', (-400, 330), yaw=95, back=320, h=50)
    # the markings in the hill road's bend close up from above
    cm = c[len(c) // 2]
    e.call(cmd='camera', pos=[cm[0], cm[1], (e.call(cmd='heightmap', op='sample', at=[list(cm)])['z'][0] or 0) + 650], ang=[89.9, 90])
    e.settle(25)
    e.shot('bend_marks_hill_top')

    # 2b: a point dragged away and back to its place leaves the ground under and beside the road as it was; the
    # road deleted from its card leaves the ground alone, and so do undo and redo of that
    def ground_grid():
        pts = []
        for i in range(6, len(c) - 6, 6):
            nx, ny = across(c, i)
            for off in (0, 60, -60, 130, -130, 250, -250, 400, -400):
                pts.append([c[i][0] + nx * off, c[i][1] + ny * off])
        return e.call(cmd='heightmap', op='sample', at=pts)['z']

    def same_ground(a, b):
        d = [abs(x - y) for x, y in zip(a, b) if x is not None and y is not None]
        return len(d) == len(a) and max(d) < 0.01, round(max(d), 3) if d else None

    def key_to(n, key):
        # the mouse stays where it is: over the card button just pressed
        e.inp({'key_down': 'Control'}, {'key': key}, {'key_up': 'Control'}, frames=6)
        t0 = time.time()
        while time.time() - t0 < 20 and steps(e) != n:
            time.sleep(0.2)
        e.settle(6)
        return steps(e)

    s = top((0, 0))
    G0 = ground_grid()
    i = info(e)
    whole0 = len(i['sel']['ids'])
    k = 1
    home = i['sel']['pts'][k]

    def away_and_back(name):
        for n, to in enumerate(((home[0], home[1] + 320), (home[0], home[1]))):
            q = (info(e).get('pts_px') or [None] * 5)[k] or s(home)
            n0 = steps(e)
            e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s(to), 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
            check(wait_steps(e, n0) == 1, f'{name}point {"away" if n == 0 else "back"}: one undo step')
            e.settle(6)
    away_and_back('')
    i = info(e)
    back = i['sel'] and i['sel']['pts'][k]
    ok, worst = same_ground(G0, ground_grid())
    check(bool(back) and back[:2] == home[:2], f'the point is back on its place ({back and back[:2]}, was {home[:2]})')
    check(ok and i['sel'] is not None and len(i['sel']['ids']) == whole0, f'away and back: the ground under and beside the road is as it was (worst {worst} units over {len(G0)} spots), {i["sel"] and len(i["sel"]["ids"])} of {whole0} pieces')
    blocks = lambda: e.call(cmd='brush', op='info').get('brushes')
    B0 = blocks()
    n0 = steps(e)
    e.click('road:delete', frames=8)
    check(wait_steps(e, n0) == 1, '«Удалить дорогу»: one undo step')
    e.settle(6)
    ok, worst = same_ground(G0, ground_grid())
    check(blocks() == B0 - whole0 and ok, f'«Удалить дорогу»: the road is gone ({B0 - blocks()} of {whole0} pieces), the ground stays as it was (worst {worst})')
    key_to(n0, 'z')
    ok, worst = same_ground(G0, ground_grid())
    check(steps(e) == n0 and blocks() == B0 and ok, f'Ctrl+Z: the road is back ({blocks()} of {B0} blocks), the ground as it was (worst {worst})')
    key_to(n0 + 1, 'y')
    ok, worst = same_ground(G0, ground_grid())
    check(steps(e) == n0 + 1 and blocks() == B0 - whole0 and ok, f'Ctrl+Y: the road is gone again, the ground as it was (worst {worst})')
    key_to(n0, 'z')
    # the road brought back by undo: away and back once more, the ground still as it first was
    e.inp({'move': s(c[len(c) // 3])}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(6)
    check(info(e)['sel'] is not None, 'the road brought back is selected by a click')
    if info(e)['sel'] is not None:
        away_and_back('after undo: ')
        ok, worst = same_ground(G0, ground_grid())
        check(ok, f'after undo, away and back: the ground as it first was (worst {worst})')
    e.call(cmd='select', clear=True)

    # 3: on a block platform
    g0 = e.call(cmd='heightmap', op='sample', at=[[1450, -1550]])['z'][0]
    ptop = round(g0) + 48
    e.call(cmd='brush', op='box', lo=[1000, -1950, ptop - 64], hi=[1900, -1150, ptop], material='CONCRETE/CONCRETEFLOOR001A', detail=False)
    e.call(cmd='select', clear=True)
    e.settle(6)
    road_tool()
    e.click('shape:edge:0', frames=4)
    P = [(1150, -1800), (1750, -1300)]
    s = top((1450, -1550), 2400)
    clicks(s, P)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0) == 1, 'platform road: one undo step')
    e.settle(8)
    rep = info(e)['report'] or {}
    pr = probe(e, curve(P)[3:-3])
    ptops = [x['top'] for x in pr]
    check(all(t is not None and abs(t - ptop - 3) < 0.6 for t in ptops) and rep.get('on_blocks') == rep.get('samples'), f'platform road: 3 units over the block top {ptop} ({min(t for t in ptops if t is not None)}..{max(t for t in ptops if t is not None)}), on blocks {rep.get("on_blocks")}/{rep.get("samples")}')
    check((rep.get('moved') or 0) == 0, f'platform road: the terrain under the platform untouched ({rep.get("moved")})')
    low('platform_low', (1450, -1550), yaw=40, back=700, h=ptop - g0 + 60)
    e.call(cmd='select', clear=True)

    # 3a: a straight road on the hill's gentle foot
    road_tool()
    F = [(-1900, -1700), (-1200, -1700), (-500, -1700)]
    s = top((-1200, -1700), 2400)
    clicks(s, F)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0) == 1, 'flat road: one undo step')
    e.settle(8)
    i = info(e)
    rep = i['report'] or {}
    check(per_100m(rep) <= FLAT_BUDGET, f'flat road: {per_100m(rep):.0f} pieces per 100 m (at most {FLAT_BUDGET}; {rep.get("made")} pieces over {(rep.get("length") or 0) / METRE:.1f} m)')
    # the points as the editor took them from the clicks
    lies(e, [tuple(q[:2]) for q in (i['sel'] or {}).get('pts') or F], "flat road", kerb_edge=0, least=60)
    low('flat_low', (-1200, -1700), yaw=0, back=900, h=60)
    e.call(cmd='select', clear=True)

    # 3b: the road with a block beside it is an ordinary selection with the ordinary bars; one piece of the road
    # deleted takes the whole road and its record as one undo step, and undo / redo bring it back and take it again
    def pick(q, shift=False):
        steps_ = [{'move': s(q)}, {'sleep': 120}]
        steps_ += [{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}] if shift else [{'click': 'left'}]
        e.inp(*steps_, {'sleep': 300}, frames=6)
        e.settle(6)
        return info(e), e.call(cmd='brush', op='info').get('selected') or 0, e.ui().get('rects') or {}

    def undo_to(n, key):
        e.inp({'key_down': 'Control'}, {'key': key}, {'key_up': 'Control'}, frames=6)
        t0 = time.time()
        while time.time() - t0 < 20 and steps(e) != n:
            time.sleep(0.2)
        return steps(e)

    s = top((0, 0))
    p = c[len(c) // 3]
    # a lone block on the grass, nothing standing on it
    BLK = (-1200, 800)
    gb = e.call(cmd='heightmap', op='sample', at=[list(BLK)])['z'][0]
    e.call(cmd='brush', op='box', lo=[BLK[0] - 48, BLK[1] - 48, round(gb) - 16], hi=[BLK[0] + 48, BLK[1] + 48, round(gb) + 64], material='CONCRETE/CONCRETEFLOOR001A', detail=False)
    e.call(cmd='select', clear=True)
    e.settle(6)
    i, n_sel, u = pick(p)
    whole = len((i['sel'] or {}).get('ids') or [])
    check(whole > 20 and n_sel == whole, f'a click takes the road ({n_sel} of {whole})')
    i, n_sel, u = pick(BLK, shift=True)
    check(i['sel'] is None and not i['edit'] and not i['labels'] and n_sel == whole + 1, f'road and a block: an ordinary selection, no points to drag ({n_sel} blocks, points {len(i["edit"])})')
    check('bar:cut' in u, f'road and a block: the block bar is there ({sorted(k for k in u if k.startswith("bar:"))})')
    check(not any(k.startswith('road:') for k in u), f'road and a block: no road card for the two ({sorted(k for k in u if k.startswith("road:"))})')
    e.shot('road_mixed')
    # a plain click on the road again: the same first piece, the selection smaller
    i, n_sel, u = pick(p)
    check(i['sel'] is not None and len(i['sel']['pts']) == 5 and n_sel == whole and not any(k.startswith('bar:') for k in u), f'the road clicked again: alone, it edits by its points ({n_sel}, bars {sorted(k for k in u if k.startswith("bar:"))})')
    e.call(cmd='select', clear=True)
    e.settle(4)
    # Shift and a click on one piece, then on the block: the whole road is highlighted and the card says so
    i, n_sel, u = pick(p, shift=True)
    check(n_sel == whole, f'Shift and a click on one piece: the whole road is selected ({n_sel} of {whole})')
    i, n_sel, u = pick(BLK, shift=True)
    bi = e.call(cmd='brush', op='info')
    check(n_sel == whole + 1 and bi.get('whole_title') == 'Дорога целиком + 1 блок', f'then Shift and a click on the block: every piece and the block selected ({n_sel} of {whole} + 1), the card says «{bi.get("whole_title")}»')
    e.shot('road_mixed_whole')
    total = lambda: e.call(cmd='brush', op='info').get('brushes')
    T = total()
    n0 = steps(e)
    e.key('Delete', frames=8)
    t0 = time.time()
    while time.time() - t0 < 20 and steps(e) < n0 + 1:
        time.sleep(0.2)
    u = e.ui().get('rects') or {}
    if any('ask' in k for k in u):
        print('   asked:', sorted(k for k in u if 'ask' in k), e.shot('road_delete_ask'))
    check(steps(e) == n0 + 1, f'Delete: one undo step ({steps(e) - n0})')
    e.settle(4)
    check(total() == T - whole - 1, f'Delete: exactly what was highlighted went ({T - total()} of {whole} + 1 blocks)')
    i, n_sel, u = pick(p)
    check(i['sel'] is None, 'Delete: a click where the road was takes no road')
    e.shot('road_piece_deleted')
    check(undo_to(n0, 'z') == n0, 'undo: one step back')
    i, n_sel, u = pick(p)
    check(i['sel'] is not None and len(i['sel']['pts']) == 5 and n_sel == whole and total() == T, f'undo: the whole road is back with its points and the block ({n_sel} of {whole}, {total()} of {T} blocks)')
    i, n_sel, u = pick(BLK)
    check(n_sel == 1, f'undo: the block is back ({n_sel})')
    e.call(cmd='select', clear=True)
    e.settle(4)
    check(undo_to(n0 + 1, 'y') == n0 + 1, 'redo: one step forward')
    i, n_sel, u = pick(p)
    check(i['sel'] is None and total() == T - whole - 1, f'redo: the road and the block are gone again ({T - total()} blocks gone)')
    check(undo_to(n0, 'z') == n0, 'undo again: the road back for the rest')
    e.call(cmd='select', clear=True)
    e.settle(4)
    # a frame over a stretch of the road takes all of it
    if e.rect('tool:Двигать'):
        e.click('tool:Двигать', frames=4)
    fa, fb = s((-1300, 650)), s((-500, -50))
    e.inp({'move': fa}, {'sleep': 120}, {'press': 'left'}, {'drag': {'to': fb, 'ms': 500}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    e.settle(8)
    bi = e.call(cmd='brush', op='info')
    i = info(e)
    if bi.get('selected') != whole:
        print('   frame', bi.get('selected'), sorted(k for k in (e.ui().get('rects') or {}) if k.startswith('tool:')), e.shot('road_frame'))
    check(bi.get('selected') == whole and i['sel'] is not None, f'a frame over part of the road: the whole road is selected ({bi.get("selected")} of {whole})')
    e.shot('road_framed')
    e.call(cmd='select', clear=True)
    e.settle(4)

    # 4: save, reopen, move a point; again; the rest of the file stays as it was
    save(e)
    text = open(vmf, encoding='utf-8', newline='').read()
    check(text.count('"rh_shape" "road') == 3, f'saved: three road records ({text.count(chr(34) + "rh_shape" + chr(34) + " " + chr(34) + "road")})')
    check(ASPHALT in text and GRAVEL in text, 'saved: the road materials are in the file')
    keep = platform_parts(text)
    check(len(keep) >= 3, f'saved: platform road record, its pieces and its block found ({len(keep)} chunks)')
    moves = []
    line = R
    for n, k in enumerate((2, 3)):
        e.call(cmd='open', path=vmf, force=True)
        e.opened()
        s = top((0, 0))
        e.inp({'move': s(c[len(c) // 3])}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
        e.settle(8)
        i = info(e)
        check(i['sel'] is not None and len(i['sel']['pts']) == 5 and i['sel']['edge'] == 2, f'reopened {n + 1}: the road shows its five points ({i["sel"] and len(i["sel"]["pts"])})')
        u = e.ui().get('rects') or {}
        check(not any(x.startswith('bar:') for x in u), f'reopened {n + 1}: no bar of block tools over the points ({sorted(x for x in u if x.startswith("bar:"))})')
        if not i['sel']:
            break
        for (j, to) in moves:
            q = i['sel']['pts'][j]
            check(abs(q[0] - to[0]) < 40 and abs(q[1] - to[1]) < 40, f'reopened {n + 1}: the earlier move of point {j} is kept ({q[:2]}, wanted {to})')
        pk = i['sel']['pts'][k]
        to = (pk[0], pk[1] - 760) if k == 2 else (pk[0] + 200, pk[1] - 500)
        q = (i.get('pts_px') or [None] * 5)[k] or s(pk)
        n0 = steps(e)
        e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': s(to), 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
        check(wait_steps(e, n0) == 1, f'reopened {n + 1}: a dragged point rebuilds the road as one undo step')
        e.settle(8)
        i = info(e)
        q = i['sel'] and i['sel']['pts'][k]
        check(bool(q) and abs(q[0] - to[0]) < 40 and abs(q[1] - to[1]) < 40, f'reopened {n + 1}: the record keeps the moved point ({q}, wanted {to})')
        if not q:
            break
        moves.append((k, to))
        R2 = [tuple(x[:2]) for x in i['sel']['pts']]
        cm, _ = lies(e, R2, f'moved road {n + 1}', kerb_edge=48)
        was = probe(e, [pk[:2]])[0]
        check(was['top'] is None, f'moved road {n + 1}: gone from where the point was ({was})')
        e.shot(f'road_moved{n + 1}_top')
        low(f'road_moved{n + 1}_low', R2[k], yaw=-90, back=900, h=200)
        a0, a1 = R2[k - 1], R2[k]
        low(f'road_moved{n + 1}_along', a0, yaw=math.degrees(math.atan2(a1[1] - a0[1], a1[0] - a0[0])), back=500, h=200)
        save(e)
        new = open(vmf, encoding='utf-8', newline='').read()
        stable(text, new, keep, f'save {n + 2}', reach=cm + curve(line))
        line = R2
        text = new
    # the last file opened again and written to a copy at once: the writer adds nothing and loses nothing
    e.call(cmd='open', path=vmf, force=True)
    e.opened()
    copy = W + '/road_copy.vmf'
    if os.path.exists(copy):
        os.remove(copy)
    e.call(cmd='save', path=copy)
    t0 = time.time()
    while time.time() - t0 < 60 and not os.path.exists(copy):
        time.sleep(0.3)
    e.settle(6)
    same = os.path.exists(copy) and open(copy, 'rb').read() == open(vmf, 'rb').read()
    if not same and os.path.exists(copy):
        old = set(chunks(text))
        diff = [x for x in chunks(open(copy, encoding='utf-8', newline='').read()) if x not in old]
        print('   copy differs in', len(diff), 'chunks, first:', [x[:160] for x in diff[:3]])
    check(same, 'reopened 3: a copy written at once is byte for byte the saved file')

    # 6, not saved: a long road winding over the hill; its card says what share of the map's brush limit it
    # takes once that is a hundredth or more (the limit as «Лимиты движка» counts it)
    e.call(cmd='select', clear=True)
    road_tool()
    e.click('shape:edge:1', frames=4)
    Z = [(-1800 if k % 2 == 0 else 1800, -1150 + 250 * k) for k in range(11)]
    s = top((0, 240), 5200)
    doc_bricks = lambda: (e.call(cmd='limits').get('doc') or {}).get('brushes')
    b0 = doc_bricks()
    clicks(s, Z)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0, t=60) == 1, 'winding road: one undo step')
    e.settle(10)
    rep = info(e)['report'] or {}
    made = rep.get('made', 0)
    print('   winding road', {k: rep.get(k) for k in ('made', 'stations', 'length', 'ms', 'warn')}, f'{per_100m(rep):.0f} per 100 m')
    b1 = doc_bricks()
    check(b0 is not None and b1 - b0 == made, f'«Лимиты движка» counts the road: blocks in the map {b0} -> {b1}, the road made {made}')
    e.call(cmd='select', clear=True)
    e.settle(4)
    mid = curve(Z)[40]
    e.inp({'move': s(mid)}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(8)
    i = info(e)
    u = e.ui().get('rects') or {}
    # the card warns from a twentieth of the brush limit the limits table holds
    limit = next(x['limit'] for x in e.call(cmd='limits')['limits'] if x['id'] == 'brushes')
    heavy_from = -(-limit // 20)
    heavy = made >= heavy_from
    check(i['sel'] is not None and len(i['sel']['pts']) == 11 and ('road:heavy' in u) == heavy, f'winding road: {made} pieces, the card {"warns" if "road:heavy" in u else "says nothing"} (warns from {heavy_from} of {limit})')
    e.shot('road_heavy')
    # the markings in a bend close up: from above and along the road, at the turn of the sixth point
    cz = curve(Z)
    ka = min(range(len(cz)), key=lambda k: math.dist(cz[k], Z[5]))
    gz = e.call(cmd='heightmap', op='sample', at=[list(cz[ka])])['z'][0] or 0
    e.call(cmd='camera', pos=[cz[ka][0], cz[ka][1], gz + 700], ang=[89.9, 90])
    e.settle(25)
    e.shot('bend_marks_top')
    kb = max(0, ka - 30)
    yaw = math.degrees(math.atan2(cz[ka][1] - cz[kb][1], cz[ka][0] - cz[kb][0]))
    low('bend_marks_along', cz[ka], yaw=yaw, back=math.dist(cz[ka], cz[kb]), h=110)
finally:
    e.stop()

# draft compile of the saved map, the records left out as the editor's build does
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp_road'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/shape_road.vmf'
src = open(vmf, encoding='utf-8', newline='').read()
blocks = re.split(r'(?m)^(?=entity\r?$)', src)
kept = [b for b in blocks if not (b.startswith('entity') and '"rh_shape"' in re.split(r'(?m)^}\r?$', b, maxsplit=1)[0])]
open(out, 'w', encoding='utf-8', newline='').write(''.join(kept))
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '6', '-game', str(H.HAMMER_GAME), out], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
open(cdir + '/vbsp.txt', 'w', encoding='utf-8').write(log)
bad = [ln.strip() for ln in log.splitlines() if re.search(r'LEAK|leaked|Brush \d+: |invalid|Bad |mixed face|MAX_MAP|outside world|Error', ln)]
check(r.returncode == 0 and os.path.exists(out[:-4] + '.bsp'), f'draft compile: vbsp++ exit {r.returncode}, bsp made')
check(not bad, f'draft compile: no leak or bad brush ({bad[:5]})')
if os.path.exists(out[:-4] + '.bsp'):
    b = open(out[:-4] + '.bsp', 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8:16])
    ents = b[ofs:ofs + ln].decode('latin1')
    check('rh_shape' not in ents and 'rh_pts' not in ents, 'draft compile: no editor keys in the map')
    # texdata string data (lump 43): the materials the faces use
    ofs, ln = struct.unpack('<ii', b[8 + 43 * 16:16 + 43 * 16])
    names = b[ofs:ofs + ln].decode('latin1').upper()
    check(ASPHALT in names and GRAVEL in names, f'draft compile: the road is in the bsp ({ASPHALT in names}, {GRAVEL in names})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
