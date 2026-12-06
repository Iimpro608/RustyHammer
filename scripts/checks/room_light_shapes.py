"""Rooms that are not a rectangle, closed and built with the game's vbsp, vvis and vrad, through real input:
- an L of two rooms pulled with «Комната» against each other, one «Крыша» click over both: the two rooms under their
  ceilings and the attic over them without a lamp come out black, luxel by luxel as drawn;
- a room of «Стена» clicked corner by corner with one wall at 45°, its «Пол» and «Потолок» clicked inside: black too.
Neither is a slit for «Проверка карты».

usage: room_light_shapes.py   env RL_SB (sandbox), RL_EXE (editor), RL_SCALE (UI scale), RL_FULL=1 («Полный»), WF_CHECK_PORTS"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
os.environ['WF_NM_SB'] = os.environ.get('RL_SB') or os.environ.get('WF_NM_SB') or os.path.join(os.environ.get('TEMP', '.'), 'room_light_shapes')
import nmlib
import roomlight
from nmlib import Ed, check, finish

scale = float(os.environ.get('RL_SCALE') or 1)
full = os.environ.get('RL_FULL') == '1'
tag = f'rs{int(scale * 100)}{"f" if full else "s"}'
if os.environ.get('RL_EXE'):
    nmlib.install_copy(os.environ['RL_EXE'])
os.makedirs(nmlib.SHOTS, exist_ok=True)
if os.path.exists(nmlib.W + '/settings.json'):
    os.remove(nmlib.W + '/settings.json')
env = {'WF_TOOLSPP': 'none'}
if scale != 1:
    env['WF_SCALE'] = str(scale)
e = Ed(tag, extra_env=env, size='1280x800')
DARK = 2.0
# the L: a long room and one against the west half of its north wall
L_A = ((-448, -320), (64, -64))
L_B = ((-448, -64), (-192, 256))
# corners of the room with a wall at 45°, clockwise seen from above
SLANT = [(320, -320), (320, 192), (512, 192), (704, 0), (704, -320)]


def info():
    return e.call(cmd='house', op='info')


def parts(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def px(*p):
    return e.call(cmd='house', op='screen', pts=[list(q) for q in p])['px']


def has(name, timeout=3):
    try:
        return e.wait_rect(name, timeout)
    except RuntimeError:
        return None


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


def offer_away():
    """The offer to show the map's weather comes a little after loading and lies over the view: «Не надо»."""
    if e.rect('daylight:offer_no'):
        e.click('daylight:offer_no', frames=6)


def undo_len():
    return len(e.call(cmd='history').get('undo') or [])


def room(a, b, Z):
    """A room dragged from corner a to corner b; a press that came too late to start a drag is taken back and the
    drag made again, slower."""
    for slow in (1, 3):
        offer_away()
        n0, u0 = len(parts('wall')), undo_len()
        pa, pb = px((a[0], a[1], Z), (b[0], b[1], Z))
        e.inp({'move': pa}, {'wait': 2 * slow}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14 * slow}}, {'wait': 2 * slow}, {'release': 'left'}, frames=8)
        e.settle(6)
        if len(parts('wall')) >= n0 + 3:
            return True
        print(f'   the drag {a} -> {b} drew no room: again, slower')
        e.key('Escape', frames=6)
        while undo_len() > u0:
            e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    return False


def ctrl_s():
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s.get('busy') and not s.get('unsaved'):
            return
        time.sleep(0.3)


def ready_rows():
    """The rows «Проверка карты» shows, by key."""
    return e.call(cmd='ready', op='scan').get('rows') or []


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


def inside(poly, q):
    c = False
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        if (a[1] > q[1]) != (b[1] > q[1]) and q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]):
            c = not c
    return c


def near_edge(poly, q, d):
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        ab = (b[0] - a[0], b[1] - a[1])
        t = max(0.0, min(1.0, ((q[0] - a[0]) * ab[0] + (q[1] - a[1]) * ab[1]) / max(ab[0] ** 2 + ab[1] ** 2, 1e-9)))
        if (q[0] - a[0] - t * ab[0]) ** 2 + (q[1] - a[1] - t * ab[1]) ** 2 <= d * d:
            return True
    return False


def drawn(out, poly, z0, z1, toward, what, floor_z=None):
    """Brightest drawn luxel of the faces over the plan `poly` (the room's inside, its walls' inner faces on the
    edge) between z0 and z1 that look at one of the points `toward` (one per wing of an L: a slope of one wing
    turns its back on the other's middle), and how many there are. Over `floor_z` (an attic's floor)
    nothing facing up is inside: it is the roof's outer top."""
    xs, ys = [q[0] for q in poly], [q[1] for q in poly]
    lx = roomlight.seen(out, [min(xs) - 1, min(ys) - 1, z0], [max(xs) + 1, max(ys) + 1, z1])
    lx = [(p, b, n) for p, b, n in lx if (inside(poly, p) or near_edge(poly, p, 1.0)) and any(sum((c[k] - p[k]) * n[k] for k in range(3)) > 0 for c in toward)
          and not (floor_z is not None and n[2] > 0.3 and p[2] > floor_z + 1.5)]
    vals = [b for _, b, _ in lx]
    m = max(vals, default=0.0)
    hot = sorted([(b, p, n) for p, b, n in lx if b > DARK], key=lambda h: -h[0])
    print(f'   {what}: {len(vals)} drawn luxels, brightest {m:.2f}, mean {sum(vals) / max(len(vals), 1):.2f}, {len(hot)} over {DARK}')
    for b, p, n in hot[:4]:
        print(f'     {b:.1f} at {[round(v, 1) for v in p]} facing {[round(v, 2) for v in n]}')
    return m, len(vals)


def ceiling_over(c):
    """The ceiling part whose plan holds the point c."""
    return next((s for s in parts('ceiling') if inside(s['poly'], c)), None)


try:
    e.settle(5)
    e.call(cmd='new_map', name='room shapes', size='small', time='day', dir=nmlib.MAPS, force=True)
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
    # «С чего начать» on an empty map lies over the middle of the view, where the rooms are drawn
    if e.rect('starter:close'):
        e.click('starter:close', frames=8)
    check(not e.rect('starter:panel'), '«С чего начать» put away')
    r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
    Z = r['point'][2] if r.get('hit') else 0.0
    # straight down over both houses: a point on the ground is where it shows
    def top_view():
        # high enough that every corner clicked lies in the view, clear of the panels (a larger interface leaves less)
        corners = [(x, y, Z) for x in (-448, 704) for y in (-320, 256)]
        offer_away()
        for h in (2300, 2800, 3400, 4200):
            e.call(cmd='camera', pos=[100, -30, Z + h], ang=[89, 90])
            e.settle(8)
            v = e.rect('view')
            if v and all(v[0] + 40 <= q[0] <= v[2] - 40 and v[1] + 40 <= q[1] <= v[3] - 40 for q in px(*corners)):
                return
        print('   top view: corners still off the view', e.rect('view'), px(*corners))

    # ------------------------------------------------------------------ the L of two rooms, one roof
    top_view()
    check(take('Комната'), '«Комната» is taken')
    check(room(*L_A, Z) and room(*L_B, Z), 'two rooms pulled against each other')
    walls = parts('wall')
    wt = max(w['t'] for w in walls)
    top = min(w['top'] for w in walls)
    base = min(w['base'] for w in walls)
    ca = ceiling_over(((L_A[0][0] + L_A[1][0]) / 2, (L_A[0][1] + L_A[1][1]) / 2))
    cb = ceiling_over(((L_B[0][0] + L_B[1][0]) / 2, (L_B[0][1] + L_B[1][1]) / 2))
    check(ca is not None and cb is not None, f'each room has its ceiling: {len(parts("ceiling"))}')
    e.call(cmd='camera', pos=[-200, -1500, Z + 1100], ang=[40, 90])
    e.settle(8)
    check(take('Крыша'), '«Крыша» is taken')
    if e.rect('build:roof:0'):
        e.click('build:roof:0', frames=6)
    spot = px(((L_A[0][0] + L_A[1][0]) / 2, (L_A[0][1] + L_A[1][1]) / 2, top))[0]
    e.inp({'move': spot}, {'wait': 5}, frames=5)
    print('   roof hint:', info().get('hint'), info().get('error'))
    e.inp({'click': 'left'}, {'wait': 6}, frames=8)
    roofs = parts('roof')
    check(len(roofs) == 1 and len(roofs[0]['poly']) == 6, f'one roof over the L: {[r["poly"] for r in roofs]}')
    print(e.shot('l_roofed'))

    # ------------------------------------------------------------------ the room with a wall at 45°
    top_view()
    check(take('Стена'), '«Стена» is taken')
    pts = px(*[(q[0], q[1], Z) for q in SLANT])
    n0 = len(parts('wall'))
    for q in pts:
        e.inp({'move': q}, {'wait': 3}, {'click': 'left'}, {'wait': 3}, frames=4)
    e.inp({'move': pts[0]}, {'wait': 3}, {'click': 'left'}, {'wait': 4}, frames=8)
    e.settle(8)
    sw = parts('wall')[n0:]
    slanted = [w for w in sw if abs(abs(w['a'][0] - w['b'][0]) - abs(w['a'][1] - w['b'][1])) < 1 and abs(w['a'][0] - w['b'][0]) > 10]
    check(len(sw) == 5 and len(slanted) == 1, f'five walls round, one at 45°: {[(w["a"], w["b"]) for w in sw]}')
    mid = (480, -64)
    for label in ('Пол', 'Потолок'):
        check(take(label), f'«{label}» is taken')
        q = px((mid[0], mid[1], Z))[0]
        e.inp({'move': q}, {'wait': 5}, {'click': 'left'}, {'wait': 6}, frames=8)
        e.settle(6)
    cs = ceiling_over(mid)
    fl = next((f for f in parts('floor') if inside(f['poly'], mid)), None)
    diag = lambda poly: any(abs(abs(b[0] - a[0]) - abs(b[1] - a[1])) < 1 and abs(b[0] - a[0]) > 50 for a, b in zip(poly, poly[1:] + poly[:1]))
    check(cs is not None and fl is not None and diag(cs['poly']) and diag(fl['poly']), f'its floor and its ceiling fill it, along the slanted wall too: {cs and cs["poly"]}')
    print(e.shot('slant_built'))
    e.key('Escape')
    rows = ready_rows()
    check(not any(r['key'] == 'gap' for r in rows), f'no slit in either: {[r["key"] for r in rows]}')

    out = build('the L and the slanted room')
    if out:
        for name, c in (('the L\'s long room', ca), ('the L\'s side room', cb), ('the slanted room', cs)):
            if not c:
                continue
            poly = [tuple(q) for q in c['poly']]
            cx, cy = sum(q[0] for q in poly) / len(poly), sum(q[1] for q in poly) / len(poly)
            m, n = drawn(out, poly, base - 20, c['z'][0] + 0.5, [(cx, cy, (base + c['z'][0]) / 2)], name)
            check(n >= 100 and m <= DARK, f'{name} under its ceiling is black: brightest drawn luxel {m:.2f} of {n}')
        rp = [tuple(q) for q in roofs[0]['poly']] if roofs else []
        if rp and ca:
            # the attic wing by wing, each looked at from its own middle: a slope of one wing turns its back on the
            # other's middle, and the outer face of one wing's wall faces into the other
            m, n = 0.0, 0
            for i, w in enumerate((L_A, L_B)):
                wp = [w[0], (w[1][0], w[0][1]), w[1], (w[0][0], w[1][1])]
                mid = [((w[0][0] + w[1][0]) / 2, (w[0][1] + w[1][1]) / 2, ca['z'][1] + 20)]
                mw, nw = drawn(out, wp, ca['z'][1] - 0.5, top + 600, mid, f'the L\'s attic, wing {i + 1}', floor_z=ca['z'][1])
                m, n = max(m, mw), n + nw
            check(n >= 100 and m <= DARK, f'the L\'s attic without a lamp is black: brightest drawn luxel {m:.2f} of {n}')
finally:
    e.stop()
finish()
