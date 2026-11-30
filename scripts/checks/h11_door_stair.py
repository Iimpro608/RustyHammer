"""Stairs dragged from the yard to a ground-floor door end at its threshold, through real input on the sbhouse
test map with the card's default settings: a small «Дом целиком», then «Лестница» dragged from the yard to
the front door. The top step is level with the threshold (wall base + door bottom), the top end stands on
the wall's outer face inside the door's span, nothing rises into the opening; a stair dragged in the open
still rises by the card's «Подъём»; parts stand on the ground; save and reopen.
usage: h11_door_stair.py [scale] [exe]"""
import math, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
exe = sys.argv[2] if len(sys.argv) > 2 else None
tag = 'h11_' + scale.replace('.', '') + ('x' if exe else '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy(exe) if exe else install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def kind(k):
    return [p for p in info()['parts'] if p['kind'] == k]


def cam(pos, look):
    d = [look[i] - pos[i] for i in range(3)]
    yaw = math.degrees(math.atan2(d[1], d[0]))
    pitch = -math.degrees(math.atan2(d[2], math.hypot(d[0], d[1])))
    ed.call(cmd='camera', pos=pos, ang=[pitch, yaw])
    ed.settle(8)


def drag(a, b):
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)


try:
    ed.wait_loaded()
    time.sleep(2)
    cam([0, -1500, 1100], [0, 0, 0])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Дом целиком')
    ed.click('build:house_size:s')
    ed.click('build:house_rooms:1')
    ed.inp({'move': px((0, 0, 0))[0]}, {'wait': 6}, {'click': 'left'}, frames=12)
    time.sleep(0.5)
    walls = kind('wall')
    doors = [(w, o) for w in walls for o in w['ops'] if o['kind'] == 'door']
    check(len(doors) == 1, f'the house has a front door: {len(doors)}')
    w, o = doors[0]
    a, b = w['a'], w['b']
    L = math.hypot(b[0] - a[0], b[1] - a[1])
    d = ((b[0] - a[0]) / L, (b[1] - a[1]) / L)
    D = (a[0] + d[0] * o['at'], a[1] + d[1] * o['at'])
    cx = sum(p['a'][0] for p in walls) / len(walls)
    cy = sum(p['a'][1] for p in walls) / len(walls)
    n = (d[1], -d[0])
    if n[0] * (D[0] - cx) + n[1] * (D[1] - cy) < 0:
        n = (-n[0], -n[1])
    sill = w['base'] + o['z0']
    print(f'   door at {D}, outward {n}, threshold {sill}, wall base {w["base"]} t {w["t"]}')

    # from the yard, 192 out, to the door
    ed.click('seg:Лестница')
    rise = info()['card']['rise']
    Y = (D[0] + n[0] * 192, D[1] + n[1] * 192)
    side = (d[0] * 520, d[1] * 520)
    cam([D[0] + n[0] * 700 + side[0], D[1] + n[1] * 700 + side[1], 300], [D[0] + n[0] * 90, D[1] + n[1] * 90, 30])
    py, pd = px((Y[0], Y[1], 0), (D[0], D[1], sill))
    drag(py, pd)
    st = kind('stair')
    check(len(st) == 1, f'a stair built: {len(st)}')
    s = st[0] if st else {'z': [0, 0, 0], 'a': Y, 'b': Y, 'steps': 0}
    z0, z1 = s['z'][1], s['z'][2]
    check(abs(z1 - sill) <= 1.0, f'the top step is the threshold: top {z1}, threshold {sill}, ground {z0} (card «Подъём» {rise})')
    tb = s['b']
    off = (tb[0] - a[0]) * n[0] + (tb[1] - a[1]) * n[1]
    along = (tb[0] - a[0]) * d[0] + (tb[1] - a[1]) * d[1]
    check(abs(off - w['t'] / 2) <= 1.0, f'the top end stands on the wall\'s outer face: {off:.1f} out of the centreline, face at {w["t"] / 2}')
    check(o['at'] - o['w'] / 2 - 1 <= along <= o['at'] + o['w'] / 2 + 1, f'the top end is in front of the door: {along:.1f} along, door {o["at"] - o["w"] / 2}..{o["at"] + o["w"] / 2}')
    check(s['steps'] >= 1 and z1 - z0 <= 48, f'a few steps, not a storey: {s["steps"]} steps, rise {z1 - z0}')
    mid = ((Y[0] + D[0]) / 2, (Y[1] + D[1]) / 2)
    cam([mid[0] + d[0] * 330, mid[1] + d[1] * 330, 40], [mid[0], mid[1], 24])
    ed.shot('1_side_low')
    cam([D[0] + n[0] * 420, D[1] + n[1] * 420, 70], [D[0], D[1], 50])
    ed.shot('2_front_low')

    # in the open the card's rise still holds
    F = (D[0] + n[0] * 700 + d[0] * 300, D[1] + n[1] * 700 + d[1] * 300)
    cam([F[0] + n[0] * 500, F[1] + n[1] * 500, 500], [F[0], F[1], 0])
    pa, pb = px((F[0], F[1], 0), (F[0] - n[0] * 300, F[1] - n[1] * 300, 0))
    drag(pa, pb)
    st2 = [x for x in kind('stair') if x['ent'] != s.get('ent')]
    check(len(st2) == 1 and abs(st2[0]['z'][2] - st2[0]['z'][1] - rise) <= 1.0, f'a stair in the open rises {rise}: {[x["z"] for x in st2]}')

    stands(ed, check, 'before saving')
    before = sorted(str((x['a'], x['b'], x['z'])) for x in kind('stair'))
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=8)
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted(str((x['a'], x['b'], x['z'])) for x in kind('stair'))
    check(after == before, f'after reopening the same stairs: {len(after)}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
