"""«Строить» puts everything on the ground, through real input with the camera at eye level over the ground.

A: the beginner's way in. A room and «Этаж выше» on another map first, then «Новая карта»: no height from
that map comes along. Over the sky the tool says «наведите на землю» and a drag there builds nothing.
Room, a second room on the first one's corner, wall, fence with a gate, floor, tower, arch, stair, wedge,
roof, «Дом целиком» and «Копия дома» on flat ground; an upper wall on the room's wall tops with «Этаж выше»,
and a wall away from the house with that level still on, which goes to the ground.
B: the same kinds on raised, lowered and sloped ground (displacement cells rewritten by relief.py).

Every part is checked against the ground under it: under its bottom along its whole footprint there is
ground or the top of another part within 1 unit (relief.py knows the ground exactly; the editor's own
«gap» probe agrees where the build has it). Rooms and towers also keep their floor out of the slope.
usage: h9_ground.py [scale] [exe]"""
import os, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import relief

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h9_' + scale.replace('.', '')
MAPS = f'{W}/newmaps_{tag}'
shutil.rmtree(MAPS, ignore_errors=True)
os.makedirs(MAPS, exist_ok=True)
FIRST = f'{W}/maps/{tag}_first.vmf'
shutil.copy2(TESTMAP, FIRST)
install_copy(sys.argv[2]) if len(sys.argv) > 2 else install_copy()
CELLS = {}
EYE = 64.0


def G(x, y):
    return relief.ground(CELLS, x, y)


def start(name, args):
    return Ed(name, {'WF_SCALE': scale, 'WF_MAPS_DIR': MAPS}, args=args)


ed = start(tag, (FIRST,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def parts():
    return info()['parts']


def of(kind, ps=None):
    return [p for p in (ps or parts()) if p['kind'] == kind]


def g3(x, y, dz=0.0):
    return (x, y, G(x, y) + dz)


def seen(q):
    v = ed.ui()['view_rect']
    return q is not None and v[0] + 4 <= q[0] <= v[2] - 4 and v[1] + 4 <= q[1] <= v[3] - 4


def drag(a, b, frames=14):
    pa, pb = px(g3(*a), g3(*b))
    check(seen(pa) and seen(pb), f'drag {a} → {b} on screen')
    if not (seen(pa) and seen(pb)):
        return
    ed.inp({'move': pa}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=10)


def click3(p, frames=10):
    q = px(p)[0]
    check(seen(q), f'click {p} on screen')
    if seen(q):
        ed.inp({'move': q}, {'wait': 5}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def eye(x, y, back=520.0, pitch=5.0):
    """The camera at eye level over the ground, `back` units south of (x, y), looking north."""
    ed.call(cmd='camera', pos=[x, y - back, max(G(x, y - back), G(x, y)) + EYE], ang=[pitch, 90])
    ed.settle(8)


def tool(name):
    if ed.rect('seg:' + name) is None:
        ed.click('group:build') if ed.rect('tool:Стена') is None else None
        ed.click('tool:Стена')
    ed.click('seg:' + name)


def along(a, b, step=16.0):
    l = ((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2) ** 0.5
    n = max(1, int(l // step))
    return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]


def inside(poly, inset=4.0):
    xs, ys = [p[0] for p in poly], [p[1] for p in poly]
    x0, x1, y0, y1 = min(xs) + inset, max(xs) - inset, min(ys) + inset, max(ys) - inset
    k = 4
    return [(x0 + (x1 - x0) * i / k, y0 + (y1 - y0) * j / k) for i in range(k + 1) for j in range(k + 1)]


def seg_d(p, a, b):
    ax, ay = b[0] - a[0], b[1] - a[1]
    l2 = ax * ax + ay * ay or 1e-9
    t = max(0.0, min(1.0, ((p[0] - a[0]) * ax + (p[1] - a[1]) * ay) / l2))
    return ((p[0] - a[0] - ax * t) ** 2 + (p[1] - a[1] - ay * t) ** 2) ** 0.5


def in_poly(poly, p):
    xs, ys = [q[0] for q in poly], [q[1] for q in poly]
    return min(xs) - 0.5 <= p[0] <= max(xs) + 0.5 and min(ys) - 0.5 <= p[1] <= max(ys) + 0.5


def bottoms(p):
    """(sample points, z) of a part's underside, or None for parts held from the side (ceilings, roofs)."""
    k = p['kind']
    if k == 'wall':
        return along(p['a'], p['b']), p['bottom']
    if k in ('fence', 'stair', 'ramp'):
        return along(p['a'], p['b']), p['z'][0]
    if k in ('floor', 'found'):
        return inside(p['poly']), p['z'][0]
    return None


def tops_at(ps, me, q):
    """Tops of the other parts under plan point q."""
    out = []
    for o in ps:
        if o['ent'] == me['ent']:
            continue
        if o['kind'] == 'wall' and seg_d(q, o['a'], o['b']) <= o['t'] / 2 + 0.5:
            out.append(o['top'])
        elif o['kind'] in ('floor', 'found') and in_poly(o['poly'], q):
            out.append(o['z'][1])
    return out


def on_ground(label, ps, gap_op=True):
    """Every part's underside rests on the ground or on another part, never in the air."""
    every = parts()
    worst = []
    for p in ps:
        b = bottoms(p)
        if b is None:
            continue
        pts, z = b
        gaps = []
        for q in pts:
            # dug into the ground counts as standing; another part's top only where the bottom meets it
            gaps.append(min([z - G(*q)] + [z - s for s in tops_at(every, p, q) if s <= z + 1.0]))
        g = max(gaps)
        if gap_op:
            ok, r = ed.try_call(cmd='house', op='gap', ent=p['ent'], pts=[[q[0], q[1], z] for q in pts])
            if ok:
                eg = max((x if x is not None else 1e9) for x in r['gap'])
                if abs(eg - g) > 1.0 and not (eg <= 1.0 and g <= 1.0):
                    worst.append(f"{p['kind']} {p.get('a') or p['poly'][0]}: editor gap {eg:.1f}, ours {g:.1f}")
        if g > 1.0:
            hi = max(z - G(*q) for q in pts)
            worst.append(f"{p['kind']} {p.get('a') or p['poly'][0]} bottom {z:.0f}: {g:.0f} of air under it, {hi:.0f} over the ground")
    check(not worst, f'{label}: {len(ps)} parts on the ground or on each other' + ('' if not worst else ': ' + '; '.join(worst[:6])))
    # roofs sit on their walls
    for r in of('roof', ps):
        under = [w['top'] for w in of('wall', ps) if in_poly(r['poly'], w['a']) and in_poly(r['poly'], w['b'])]
        check(under and abs(r['z'] - min(under)) <= 1.0, f'{label}: roof at {r["z"]} on wall tops {sorted(set(under))}')


def posts_stand(label, fences):
    """Every post or stake of a fence goes into the ground under it and stands up out of it."""
    bad, n = [], 0
    for f in fences:
        posts = f.get('posts') or [[x, y, f['z'][0], f['z'][1] + f['h']] for x, y in along(f['a'], f['b'], 64)]
        for x, y, lo, hi in posts:
            n += 1
            g = G(x, y)
            if lo > g + 0.5 or hi < g + 0.75 * f['h']:
                bad.append(f'({x:.0f},{y:.0f}) from {lo:.0f} to {hi:.0f}, ground {g:.0f}')
    check(fences and not bad, f'{label}: {n} posts of {len(fences)} fences stand in the ground and out of it' + ('' if not bad else f': {len(bad)} not, ' + '; '.join(bad[:5])))


def floor_out_of_slope(label, ps):
    """Rooms and towers: the floor is not under the ground anywhere inside."""
    by = {}
    for w in of('wall', ps):
        if w['group']:
            by.setdefault(w['group'], []).append(w)
    for g, ws in by.items():
        base = min(w['base'] for w in ws)
        pts = [q for w in ws for q in along(w['a'], w['b'], 32)]
        hi = max(G(*q) for q in pts)
        check(base >= hi - 1.0, f'{label}: house {g} floor at {base:.0f}, highest ground under it {hi:.0f}')


def low_shot(name, x, y, back=480.0):
    ed.call(cmd='camera', pos=[x, y - back, G(x, y - back) + 24], ang=[-2, 90])
    ed.settle(10)
    ed.shot(name)


def grew(what, n0):
    i = info()
    check(len(i['parts']) > n0, f'{what} built' + ('' if len(i['parts']) > n0 else f': error {i["error"]}, hint «{i["hint"]}»'))


def kit(x0, y0, label):
    """One of each kind in a 512 × 512 square with its low corner at (x0, y0), seen from 300 units south
    at eye level over the higher of the two grounds; lowered and raised squares have room for that."""
    P = lambda u, v: (x0 + u, y0 + v)
    ed.call(cmd='camera', pos=[x0 + 256, y0 - 420, max(G(x0 + 256, y0 - 420), G(x0 + 256, y0 + 256)) + EYE], ang=[6, 90])
    ed.settle(8)
    steps = [
        ('Ограда', P(30, 180), P(200, 180)),
        ('Пол', P(230, 170), P(330, 250)),
        ('Стена', P(360, 190), P(490, 190)),
        ('Арка', P(30, 260), P(170, 260)),
        ('Клин', P(200, 290), P(280, 290)),
        ('Лестница', P(340, 270), P(440, 270)),
        ('Комната', P(30, 330), P(220, 490)),
        ('Башня', P(400, 420), P(456, 420)),
    ]
    for name, a, b in steps:
        tool(name)
        n0 = len(parts())
        drag(a, b)
        grew(f'{label}: {name}', n0)
        ed.key('Escape')
    tool('Ограда')
    ed.click('build:fence_gate')
    fe = [f for f in of('fence') if abs(f['a'][1] - (y0 + 180)) < 24 and x0 <= f['a'][0] <= x0 + 512]
    if fe:
        f = fe[0]
        click3(((f['a'][0] + f['b'][0]) / 2, (f['a'][1] + f['b'][1]) / 2, f['z'][1] + f['h'] / 2))
    ed.click('build:fence_gate')
    room = [w for w in of('wall') if w['group'] and x0 <= min(w['a'][0], w['b'][0]) and max(w['a'][0], w['b'][0]) <= x0 + 240 and min(w['a'][1], w['b'][1]) >= y0 + 300]
    if room:
        tool('Крыша')
        if info()['kind'] != 'Roof':
            tool('Крыша')
        n0 = len(parts())
        top = max(w['top'] for w in room)
        # look up a little so the room's top is clear of the floating tool row
        cam_at = ed.call(cmd='camera')
        ed.call(cmd='camera', pos=cam_at['pos'], ang=[-4, 90]); ed.settle(8)
        click3((x0 + 125, y0 + 410, top + 8))
        if len(parts()) == n0:
            u = ed.ui()
            print(f'     roof click took nothing: status «{u.get("status_msg")}», toast «{u.get("toast")}», error {info()["error"]}; again')
            click3((x0 + 125, y0 + 410, top + 8))
        grew(f'{label}: roof', n0)
    mine = [p for p in parts() if all(x0 - 64 <= q[0] <= x0 + 576 and y0 - 64 <= q[1] <= y0 + 576 for q in ([p['a']] if 'a' in p else p['poly']))]
    kinds = sorted({p['kind'] for p in mine})
    gates = sum(len(p.get('gates') or []) for p in mine)
    check(all(k in kinds for k in ('wall', 'fence', 'floor', 'roof', 'stair', 'ramp')) and gates == 1, f'{label}: built {kinds}, gates {gates}')
    return mine


try:
    # A. a height left on another map
    ed.wait_loaded()
    time.sleep(2)
    ed.call(cmd='camera', pos=[0, -1500, 1000], ang=[38, 90]); ed.settle(8)
    tool('Комната')
    pa, pb = px((-200, -100, 0), (0, 100, 0))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=10)
    ed.click('build:level_up')
    lv = info()['level']
    check(lv is not None and lv > 100, f'«Этаж выше» on the first map: level {lv}')

    r = ed.call(cmd='new_map', name=tag, size='small', ground='grass', time='day', force=True)
    ed.wait_loaded()
    time.sleep(2)
    eye(0, -800, back=600, pitch=4)
    tool('Комната')
    check(info()['level'] is None, f'«Новая карта» starts on the ground: level {info()["level"]}')

    # over the sky: no ground, nothing built
    v = ed.ui()['view_rect']
    # above the floating tool row
    sky = [v[2] - 200, v[1] + 60]
    n0 = len(parts())
    ed.inp({'move': sky}, {'wait': 6}, frames=6)
    h = info()['hint'] or ''
    check('наведите на землю' in h, f'over the sky: «{h}»')
    ed.inp({'press': 'left'}, {'drag': {'to': [sky[0] - 300, sky[1] + 30], 'frames': 10}}, {'wait': 2}, {'release': 'left'}, frames=8)
    check(len(parts()) == n0, f'a drag over the sky builds nothing: {len(parts()) - n0} parts')
    ed.shot('A0_sky')

    # flat ground at eye level
    eye(-200, -900, back=500)
    tool('Комната')
    drag((-400, -1000), (-208, -840))
    drag((-208, -1000), (-16, -840))
    walls = of('wall')
    b1 = {w['base'] for w in walls if w['a'][0] < -210 or w['b'][0] < -210}
    b2 = {w['base'] for w in walls if min(w['a'][0], w['b'][0]) >= -210}
    check(len(b1) == 1 and b1 == b2, f'the second room stands on the first one\'s floor level: {b1} {b2}')
    ed.inp({'move': px(g3(-120, -1000))[0]}, {'wait': 4}, frames=4)
    ed.shot('A1_rooms')
    flat = kit(0, -1100, 'A flat')

    # an upper wall with «Этаж выше» on the room, then a wall away from the house: back on the ground;
    # wall tops are seen from above
    ed.call(cmd='camera', pos=[-300, -1250, 420], ang=[28, 90]); ed.settle(8)
    tool('Стена')
    ed.click('build:level_up')
    lv = info()['level']
    g1 = min((w for w in of('wall') if w['group']), key=lambda w: min(w['a'][0], w['b'][0]))['group']
    back = max((w for w in of('wall') if w['group'] == g1 and abs(w['a'][1] - w['b'][1]) < 0.5), key=lambda w: w['a'][1])
    t1 = back['top']
    check(lv is not None and abs(lv - t1) < 0.5, f'level on the wall tops: {lv} / {t1}')
    pa, pb = px((back['a'][0], back['a'][1], t1), (back['b'][0], back['b'][1], t1))
    check(seen(pa) and seen(pb), 'the room\'s back wall on screen')
    n0 = len(parts())
    ed.inp({'move': pa}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=10)
    grew('upper wall', n0)
    ed.shot('A2_upper')
    ed.key('Escape'); tool('Стена')
    up = [w for w in of('wall') if lv is not None and abs(w['base'] - lv) < 0.5]
    check(len(up) == 1, f'an upper wall on the room: {[(w["a"], w["base"]) for w in up]}')
    eye(-300, -1300, back=380, pitch=6)
    ed.inp({'move': px(g3(-420, -1300))[0]}, {'wait': 6}, frames=6)
    h = info()['hint'] or ''
    check('над землёй' not in h, f'away from the house the cursor is on the ground: «{h}»')
    drag((-460, -1300), (-260, -1300))
    ed.key('Escape'); tool('Стена')
    far = [w for w in of('wall') if w['a'][1] == w['b'][1] and abs(w['a'][1] + 1300) < 40]
    check(len(far) == 1 and far[0]['base'] <= 17.0, f'level still on, a wall away from the house goes to the ground (on its plinth): {[(w["bottom"], w["base"]) for w in far]}')
    ed.click('build:level_ground')

    # «Дом целиком» and «Копия дома»
    eye(700, -300, back=700, pitch=6)
    tool('Дом целиком')
    ed.click('build:house_size:s')
    ed.click('build:house_rooms:2')
    ed.inp({'move': px(g3(700, -300))[0]}, {'wait': 6}, frames=6)
    n0 = len(parts())
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    check(len(parts()) > n0, f'«Дом целиком» put down: {len(parts()) - n0} parts')
    tool('Править')
    hw = [w for w in of('wall') if w['group'] and w['a'][0] > 500 and w['a'][1] == w['b'][1]]
    if hw:
        w0 = min(hw, key=lambda w: w['a'][1])
        click3(((w0['a'][0] + w0['b'][0]) / 2 + 30, w0['a'][1] - w0['t'] / 2, w0['base'] + 40))
        ed.click('build:copy_house')
        eye(-700, -300, back=700, pitch=6)
        ed.inp({'move': px(g3(-700, -300))[0]}, {'wait': 6}, frames=6)
        ed.inp({'click': 'left'}, frames=12)
        time.sleep(0.5)
        ed.key('Escape')
    copy = [w for w in of('wall') if w['group'] and w['a'][0] < -450 and w['a'][1] > -600]
    check(len(copy) >= 4, f'«Копия дома» put down: {len(copy)} walls')
    ps = parts()
    on_ground('A flat', ps)
    floor_out_of_slope('A flat', ps)
    low_shot('A2_side', -200, -900)
    low_shot('A3_kit_side', 256, -1000)
    low_shot('A4_houses', 0, -300, back=900)
    ed.stop()

    # B. raised, lowered and sloped ground
    up, down = (lambda u, v: 96.0), (lambda u, v: -80.0)
    CELLS.update({(-1536, -1024): up, (-1536, -512): up, (-1536, 0): up, (512, -1536): down, (512, -1024): down, (512, -512): down, (512, 0): down,
                  (-512, -512): lambda u, v: 128.0 * v, (0, 0): lambda u, v: 96.0 * u,
                  (-512, 512): lambda u, v: 128.0 * v, (0, 512): lambda u, v: 128.0 * v})
    ed = start(tag + 'r', ('--start',))
    time.sleep(3)
    r = ed.call(cmd='new_map', name=tag + 'r', size='small', ground='grass', time='day', force=True)
    ed.wait_loaded()
    path = r['opened']
    ed.stop()
    t = open(path, encoding='utf-8').read()
    open(path, 'w', encoding='utf-8').write(relief.shape(t, CELLS))
    ed = start(tag + 'r2', (path,))
    ed.wait_loaded()
    time.sleep(2)
    ok, gz = ed.try_call(cmd='house', op='ground_z', pts=[[-1280, -256, 0], [768, -256, 0], [-256, -256, 0], [256, 256, 0]])
    if ok:
        want = [G(-1280, -256), G(768, -256), G(-256, -256), G(256, 256)]
        check(all(abs(a - b) < 1 for a, b in zip(gz['z'], want)), f'relief as meant: {gz["z"]} / {want}')
    for (x0, y0), label in [((-1536, -512), 'B raised'), ((512, -512), 'B lowered'), ((-512, -512), 'B slope north'), ((0, 0), 'B slope east')]:
        mine = kit(x0, y0, label)
        on_ground(label, mine)
        floor_out_of_slope(label, mine)
        posts_stand(label, of('fence', mine))
        low_shot(label.replace(' ', '_'), x0 + 256, y0 + 200)
    # a long fence dragged from the low end straight up a slope rising 128 over 512, seen from the side
    ed.call(cmd='camera', pos=[-1000, 765, EYE + 60], ang=[6, 0])
    ed.settle(8)
    tool('Ограда')
    n0 = len(parts())
    drag((-400, 530), (-400, 1000))
    grew('B uphill fence', n0)
    uphill = [f for f in of('fence') if abs(f['a'][0] + 400) < 8 and abs(f['b'][0] + 400) < 8]
    posts_stand('B uphill fence', uphill)
    ed.call(cmd='camera', pos=[-850, 765, 40], ang=[-4, 0])
    ed.settle(10)
    ed.shot('B_uphill_fence_side')
    # a whole house on a slope rising 128 over 512
    eye(0, 768, back=760, pitch=6)
    tool('Дом целиком')
    ed.click('build:house_size:s')
    ed.inp({'move': px(g3(0, 768))[0]}, {'wait': 6}, frames=6)
    ed.inp({'click': 'left'}, frames=12)
    time.sleep(0.5)
    ps = parts()
    house = [p for p in ps if 'a' in p and -512 <= p['a'][0] <= 512 and 512 <= p['a'][1] <= 1024 and p['kind'] == 'wall' and p['group']]
    check(len(house) >= 4, f'«Дом целиком» on the slope: {len(house)} walls')
    on_ground('B house on slope', ps)
    floor_out_of_slope('B house on slope', house)
    low_shot('B_house_slope', 0, 700, back=700)

    ctrl('s')
    time.sleep(1)
    before = sorted((p['kind'], str(p.get('a', p.get('poly'))), str(p.get('z', p.get('bottom')))) for p in parts())
    ed.stop()
    ed = start(tag + 'r3', (path,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((p['kind'], str(p.get('a', p.get('poly'))), str(p.get('z', p.get('bottom')))) for p in parts())
    check(after == before, f'after reopening the same {len(after)} parts at the same heights')
    shutil.copy2(path, f'{W}/maps/{tag}.vmf')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
