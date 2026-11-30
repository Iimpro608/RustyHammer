"""«Склон» over a stamped hill, the tester's two recipes, through input on a fresh flat map:
  wide:     «Штамп» hill three times (height 100, size 389), «Склон» 832 wide from the lower left to the hilltop;
  moderate: one «Штамп» hill (height 67, size 256), «Склон» 424 wide on a diagonal to the hilltop.
Across its full width the ramp lies on its line, with no step along a square's border; the shared borders hold
one height. Heights from the saved file.
usage: trp.py wide|moderate   env TER_SCALE, TER_EXE"""
import math, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T
import seams as S

RECIPE = sys.argv[1] if len(sys.argv) > 1 else 'wide'
HEIGHT, SIZE, TIMES, WIDTH = {'wide': (100, 389, 3, 832), 'moderate': (67, 256, 1, 424)}[RECIPE]
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'trp_{RECIPE}_{int(scale * 10)}'
HILL = (900.0, 100.0)
START = (200.0, -600.0)


def rects(e):
    return (e.ui() or {}).get('rects', {})


def tt(e):
    return (e.ui() or {}).get('terrain_tool') or {}


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    t0 = time.time()
    while time.time() - t0 < 5:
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


def slide(e, name, key, want, lo, hi):
    """Clicks along the slider's rail until the card reads `want` (the marked rect also holds the number box)."""
    r = rects(e)[name]
    y = mid(r)[1]

    def hit(x):
        e.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, frames=4)
        return tt(e).get(key)
    xa, xb = r[0] + (r[2] - r[0]) * 0.2, r[0] + (r[2] - r[0]) * 0.45
    va, vb = hit(xa), hit(xb)
    for _ in range(6):
        if abs(vb - want) < 0.5 or vb == va:
            break
        x = xb + (want - vb) * (xb - xa) / (vb - va)
        xa, va = xb, vb
        xb, vb = x, hit(x)
    return vb


def ramp_line(a, b, w, x, y):
    """shapes::ramp_at: (height on the ramp's line, how fully it applies)."""
    dx, dy = b[0] - a[0], b[1] - a[1]
    ln = math.hypot(dx, dy)
    ux, uy = dx / ln, dy / ln
    px, py = x - a[0], y - a[1]
    along = px * ux + py * uy
    side = abs(px * uy - py * ux)
    t = min(max(along / ln, 0.0), 1.0)
    return a[2] + (b[2] - a[2]) * t, along, side, ln


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='склон', size='small', ground='grass', time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    tr0 = T.Terrain(vmf)
    z0 = tr0.height(0.0, 0.0) or 0.0
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.inp({'key': '3'}, frames=4)
    click(e, 'tool:Лепить', frames=8)
    click(e, 'terrain:brush:stamp', frames=4)
    click(e, 'terrain:stamp:hill', frames=4)
    e.call(cmd='camera', pos=[600, -200, z0 + 3000], ang=[89.9, 90])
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

    def scr(p):
        return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def steps():
        return e.call(cmd='status').get('undo', 0)

    def click_at(p):
        n0 = steps()
        e.inp({'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 120}, frames=6)
        return n0

    def one_step(n0, what):
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)
        check(steps() == n0 + 1, f'{what}: one undo step')

    # the card: size by the wheel over the map (×1.15 a notch), height on its slider
    e.inp({'move': scr(HILL)}, {'wait': 2}, frames=3)
    notches = round(math.log(SIZE / tt(e)['radius']) / math.log(1.15))
    e.inp({'wheel': notches}, {'wait': 4}, frames=4)
    got_h = slide(e, 'terrain:strength', 'strength', HEIGHT, 1, 100)
    print(f'   stamp card: size {tt(e)["radius"]:.1f}, height {got_h}')
    check(abs(tt(e)['radius'] - SIZE) < 2 and abs(got_h - HEIGHT) < 0.5, f'the stamp card reads size {SIZE}, height {HEIGHT}')
    for k in range(TIMES):
        one_step(click_at(scr(HILL)), f'«Штамп» {k + 1}')
    save(e)
    tr1 = T.Terrain(vmf)
    top = (HILL[0], HILL[1], tr1.height(*HILL))
    start = (START[0], START[1], tr1.height(*START))
    print(f'   hill top {top[2] - z0:.0f} above the field')

    click(e, 'terrain:brush:ramp', frames=4)
    got_w = slide(e, 'terrain:ramp:width', 'ramp_width', WIDTH, 64, 1024)
    check(abs(got_w - WIDTH) < 0.5, f'the ramp card reads width {WIDTH} ({got_w})')
    click_at(scr(START))
    e.settle(4)
    start = tt(e).get('ramp_a')
    # the screen point of the hill's centre on the flat field lands on the hill's near side, seen from above
    e.inp({'move': scr(HILL)}, {'sleep': 150}, {'move': [scr(HILL)[0] + 1, scr(HILL)[1]]}, {'sleep': 150}, frames=6)
    top = tt(e).get('at')
    print(e.shot(f'{tag}_preview'))
    print(f'   ramp from {[round(x) for x in start]} to {[round(x) for x in top]}')
    one_step(click_at([scr(HILL)[0] + 1, scr(HILL)[1]]), '«Склон»')
    save(e)
    tr = T.Terrain(vmf)

    # across the full width, past the ends' shoulders: the ground on the ramp's line
    half = WIDTH / 2
    worst, where, n = 0.0, None, 0
    for x in range(-600, 2000, 16):
        for y in range(-1400, 900, 16):
            want, along, side, ln = ramp_line(start, top, WIDTH, x, y)
            # a triangle's width in from the edges: one that straddles the ramp's crease is not on its line
            if side > half - 96 or along < 96 or along > ln - 96:
                continue
            h = tr.height(float(x), float(y))
            if h is None:
                continue
            n += 1
            if abs(h - want) > worst:
                worst, where = abs(h - want), (x, y, round(h), round(want))
    print(f'   on the ramp: {n} points, worst {worst:.1f} at {where}')
    check(n > 200 and worst < 3.0, f'the ramp lies on its line across its full width ({n} points, worst {worst:.1f} at {where})')
    BOX = (-1200, -1600, 2200, 1200)
    sh = [g for k, g in S.pairs(vmf, BOX).items() if g < S.NEAR]
    check(max(sh, default=0) < 0.01, f'shared borders hold one height ({len(sh)} points, worst {max(sh, default=0):.3f})')
    drawn = e.call(cmd='disp', op='seams', rect=list(BOX))
    check(drawn['max_dz'] < 0.05, f'drawn: one height at each shared point ({drawn["shared"]}, worst {drawn["max_dz"]:.3f})')

    e.call(cmd='camera', pos=[600, -200, z0 + 3000], ang=[89.9, 90])
    e.settle(14)
    e.inp({'move': [v[0] + 6, v[1] + 6]}, frames=3)
    print(e.shot(f'{tag}_top'))
    e.call(cmd='camera', pos=[-500, -1500, top[2] + 200], ang=[25, 50])
    e.settle(14)
    print(e.shot(f'{tag}_side'))

    with open(vmf, 'rb') as f:
        after = f.read()
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    save(e)
    back = T.Terrain(vmf)
    gone = max(abs((back.height(float(x), float(y)) or 0) - (tr1.height(float(x), float(y)) or 0)) for x in range(-600, 2000, 64) for y in range(-1400, 900, 64))
    check(gone < 0.01, f'Ctrl+Z: the hill as before the ramp ({gone:.3f})')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=6)
    save(e)
    with open(vmf, 'rb') as f:
        check(f.read() == after, 'Ctrl+Y: the file as after the ramp')

    e.call(cmd='open', path=vmf, force=True)
    e.wait_loaded()
    e.settle(20)
    again = e.call(cmd='disp', op='seams', rect=list(BOX))
    check(again['max_dz'] < 0.05 and again['shared'] == drawn['shared'], f'reopened: the same seams ({again["shared"]}, {again["max_dz"]:.3f})')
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
