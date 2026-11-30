"""«Проложить тропу» takes the ground squares under the path to power 4, through input on a fresh grass map whose
ground was roughened with «Шум» first:
  - one undo step «Тропа», the card names how many squares went finer, the file has that many at power 4;
  - barrels standing on those squares away from the levelled band keep their height, and so does the ground under
    them (taking a square finer moves nothing);
  - every point where squares meet has one height in the file and as drawn, a finer square's points lie on the
    coarser edge, and the light runs on across the borders;
  - Ctrl+Z gives the squares back at power 3 and the file as it was;
  - save → reopen keeps the squares and their seams; a draft build exits 0;
  - top shots before and after.
usage: tp4.py   env TER_SCALE, TER_EXE"""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
import seams as S

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tp4_{int(scale * 10)}'
WIDTH = 160.0
# past this the path's levelling eases out: weights() in trail.rs
REACH = WIDTH / 2 + max(WIDTH / 2, 64.0)
MAX_DEG = 1.0
PTS = [(-600.0, -200.0), (0.0, 60.0), (600.0, 180.0)]
BOX = (-1100.0, -700.0, 1100.0, 700.0)


def rects(e):
    return (e.ui() or {}).get('rects', {})


def tt(e):
    return (e.ui() or {}).get('terrain_tool') or {}


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6, wait=5):
    t0 = time.time()
    while time.time() - t0 < wait:
        r = rects(e).get(name)
        if r:
            e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
            return True
        e.settle(4)
    check(False, f'«{name}» on screen')
    return False


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def powers(path):
    """{(x0, y0): power} of every ground square in the file."""
    text = open(path, encoding='utf-8').read()
    out = {}
    for m in re.finditer(r'\n(\t+)side\n\1\{\n(.*?)\n\1\}\n', text, re.S):
        s = m.group(2)
        if 'dispinfo' in s:
            p = T.Patch(s)
            out[(p.x0, p.y0)] = int(re.search(r'"power" "(\d+)"', s).group(1))
    return out


def seg_dist(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    t = max(0.0, min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)))
    return math.hypot(a[0] + dx * t - p[0], a[1] + dy * t - p[1])


def path_dist(x, y):
    return min(seg_dist((x, y), PTS[i], PTS[i + 1]) for i in range(len(PTS) - 1))


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='тропа4', size='small', ground='grass', time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    z0 = T.Terrain(vmf).height(0.0, 0.0) or 0.0
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def tool(code):
        if e.ui().get('tool') != 'Terrain':
            e.inp({'key': '3'}, frames=4)
            click(e, 'tool:Лепить', frames=8)
        click(e, f'terrain:brush:{code}', frames=4)

    def top():
        e.call(cmd='camera', pos=[0, 0, z0 + 2200], ang=[89.9, 90])
        e.settle(12)

        def at(sx, sy):
            for _ in range(5):
                e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
                p = tt(e).get('at')
                if p is not None:
                    return p
                e.settle(4)
            raise RuntimeError('no ground under the cursor')
        a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
        m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
        det = m[0][0] * m[1][1] - m[0][1] * m[1][0]
        return lambda p: [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                          cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def shot(name):
        e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
        e.settle(12)
        p = e.shot(name)
        print('  ', p)
        return p

    def steps():
        return e.call(cmd='status').get('undo', 0)

    # setup: rough ground, so a square taken finer in the wrong way would show in heights
    tool('noise')
    scr = top()
    for y in (-420.0, -140.0, 140.0, 420.0):
        a, b = scr((-950.0, y)), scr((950.0, y))
        e.inp({'move': a}, {'sleep': 120}, {'press': 'left'},
              *[x for k in range(1, 25) for x in ({'move': [a[0] + (b[0] - a[0]) * k / 24, a[1] + (b[1] - a[1]) * k / 24]}, {'sleep': 90})],
              {'release': 'left'}, {'sleep': 200}, frames=4)
    e.settle(6)
    save(e)
    tr0 = T.Terrain(vmf)
    pw0 = powers(vmf)
    pairs0 = S.pairs(vmf, BOX)
    # setup: barrels beside the path, outside the band it levels, on the squares it will cross
    spots = []
    for i in range(len(PTS) - 1):
        (ax, ay), (bx, by) = PTS[i], PTS[i + 1]
        ln = math.hypot(bx - ax, by - ay)
        nx, ny = -(by - ay) / ln, (bx - ax) / ln
        for t in (0.25, 0.75):
            for s in (1, -1):
                x, y = ax + (bx - ax) * t + nx * (REACH + 70) * s, ay + (by - ay) * t + ny * (REACH + 70) * s
                spots.append((x, y))
    barrels = {}
    for x, y in spots:
        h = tr0.height(x, y)
        r = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[x, y, (h or z0) + 40], ground=True)
        barrels[r['id']] = (x, y)
    e.settle(6)

    def zs():
        ents = {q['id']: q for q in e.call(cmd='list', expr='class=prop_static', limit=20000)['entities']}
        ents.update({q['id']: q for q in e.call(cmd='list', expr='class=prop_physics', limit=20000)['entities']})
        return {i: ents[i]['origin'][2] for i in barrels if i in ents}
    bz0 = zs()
    check(len(bz0) == len(barrels), f'barrels placed: {len(bz0)} of {len(barrels)}')
    save(e)
    before_text = open(vmf, encoding='utf-8').read()

    tool('path')
    scr = top()
    shot0 = shot('top_before')
    n0 = steps()
    for p in PTS:
        e.inp({'move': scr(p)}, {'sleep': 150}, {'click': 'left'}, {'sleep': 120}, frames=6)
    click(e, 'path:apply', frames=8)
    t0 = time.time()
    while time.time() - t0 < 8 and steps() == n0:
        e.settle(3)
    hist = e.call(cmd='history').get('undo') or []
    check(steps() == n0 + 1 and hist and hist[-1].get('label') == 'Тропа', f'one undo step «Тропа» ({steps() - n0})')
    rep = e.call(cmd='disp', op='path') or {}
    note = rep.get('note') or tt(e).get('note') or ''
    refined = rep.get('refined') or 0
    print(f'   moved {rep.get("moved")}, painted {rep.get("painted")}, finer {refined}; card: {note!r}')
    check(refined > 0 and f'точнее: {refined} ' in note, f'the card names the squares made finer ({refined}, {note!r})')
    shot1 = shot('top_after')

    save(e)
    pw1 = powers(vmf)
    went = sorted(k for k in pw1 if pw1[k] == 4 and pw0.get(k) == 3)
    check(len(went) == refined, f'the file has {len(went)} squares gone from power 3 to 4, the card {refined}')
    tr1 = T.Terrain(vmf)
    sq = {(p.x0, p.y0): (p.x1, p.y1) for p in tr1.patches}
    far = [k for k in went if path_dist((k[0] + sq[k][0]) / 2, (k[1] + sq[k][1]) / 2) > math.hypot(sq[k][0] - k[0], sq[k][1] - k[1]) / 2 + WIDTH / 2 + 64]
    check(not far, f'only squares the path crosses went finer ({far})')
    bz1 = zs()
    on = [i for i, (x, y) in barrels.items() if any(k[0] <= x <= sq[k][0] and k[1] <= y <= sq[k][1] for k in went)]
    dz = max((abs(bz1[i] - bz0[i]) for i in on), default=0.0)
    dg = max((abs((tr1.height(*barrels[i]) or 0) - (tr0.height(*barrels[i]) or 0)) for i in on), default=0.0)
    check(len(on) >= 4 and dz < 0.01 and dg < 0.01, f'barrels on the finer squares, beside the levelled band, stay put ({len(on)} of them: barrel {dz:.4f}, ground {dg:.4f})')

    gaps = S.pairs(vmf, BOX)
    w = max((g for k, g in gaps.items() if k[0] == 'weld' and g < S.NEAR), default=0.0)
    tj = [g for k, g in gaps.items() if k[0] == 'tjoint' and g < S.NEAR]
    check(w < 0.01 and tj and max(tj) < 0.01, f'file: shared points one height ({w:.4f}), finer points on the coarser edge ({len(tj)}, worst {max(tj, default=0):.4f})')
    drawn = e.call(cmd='disp', op='seams', rect=list(BOX))
    check((drawn.get('tjoins') or 0) > 0 and drawn['max_dz'] < 0.05 and drawn['max_deg'] < MAX_DEG,
          f'drawn: one height and one normal across every border ({drawn["shared"]} shared, {drawn.get("tjoins")} finer against coarser, {drawn["max_dz"]:.3f}, {drawn["max_deg"]:.2f}°, {drawn.get("worst")})')
    e.call(cmd='camera', pos=[-300, -900, z0 + 380], ang=[22, 70])
    e.call(cmd='layers', hide=['trees', 'plants'])
    shot('side_after')
    e.call(cmd='layers', show=['trees', 'plants'])

    # Ctrl+Z: back to power 3, the file as it was
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    e.settle(6)
    save(e)
    check(powers(vmf) == pw0 and open(vmf, encoding='utf-8').read() == before_text, 'Ctrl+Z: every square back at its power, the file byte for byte as before the path')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=8)
    e.settle(6)
    save(e)
    check(powers(vmf) == pw1, 'Ctrl+Y: the finer squares again')

    # save → reopen
    e.call(cmd='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(20)
    again = e.call(cmd='disp', op='seams', rect=list(BOX))
    check(again.get('tjoins') == drawn.get('tjoins') and again['max_dz'] < 0.05 and again['max_deg'] < MAX_DEG,
          f'reopened: the same seams ({again.get("tjoins")} finer against coarser, {again["max_dz"]:.3f}, {again["max_deg"]:.2f}°)')

    # a draft build
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'the draft build exits 0: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
    if rects(e).get('job:close'):
        click(e, 'job:close', frames=8)
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
