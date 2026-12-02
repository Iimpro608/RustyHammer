"""Every block is a block: «Проём» of «Строить» works on a plain block as on a built wall. Through real input
on a copy of the sbhouse test map with blocks written into it the way Hammer writes them:
- an upright box of the world, a box turned 30° and a wall-like box taken from a Hammer map of the game take
  a door with its leaf; each then is a wall, brush for brush the same as a built wall of that size with the
  same door (that wall is laid by request, the door in it at the same place);
- the door slides along both the same way, by a drag;
- every placing is one undo step and Ctrl+Z gives the block back as it was;
- a five-sided block no wall can stand for gets the door as a plain hole cut through it, the reason by the
  pointer;
- saved, reopened and saved again the file is the same to the byte, and the door still slides;
- the map goes through vbsp++ with nothing reported.
usage: same_blocks.py [scale]"""
import math, os, re, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *
import flushlib as F

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'same_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
OUT, INN, TOP, END = 'BRICK/BRICKWALL001', 'PLASTER/PLASTERWALL001', 'WOOD/WOODFLOOR001', 'CONCRETE/CONCRETEWALL001'
FOREIGN = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/gamemodes/terrortown/mapexamples/ttt_traps.vmf'
SHIFT = 300.0  # the reference walls stand this far off their blocks


def prism(sid, poly, z0, z1, top, bottom, sides):
    """A Hammer solid: an upright prism on the counter-clockwise outline `poly`, `sides[i]` on edge i."""
    f = lambda v, z: f'({v[0]:g} {v[1]:g} {z:g})'
    faces = [(f'{f(poly[2], z1)} {f(poly[1], z1)} {f(poly[0], z1)}', top),
             (f'{f(poly[0], z0)} {f(poly[1], z0)} {f(poly[2], z0)}', bottom)]
    for i, v in enumerate(poly):
        w = poly[(i + 1) % len(poly)]
        faces.append((f'{f(v, z1)} {f(w, z1)} {f(w, z0)}', sides[i]))
    t = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    for i, (pl, m) in enumerate(faces):
        t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid + 1 + i}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{m}"\n'
              '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
              '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
    return t + '\t}\n'


def turned(c, l, t, deg):
    a = math.radians(deg)
    u, n = (math.cos(a), math.sin(a)), (-math.sin(a), math.cos(a))
    return [(round(c[0] + u[0] * x + n[0] * y, 3), round(c[1] + u[1] * x + n[1] * y, 3)) for x, y in [(-l / 2, -t / 2), (l / 2, -t / 2), (l / 2, t / 2), (-l / 2, t / 2)]]


def foreign_wall(sid, to):
    """The first upright 16-thick wall box of a Hammer map of the game, moved so its low corner is at `to`,
    its text otherwise as Hammer wrote it."""
    t = open(FOREIGN, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    world = t[:t.find('\nentity')]
    for m in re.finditer(r'\n\tsolid\n\t\{.*?\n\t\}', world, re.S):
        body = m.group(0)
        pts = [list(map(float, p.split())) for p in re.findall(r'\(([-\d. ]+)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
        if body.count('\t\tside\n') != 6 or not pts:
            continue
        lo = [min(p[k] for p in pts) for k in range(3)]
        hi = [max(p[k] for p in pts) for k in range(3)]
        d = [hi[k] - lo[k] for k in range(3)]
        if not (d[0] == 16 and d[1] >= 192 and d[2] >= 112):
            continue
        off = [to[k] - lo[k] for k in range(3)]
        mv = lambda s: '(' + ' '.join(f'{float(x) + off[k]:g}' for k, x in enumerate(s.group(1).split())) + ')'
        body = re.sub(r'"plane" "([^"]*)"', lambda pm: '"plane" "' + re.sub(r'\(([-\d. ]+)\)', mv, pm.group(1)) + '"', body)
        ids = iter(range(sid, sid + 100))
        body = re.sub(r'"id" "\d+"', lambda _: f'"id" "{next(ids)}"', body)
        # the texture axes keep their offsets: a moved Hammer brush gets the same treatment from Hammer's own move
        return body.lstrip('\n') + '\n', [lo[k] + off[k] for k in range(3)], [hi[k] + off[k] for k in range(3)]
    raise RuntimeError('no wall-like box in ' + FOREIGN)


# the blocks: (name, solid id, a point on the face to click, camera, the shift of the reference wall)
A_C, T_C, O_X, O_Y, P_Y = (0, -608), (300, -1400), -1300, 600, 1500
fw, fw_lo, fw_hi = foreign_wall(90301, (-708, -700, 0))
F_C = ((fw_lo[0] + fw_hi[0]) / 2, (fw_lo[1] + fw_hi[1]) / 2)
blocks = (prism(90001, [(-128, -616), (128, -616), (128, -600), (-128, -600)], 0, 128, TOP, TOP, [OUT, END, INN, END])
          + prism(90101, turned(T_C, 256, 16, 30), 0, 128, TOP, TOP, [OUT, END, INN, END])
          + prism(90201, [(O_X - 100, P_Y - 8), (O_X + 100, P_Y - 8), (O_X + 120, P_Y + 48), (O_X, P_Y + 88), (O_X - 120, P_Y + 48)], 0, 128, TOP, TOP, [OUT] * 5)
          + prism(90401, [(O_X - 100, O_Y - 8), (O_X + 100, O_Y - 8), (O_X + 130, O_Y + 40), (O_X + 100, O_Y + 88), (O_X - 100, O_Y + 88), (O_X - 130, O_Y + 40)], 0, 128, TOP, TOP, [OUT] * 6)
          + fw)
src = open(TESTMAP, encoding='utf-8', newline='').read()
nl = '\r\n' if '\r\n' in src else '\n'
src = src.replace('\r\n', '\n')
i = src.index('"skyname"')
i = src.index('\n', i) + 1
open(MAP, 'w', encoding='utf-8', newline='').write((src[:i] + blocks + src[i:]).replace('\n', nl))

install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def walls():
    return [p for p in info()['parts'] if p['kind'] == 'wall']


def undo_n():
    return ed.call(cmd='status')['undo']


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def until(f, t=20):
    t0 = time.time()
    while time.time() - t0 < t:
        v = f()
        if v:
            return v
        ed.settle(3)
    return f()


def solid_text(i):
    ok, r = ed.try_call(cmd='brush', op='text', brush=i)
    return r.get('text') if ok else None


def keys_of(text, solids, off):
    """The wall's brushes as sets of (plane, material), moved by `off`: what two walls are compared by."""
    bs = {s['id']: s for kv, sols in F.parse(text) for s in sols}
    out = []
    for sid in solids:
        s = bs.get(sid)
        if s is None:
            return None
        out.append(tuple(sorted((tuple(round(x, 3) for x in p['n']), round(p['d'] + sum(p['n'][k] * off[k] for k in range(3)), 1), p['mat']) for p in s['sides'])))
    return sorted(out)


def wall_of_block(sid):
    """The walls that were not on the map before the block was clicked."""
    return [w for w in walls() if w['ent'] not in before_ents]


def wall_at(a):
    return next((x for x in walls() if abs(x['a'][0] - a[0]) < 0.01 and abs(x['a'][1] - a[1]) < 0.01), None)


def face(w, cpos, u, z=40):
    """The point `u` along wall `w` on its face towards the camera, just off it."""
    d = [w['b'][0] - w['a'][0], w['b'][1] - w['a'][1]]
    L = math.hypot(*d)
    d = [d[0] / L, d[1] / L]
    n = [-d[1], d[0]]
    s = 1 if (cpos[0] - w['a'][0]) * n[0] + (cpos[1] - w['a'][1]) * n[1] > 0 else -1
    k = s * (w['t'] / 2 + 1)
    return (w['a'][0] + d[0] * u + n[0] * k, w['a'][1] + d[1] * u + n[1] * k, w['base'] + z)


def slide(a, cpos, cang, by):
    """Drags the first opening of the wall starting at `a` by `by` along it; how far it went."""
    cam(cpos, cang)
    w = wall_at(a)
    o = w['ops'][0]
    p0, p1 = px(face(w, cpos, o['at']), face(w, cpos, o['at'] + by))
    ed.inp({'move': [p0[0] + 40, p0[1]]}, {'wait': 3}, {'move': p0}, {'wait': 4}, frames=4)
    i = info()
    print(f'   over the door: hover {i["hover_op"]}, hint {i["hint"]!r}')
    ed.inp({'press': 'left'}, {'drag': {'to': p1, 'frames': 14}}, {'wait': 3}, frames=4)
    i = info()
    print(f'   held: slide {i["slide"]}, error {i["error"]}, readout {i["readout"]!r}')
    ed.inp({'release': 'left'}, frames=8)
    w2 = wall_at(a)
    return None if w2 is None or w2['openings'] != 1 else round(w2['ops'][0]['at'] - o['at'])


results = {}
before_ents = set()
try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Проём')
    ed.click('build:op:door')
    if not info().get('op_leaf'):
        ed.click('build:op_leaf')
    check(info()['kind'] == 'Opening' and info().get('op_leaf'), 'card on «Проём», a door with its leaf')

    # each reference wall stands beside its block, never between it and the camera
    cases = [('box', 90001, (A_C[0], -616, 40), [A_C[0], -1100, 120], [6, 90], (600, 0, 0)),
             ('turned 30°', 90101, (T_C[0] + 9 * math.sin(math.radians(30)), T_C[1] - 9 * math.cos(math.radians(30)), 40), [T_C[0] + 240, T_C[1] - 492, 120], [6, 115], (-700, 0, 0)),
             ('Hammer map', 90301, (fw_lo[0], F_C[1], 40), [-1300, F_C[1], 120], [6, 0], (0, -900, 0))]
    for name, sid, at, cpos, cang, off in cases:
        cam(cpos, cang)
        before_ents = {w['ent'] for w in walls()}
        orig = solid_text(sid)
        p = px(at)[0]
        ed.inp({'move': p}, {'wait': 4}, frames=4)
        i = info()
        si = [s for s in i.get('stand_in') or [] if sid in s['solids']]
        check(len(si) == 1 and si[0]['kind'] == 'wall' and not i['error'], f'{name}: under the pointer the block stands in as a wall: {i["readout"]!r} {i["error"]} {si}')
        ed.shot(f'{name[:3]}_1_hover')
        u0 = undo_n()
        ed.inp({'click': 'left'}, frames=10)
        new = until(lambda: wall_of_block(sid))
        check(len(new) == 1 and new[0]['openings'] == 1 and solid_text(sid) is None and undo_n() == u0 + 1,
              f'{name}: one click, one undo step: the block is a wall with the door ({len(new)} walls, undo {u0}→{undo_n()})')
        if len(new) != 1:
            continue
        w = new[0]
        o = w['ops'][0]
        check(o['leaf'], f'{name}: the door has its leaf: {o}')
        # the same wall laid by request beside it, the same door at the same place
        a = [w['a'][0] + off[0], w['a'][1] + off[1]]
        b = [w['b'][0] + off[0], w['b'][1] + off[1]]
        r = ed.house(op='wall', a=a, b=b, base=w['base'], top=w['top'], thick=w['t'], sink=w['base'] - w['bottom'], plinth=False, out=w['mats'][0], inn=w['mats'][1], edge=w['mats'][2])
        ref = wall_at(a)
        ed.house(op='opening', ent=ref['ent'], u=o['at'], kind='door', leaf=True)
        results[name] = (w['a'], a, off, cpos, cang)
        ed.shot(f'{name[:3]}_2_door')

        # one Ctrl+Z gives the block back as it was; Ctrl+Y the wall again
        ctrl('z')  # the reference door
        ctrl('z')  # the reference wall
        ctrl('z')
        back = solid_text(sid)
        check(back == orig and not wall_of_block(sid), f'{name}: Ctrl+Z brings the block back to the byte ({back == orig})')
        ctrl('y')
        ctrl('y')
        ctrl('y')
        check(len(wall_of_block(sid)) == 2, f'{name}: Ctrl+Y puts the wall and the reference back')

    # the walls compared brush for brush, after a save
    ctrl('s')
    time.sleep(1)
    text = open(MAP, encoding='utf-8', errors='replace').read()
    for name, (wa, ra, off, cpos, cang) in results.items():
        kw, kr = keys_of(text, wall_at(wa)['solids'], off), keys_of(text, wall_at(ra)['solids'], (0, 0, 0))
        check(kw is not None and kw == kr, f'{name}: brush for brush the built wall\'s ({len(kw or [])} and {len(kr or [])} brushes)')
    leaves = info()['leaves']
    check(len(leaves) == 2 * len(results), f'a leaf in every door: {len(leaves)}')

    # the door slides by a drag the same way in both
    for name, (wa, ra, off, cpos, cang) in results.items():
        moved = [slide(wa, cpos, cang, 32), slide(ra, [cpos[0] + off[0], cpos[1] + off[1], cpos[2]], cang, 32)]
        check(moved[0] is not None and moved[0] == moved[1] and abs(moved[0]) >= 8, f'{name}: the door slides by a drag, the same in both: {moved}')

    # 4. a six-sided block no wall can stand for (its ends are pointed): the door is cut through it as a
    # hole, the reason said by the pointer
    cam([O_X, O_Y - 500, 120], [6, 90])
    p = px((O_X, O_Y - 8, 40))[0]
    ed.inp({'move': p}, {'wait': 4}, frames=4)
    i = info()
    check(i.get('plain_why') and i['plain_why']['solid'] == 90401 and 'дыра в блоке' in (i['hint'] or '') and not i['error'], f'pointed block: the hint says what happens and why: {i["hint"]!r} {i["error"]}')
    ed.shot('hex_1_hover')
    u0 = undo_n()
    ed.inp({'click': 'left'}, frames=10)
    until(lambda: solid_text(90401) is None)
    pieces = ed.call(cmd='brush', op='info')['ids']
    txt = {k: solid_text(k) for k in pieces}
    sols = [s for t in txt.values() if t for kv, ss in F.parse('world\n{\n' + t + '\n}\n') for s in ss]
    hole = (O_X, O_Y + 40, 40)
    check(solid_text(90401) is None and len(pieces) >= 2 and undo_n() == u0 + 1 and not any(F.inside(s, hole) for s in sols),
          f'pointed block: one step, {len(pieces)} pieces, nothing left in the doorway')
    cam([O_X, O_Y - 300, 70], [3, 90])
    ed.shot('hex_2_hole')
    ctrl('z')
    check(solid_text(90401) is not None, 'pointed block: Ctrl+Z gives it back')
    ctrl('y')
    check(solid_text(90401) is None, 'pointed block: Ctrl+Y cuts it again')

    # a five-sided block has no face across from the front one: refused, with the reason, nothing done
    cam([O_X, P_Y - 500, 120], [6, 90])
    p = px((O_X, P_Y - 8, 40))[0]
    ed.inp({'move': p}, {'wait': 4}, frames=4)
    i = info()
    ed.shot('five_1_refused')
    u0 = undo_n()
    ed.inp({'click': 'left'}, frames=10)
    ed.settle(6)
    check('нет грани вровень' in (i['error'] or '') and undo_n() == u0 and solid_text(90201) is not None, f'five-sided block: refused, the reason by the pointer: {i["error"]!r}')

    # 5. save, reopen, save again: the same bytes; the door still slides
    ctrl('s')
    time.sleep(1)
    saved = open(MAP, 'rb').read()
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    again = f'{W}/maps/{tag}_again.vmf'
    if os.path.exists(again):
        os.remove(again)
    ed.call(cmd='save', path=again)
    check(open(again, 'rb').read() == saved, 'saved, reopened and saved again: the same bytes')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Проём')
    name, (wa, ra, off, cpos, cang) = next(iter(results.items()))
    m = slide(wa, cpos, cang, -24)
    check(m is not None and abs(abs(m) - 24) <= 8, f'reopened: the door in the block still slides: {m}')
    ed.shot('reopened')
finally:
    ed.stop()

r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), MAP], capture_output=True, text=True, errors='replace')
print(r.stdout[-1500:])
check(r.returncode == 0, 'vbsp++ on the saved map: no leak, no bad brush, no warning')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
