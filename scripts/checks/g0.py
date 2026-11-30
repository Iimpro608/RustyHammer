"""«На землю» (End) and «По склону» on real ground, through input: a hump, a barrel sunk into a hump, a steep
slope beside trees, a tree among trees, a room under a roof, a spot with nothing below. Ground heights come
from the VMF text (terrain_h), not from the editor."""
import math, os, sys
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 'g0'
tr = T.Terrain(W + '/edit/rp_widowsfield_a1.vmf')


def foot_max(b, pad=0.6):
    """Highest terrain under the middle part of a box footprint."""
    cx, cy = (b[0][0] + b[1][0]) / 2, (b[0][1] + b[1][1]) / 2
    rx, ry = min((b[1][0] - b[0][0]) / 2 * pad, 48), min((b[1][1] - b[0][1]) / 2 * pad, 48)
    hs = [tr.height(cx + sx * rx, cy + sy * ry) for sx, sy in ((0, 0), (1, 1), (-1, 1), (1, -1), (-1, -1))]
    hs = [h for h in hs if h is not None]
    return max(hs) if hs else None


def find_hump():
    best = None
    for x in range(-14000, 14001, 250):
        for y in range(-14000, 14001, 250):
            h = tr.height(x, y)
            if h is None:
                continue
            ring = [tr.height(x + 300 * math.cos(a), y + 300 * math.sin(a)) for a in [k * math.pi / 4 for k in range(8)]]
            if None in ring:
                continue
            bump = h - sum(ring) / 8
            if (tr.slope(x, y, 16) or 9) < 0.15 and (best is None or bump > best[0]):
                best = (bump, x, y, h)
    return best


e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='tool', name='select')
    barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']

    def ent(i):
        return e.call(cmd='list', expr=f'id={i}', limit=1)['entities'][0]

    def place(x, y, z):
        r = e.call(cmd='place', model=barrel, pos=[x, y, z], ground=False)
        return r['id']

    def look(i, back=300, up=260):
        o = ent(i)['origin']
        e.call(cmd='camera', pos=[o[0] - back, o[1], o[2] + up], ang=[38, 0])
        e.settle(6)

    def end_key(i, name):
        e.call(cmd='select', ids=[i])
        look(i)
        e.inp({'move': [700, 400]}, {'key': 'End'}, frames=6)
        look(i)
        print(e.shot(name))
        return ent(i)

    # 1. hump top
    bump, hx, hy, hh = find_hump()
    print(f'hump +{bump:.0f} at {hx},{hy} h={hh:.0f}')
    a = place(hx, hy, hh + 400)
    q = end_key(a, 'hump')
    g = foot_max(q['box'])
    check(abs(q['box'][0][2] - g) < 6, f'hump: base {q["box"][0][2]:.1f} on ground {g:.1f}')

    # 2. sunk into the hump
    b = place(hx + 40, hy + 40, hh - 30)
    q = end_key(b, 'buried')
    g = foot_max(q['box'])
    check(abs(q['box'][0][2] - g) < 6, f'buried barrel comes up: base {q["box"][0][2]:.1f}, ground {g:.1f}')

    # 3. steep slope beside trees; 4. a tree among trees
    trees = e.call(cmd='list', expr='layer=trees', limit=5000)['entities']
    steep = None
    for t in trees:
        o = t['origin']
        s = tr.slope(o[0] + 70, o[1], 24)
        if s and s > 0.6 and steep is None:
            near = sum(1 for u in trees if (u['origin'][0] - o[0]) ** 2 + (u['origin'][1] - o[1]) ** 2 < 500 ** 2)
            if near >= 4:
                steep = (t, s)
    t, s = steep
    o = t['origin']
    c = place(o[0] + 70, o[1], tr.height(o[0] + 70, o[1]) + 600)
    q = end_key(c, 'slope')
    gc = tr.height((q['box'][0][0] + q['box'][1][0]) / 2, (q['box'][0][1] + q['box'][1][1]) / 2)
    g = foot_max(q['box'])
    d = q['box'][0][2]
    check(gc - 2 <= d <= g + 6, f'slope {s:.2f} beside a tree: base {d:.1f}, ground centre {gc:.1f}, footprint max {g:.1f}')

    e.call(cmd='move', ids=[t['id']], delta=[0, 0, 300])
    q = end_key(t['id'], 'tree')
    o = q['origin']
    gt = tr.height(o[0], o[1])
    check(abs(q['box'][0][2] - gt) < 8, f'tree {t["id"]} back on its trunk: base {q["box"][0][2]:.1f}, ground {gt:.1f} (was raised 300)')

    # 5. a room under a roof: a brush hit from above well over the terrain, then the floor under it
    room = None
    for x in range(-12000, 12001, 300):
        for y in range(-12000, 12001, 300):
            h = tr.height(x, y)
            if h is None:
                continue
            r = e.call(cmd='raycast', **{'from': [x, y, h + 2000], 'dir': [0, 0, -1]})
            if not r['hit'] or r['entity']:
                continue
            roof = r['point'][2]
            if roof - h < 120:
                continue
            f = e.call(cmd='raycast', **{'from': [x, y, roof - 4], 'dir': [0, 0, -1]})
            if f['hit'] and not f['entity'] and roof - f['point'][2] > 90 and abs(f['normal'][2]) > 0.9:
                room = (x, y, roof, f['point'][2])
                break
        if room:
            break
    check(room is not None, f'a room under a roof: {room}')
    x, y, roof, floor = room
    r5 = place(x, y, floor + 35)
    q = end_key(r5, 'room')
    check(abs(q['box'][0][2] - floor) < 4 and q['box'][1][2] < roof, f'in the room: base {q["box"][0][2]:.1f} on floor {floor:.1f}, roof {roof:.1f}')

    # 6. nothing below: stays where it is
    n = place(20000, 20000, 700)
    z0 = ent(n)['origin'][2]
    e.call(cmd='select', ids=[n])
    e.inp({'move': [700, 400]}, {'key': 'End'}, frames=6)
    check(abs(ent(n)['origin'][2] - z0) < 0.01, f'nothing below keeps the height ({ent(n)["origin"][2]})')

    # «По склону» on the slope, from the command finder (Ctrl+K)
    e.call(cmd='select', ids=[c])
    look(c)
    a0 = ent(c).get('angles') or [0, 0, 0]
    e.inp({'move': [700, 400]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': 'По склону'}, frames=4)
    print(e.shot('align_finder'))
    e.inp({'key': 'Enter'}, frames=8)
    q = ent(c)
    ang = q.get('angles') or [0, 0, 0]
    tilt = max(abs(ang[0]), abs(ang[2]))
    slope_deg = math.degrees(math.atan(s))
    gc = tr.height((q['box'][0][0] + q['box'][1][0]) / 2, (q['box'][0][1] + q['box'][1][1]) / 2)
    check(tilt > 8 and abs(ang[1] - a0[1]) < 10 and q['box'][0][2] < gc + 30,
          f'По склону: tilt {tilt:.1f} deg on a {slope_deg:.0f} deg slope, yaw {a0[1]:.0f}->{ang[1]:.0f}, base {q["box"][0][2]:.1f} ground {gc:.1f}')
    look(c, back=220, up=160)
    print(e.shot('align'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
