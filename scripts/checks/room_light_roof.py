"""A closed room under a roof, then with a stairwell by its wall up into the attic, then with the gables taken off,
built with the game's vbsp, vvis and vrad, through real input: a room pulled with «Комната», a roof put on it with
«Крыша», a stair pulled with «Лестница» along a wall inside it so its stairwell through the ceiling reaches the wall,
the roof picked in «Править» and «Фронтоны» switched off. Closed, the room under the ceiling, the attic without a
lamp and the stairwell's sides must come out black, luxel by luxel as they are drawn (the row past a face's edge
counts); with the ends open the attic must take the daylight in. The fast «Как в игре» view from inside the attic
says the same: dark closed; open, daylight at its ends (it has no sky light under a roof, so the open attic's own\nfaces stay darker there than in the build).

usage: room_light_roof.py   env RL_SB (sandbox), RL_EXE (editor), RL_SCALE (UI scale), RL_FULL=1 («Полный»), WF_CHECK_PORTS"""
import json, os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
os.environ['WF_NM_SB'] = os.environ.get('RL_SB') or os.environ.get('WF_NM_SB') or os.path.join(os.environ.get('TEMP', '.'), 'room_light_roof')
import nmlib
import roomlight
from nmlib import Ed, check, finish

scale = float(os.environ.get('RL_SCALE') or 1)
full = os.environ.get('RL_FULL') == '1'
tag = f'rr{int(scale * 100)}{"f" if full else "s"}'
if os.environ.get('RL_EXE'):
    nmlib.install_copy(os.environ['RL_EXE'])
os.makedirs(nmlib.SHOTS, exist_ok=True)
if os.path.exists(nmlib.W + '/settings.json'):
    os.remove(nmlib.W + '/settings.json')
env = {'WF_TOOLSPP': 'none'}
if scale != 1:
    env['WF_SCALE'] = str(scale)
e = Ed(tag, extra_env=env, size='1280x800')
# light a build may let through: luxel brightness on 0..255
DARK = 2.0


def info():
    return e.call(cmd='house', op='info')


def has(name, timeout=3):
    try:
        return e.wait_rect(name, timeout)
    except RuntimeError:
        return None


def parts(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def px(*p):
    return e.call(cmd='house', op='screen', pts=[list(q) for q in p])['px']


def take(label):
    """A tool of «Строить» by clicks, wherever its column folded it."""
    e.key('Escape')
    for name in (f'tool:{label}', f'seg:{label}'):
        if e.rect(name):
            e.click(name, frames=6)
            return True
    e.click('group:build', frames=6)
    if not e.rect(f'tool:{label}') and e.rect('group:more:build'):
        e.click('group:more:build', frames=6)
    for name in (f'tool:{label}', f'seg:{label}'):
        if e.rect(name):
            e.click(name, frames=6)
            return True
    return False


def ctrl_s():
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s.get('busy') and not s.get('unsaved'):
            return
        time.sleep(0.3)


def build(what):
    """Saves and builds by clicks, the game's compilers; the BSP path."""
    ctrl_s()
    e.key('Escape')
    e.key('Escape')
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 1500:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    out = (job.get('finished') or {}).get('out') or ''
    check(job.get('exit') == 0 and os.path.exists(out), f'{what}: the build went through ({job.get("exit")}, {job.get("error")})')
    e.key('Escape')
    return out if os.path.exists(out) else None


def light_in(out, box, skip_above=None, what=''):
    s = roomlight.summary(out, *box, skip_above=skip_above)
    rows = roomlight.faces_in(out, *box, skip_above=skip_above).get('ldr') or []
    print(f'   {what}: {len(rows)} faces', json.dumps(s))
    for f in sorted(rows, key=lambda f: -f['max'])[:4]:
        lo = [round(min(p[k] for p in f['verts']), 1) for k in range(3)]
        hi = [round(max(p[k] for p in f['verts']), 1) for k in range(3)]
        print(f'     face {lo} .. {hi}: max {f["max"]:.1f} mean {f["mean"]:.1f}')
    lx = roomlight.shown(out, box[0], [box[1][0], box[1][1], box[1][2] + 1], flat_below=skip_above)
    return max([(v or {}).get('max', 0.0) for v in s.values()] + [lx['max']]), len(rows)


def drawn_in(out, box, toward, what):
    """Brightest and mean drawn luxel of the faces in `box` that look at the point `toward` (the attic's inside, not
    the roof's outer top over it: nothing over the box's floor that faces up), and how many there are."""
    lx = [(p, b, n) for p, b, n in roomlight.seen(out, *box) if sum((toward[k] - p[k]) * n[k] for k in range(3)) > 0
          and not (n[2] > 0.3 and p[2] > box[0][2] + 2.5)]
    vals = [b for _, b, _ in lx]
    m, mean = max(vals, default=0.0), sum(vals) / max(len(vals), 1)
    hot = sorted([(b, p, n) for p, b, n in lx if b > DARK], key=lambda h: -h[0])
    print(f'   {what}: {len(vals)} drawn luxels, brightest {m:.2f}, mean {mean:.2f}, {len(hot)} over {DARK}')
    for b, p, n in hot[:4]:
        print(f'     {b:.1f} at {[round(v, 1) for v in p]} facing {[round(v, 2) for v in n]}')
    return m, mean, len(vals)


def lum_at(img, p, r=3):
    x, y = int(p[0]), int(p[1])
    vals = []
    for dx in range(-r, r + 1):
        for dy in range(-r, r + 1):
            q = img.getpixel((min(max(x + dx, 0), img.width - 1), min(max(y + dy, 0), img.height - 1)))
            vals.append(0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2])
    return sum(vals) / len(vals)


def attic_view(name):
    """A frame of the fast «Как в игре» view from inside the attic, along its ridge; the light of its floor, gables and
    slopes at a few spots (0..255)."""
    from PIL import Image
    e.key('Escape')
    e.call(cmd='camera', pos=[lo[0] + 30, (lo[1] + hi[1]) / 2, cz[1] + 40], ang=[12, 0])
    e.settle(30)
    time.sleep(2)
    e.settle(10)
    shot = e.shot(name)
    img = Image.open(shot).convert('RGB')
    cy = (lo[1] + hi[1]) / 2
    spots = [(hi[0] - 0.5, cy, cz[1] + 30), (hi[0] - 0.5, cy - 60, cz[1] + 20), (hi[0] - 0.5, cy + 60, cz[1] + 20),
             ((lo[0] + hi[0]) / 2, cy, cz[1] + 0.5), ((lo[0] + hi[0]) / 2 + 80, lo[1] + 30, cz[1] + 0.5), ((lo[0] + hi[0]) / 2 + 80, hi[1] - 30, cz[1] + 0.5)]
    pts = [[c * scale for c in q] for q in px(*spots)]
    vals = [lum_at(img, q) for q in pts if 0 <= q[0] < img.width and 0 <= q[1] < img.height]
    print(f'   {shot}: fast view in the attic, gable {[round(v, 1) for v in vals[:3]]}, floor {[round(v, 1) for v in vals[3:]]}')
    # the gable spots, where the daylight came in; the floor far off stays dim in both (no bounce in this view)
    return (max(vals[:3]), vals) if len(vals) == 6 else (None, vals)


try:
    e.settle(5)
    e.call(cmd='new_map', name='room roof', size='small', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    if full:
        e.call(cmd='settings', set={'simple': False})
    e.settle(10)
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    Z = r['point'][2] if r.get('hit') else 0.0
    home = lambda: (e.call(cmd='camera', pos=[-130, -1100, Z + 1000], ang=[50, 90]), e.settle(6))
    home()

    # ------------------------------------------------------------------ the room
    check(take('Комната'), '«Комната» is taken')
    a, b = px((-384, -192, Z), (128, 192, Z))
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=10)
    e.settle(6)
    walls, ceil = parts('wall'), parts('ceiling')
    check(len(walls) == 4 and len(ceil) == 1, f'a room: {len(walls)} walls, {len(ceil)} ceiling')
    top = min(w['top'] for w in walls)
    base = min(w['base'] for w in walls)
    xs = [q[0] for q in ceil[0]['poly']]
    ys = [q[1] for q in ceil[0]['poly']]
    lo, hi = [min(xs), min(ys)], [max(xs), max(ys)]
    cz = ceil[0]['z']
    print('   inner', lo, hi, 'base', base, 'top', top, 'ceiling z', cz)
    box = ([lo[0], lo[1], base - 20], [hi[0], hi[1], top + 1])
    # the ceiling's top is the attic's floor: not part of the room
    over = cz[1] - 0.5
    # inside the walls' line: the gables' outer faces are out in the sun
    attic = ([lo[0], lo[1], cz[1] - 1], [hi[0], hi[1], top + 600])

    # ------------------------------------------------------------------ a roof on it
    home()
    check(take('Крыша'), '«Крыша» is taken')
    if e.rect('build:roof:0'):
        e.click('build:roof:0', frames=6)
    spot = px(((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, top))[0]
    e.inp({'move': spot}, {'wait': 5}, frames=5)
    print('   roof hint:', info().get('hint'), info().get('error'))
    e.inp({'click': 'left'}, {'wait': 6}, frames=8)
    roofs = parts('roof')
    check(len(roofs) == 1, f'a roof over the room: {len(roofs)}')
    if roofs:
        print('   roof', {k: roofs[0].get(k) for k in ('z', 'poly', 'zb')})
    e.call(cmd='camera', pos=[-130, -900, Z + 500], ang=[20, 90])
    e.settle(10)
    print(e.shot('roofed'))
    # inside the attic, low over its floor: the faces looking at it are the attic's, the roof's outer top is not
    toward = ((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, cz[1] + 30)
    # the game's light in the view: the map has weather of its own and offers it
    if has('daylight:offer_yes'):
        e.click('daylight:offer_yes', frames=10)
    fv_shut = attic_view('attic_fast_closed')
    out = build('the room under its roof')
    if out:
        m, n = light_in(out, box, over, 'room')
        check(n >= 5 and m <= DARK, f'under a roof the room is black inside: brightest luxel {m:.2f} on {n} faces')
        ma, _, na = drawn_in(out, attic, toward, 'attic')
        check(na >= 100 and ma <= DARK, f'the closed attic without a lamp is black: brightest drawn luxel {ma:.2f} of {na}')

    # ------------------------------------------------------------------ a stair by the south wall, up through the ceiling
    check(take('Лестница'), '«Лестница» is taken')
    south = min(w['a'][1] for w in walls if abs(w['a'][1] - w['b'][1]) < 1)
    inner = lo[1]
    # the stairwell is the stair's width and a little more: its middle that far off the wall puts its edge on the wall
    y = inner + 26
    sa, sb = (lo[0] + 80, y), (lo[0] + 300, y)
    # the camera slid along the room until the stair's line sits in the middle of the view, whatever the panels leave
    cx = (sa[0] + sb[0]) / 2
    for _ in range(3):
        e.call(cmd='camera', pos=[cx, hi[1] - 30, cz[0] - 12], ang=[24, -90])
        e.settle(8)
        pa, pb = px((sa[0], sa[1], base), (sb[0], sb[1], base))
        v = e.rect('view')
        off = (pa[0] + pb[0]) / 2 - (v[0] + v[2]) / 2
        if abs(off) < 10:
            break
        # looking along -y, a larger x is further left on screen
        cx -= off * (sb[0] - sa[0]) / max(abs(pa[0] - pb[0]), 1.0)
    cam_at = [cx, hi[1] - 30, cz[0] - 12]
    check(all(v[0] + 10 < q[0] < v[2] - 10 and v[1] + 10 < q[1] < v[3] - 10 for q in (pa, pb)), f'the stair\'s two ends are in the view: {pa} {pb} in {v}')
    print('   stair drag', pa, pb, 'view', e.rect('view'))
    print(e.shot('stair_before'))
    for slow in (1, 3):
        e.inp({'move': pa}, {'wait': 3 * slow}, {'press': 'left'}, {'drag': {'to': [(pa[0] + pb[0]) / 2, (pa[1] + pb[1]) / 2], 'frames': 8 * slow}}, {'wait': 2}, frames=3)
        print('   mid-drag:', json.dumps({k: info().get(k) for k in ('drawing', 'hint', 'error', 'readout')}, ensure_ascii=False)[:400])
        e.inp({'drag': {'to': pb, 'frames': 8 * slow}}, {'wait': 3}, {'release': 'left'}, {'wait': 6}, frames=10)
        e.settle(8)
        if parts('stair'):
            break
        print('   no stair from that drag: again, slower', info().get('error'))
        e.key('Escape')
        take('Лестница')
    st = parts('stair')
    holes = (parts('ceiling') or [{}])[0].get('holes') or []
    print('   stair', st and {k: st[0].get(k) for k in ('a', 'b', 'z', 'w')}, 'holes', holes)
    check(len(st) == 1 and st[0]['z'][2] > cz[0], f'a stair up past the ceiling: {st and st[0].get("z")}')
    if st:
        side = min(st[0]['a'][1], st[0]['b'][1]) - st[0]['w'] / 2
        check(abs(side - inner) < 1.0 and abs(st[0]['a'][1] - st[0]['b'][1]) < 0.5,
              f'pulled along the wall it stands against its inner face, not in the wall: side at y {side}, face {inner}')
    by_wall = [h for h in holes if min(q[1] for q in h) <= inner + 4.0]
    check(len(by_wall) == 1, f'its stairwell through the ceiling reaches the wall (inner face y {inner}): {holes}')
    print(e.shot('stair_after'))
    out = build('the room with a stairwell by the wall')
    if out:
        # the stairwell's own sides inside the ceiling's thickness face the attic: measured apart
        # luxel by luxel under the ceiling's underside: the walls, the floor, the stair
        under = (box[0], [box[1][0], box[1][1], cz[0] - 3])
        m, n = light_in(out, under, None, 'room under the ceiling')
        check(n >= 5 and m <= DARK, f'with a stairwell by the wall up into the attic the room under the ceiling is black: brightest {m:.2f} on {n} faces')
        well = ([sa[0] - 80, inner - 4, cz[0] - 1], [sb[0] + 80, inner + 60, cz[1] + 1])
        # the sides look into the stairwell: at its middle, halfway through the ceiling
        mr, _, nr = drawn_in(out, well, ((sa[0] + sb[0]) / 2, inner + 26, (cz[0] + cz[1]) / 2), 'stairwell sides')
        check(nr >= 4 and mr <= DARK, f'the stairwell\'s sides are black: brightest drawn luxel {mr:.2f} of {nr}')
        ma, _, na = drawn_in(out, attic, toward, 'attic')
        check(na >= 100 and ma <= DARK, f'with the stairwell the attic is still black: brightest drawn luxel {ma:.2f} of {na}')
    e.call(cmd='camera', pos=cam_at, ang=[24, -90])
    e.settle(10)
    print(e.shot('stair_built'))

    # ------------------------------------------------------------------ the gables off: the attic open at both ends
    # «Править» sits in the row of the building tools
    take('Крыша')
    check(e.rect('seg:Править') is not None and e.click('seg:Править', frames=6) is not False, '«Править» is taken')
    e.call(cmd='camera', pos=[-130, -900, Z + 500], ang=[20, 90])
    e.settle(8)
    hit = e.call(cmd='raycast', **{'from': [(lo[0] + hi[0]) / 2, lo[1] + 40, top + 2000]}, dir=[0, 0, -1])
    rp = px(tuple(hit['point']) if hit.get('hit') else ((lo[0] + hi[0]) / 2, lo[1] + 40, top + 50))[0]
    e.inp({'move': rp}, {'wait': 4}, {'click': 'left'}, {'wait': 6}, frames=10)
    e.settle(6)
    check(has('build:gables', 6) is not None, 'the roof picked by a click shows its card with «Фронтоны»')
    # the switch sits low on the part's card: the card scrolled by the wheel until it is in the window
    bottom = e.rect('view')[3]
    for _ in range(20):
        sw = e.rect('build:gables')
        if sw and sw[3] <= bottom - 4:
            break
        e.inp({'move': [(sw[0] + sw[2]) / 2 if sw else bottom, bottom - 120]}, {'wait': 2}, {'wheel': -2}, frames=4)
    # the wheel scrolls smoothly: clicked where it comes to rest
    e.settle(12)
    sw = e.wait_rect('build:gables')
    u0 = len(e.call(cmd='history').get('undo') or [])
    print('   switch at', sw, 'view bottom', bottom)
    e.click_at((sw[0] + sw[2]) / 2, (sw[1] + sw[3]) / 2, frames=10)
    e.settle(10)
    check(len(e.call(cmd='history').get('undo') or []) == u0 + 1, 'switching the gables off is one undo step')
    r = parts('roof')
    check(r and not r[0].get('fill'), f'«Фронтоны» off: the ends are open: {r and r[0].get("fill")}')
    print(e.shot('gables_off'))
    fv_open = attic_view('attic_fast_open')
    check(fv_shut[0] is not None and fv_open[0] is not None and fv_shut[0] < 10 and fv_open[0] > 100,
          f'the fast view says it too: the closed attic dark at its gable end, open there it shows daylight ({fv_shut[0]} -> {fv_open[0]})')
    out = build('the attic with its ends open')
    if out:
        ma, mean, na = drawn_in(out, attic, toward, 'open attic')
        check(na >= 100 and ma > 40 and mean > 4, f'open at the ends the attic takes the daylight in: brightest {ma:.1f}, mean {mean:.1f}')
finally:
    e.stop()
finish()
