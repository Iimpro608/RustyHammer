"""A closed room under a roof, then with a stairwell by its wall up into the attic, built with the game's vbsp, vvis
and vrad, through real input: a room pulled with «Комната», a roof put on it with «Крыша», a stair pulled with
«Лестница» along a wall inside it so its stairwell through the ceiling reaches the wall. A roof keeps the sky off
by itself (the build adds no light covers under it), and a stairwell by a wall gets none on that wall: both builds
must still leave every face of the room under the ceiling black, the stair's too. The attic's light and that of the\nstairwell's sides (inside the ceiling, facing the attic) are printed.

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
    out = build('the room under its roof')
    if out:
        m, n = light_in(out, box, over, 'room')
        check(n >= 5 and m <= DARK, f'under a roof the room is black inside: brightest luxel {m:.2f} on {n} faces')
        ma, na = light_in(out, attic, None, 'attic')
        print(f'   attic: brightest {ma:.2f} on {na} faces')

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
        mr, nr = light_in(out, ([sa[0] - 80, inner - 4, cz[0] - 1], [sb[0] + 80, inner + 60, cz[1] + 1]), None, 'stairwell sides')
        print(f'   the stairwell\'s sides: brightest {mr:.2f} on {nr} faces')
        ma, na = light_in(out, attic, None, 'attic')
        print(f'   attic: brightest {ma:.2f} on {na} faces')
    e.call(cmd='camera', pos=cam_at, ang=[24, -90])
    e.settle(10)
    print(e.shot('stair_built'))
finally:
    e.stop()
finish()
