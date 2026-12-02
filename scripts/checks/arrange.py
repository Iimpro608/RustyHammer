"""«Расставить» — mirror, line up, space out — on a map from «Новая карта», through input.
Blocks: three blocks picked with clicks; «Выровнять по Y: к хвосту» lines their low Y edges up, one undo puts
them back; «Поровну вдоль X» makes the two gaps equal. A hinged door and a block, mirrored along X from the
command search: both stand mirrored, the door's planes still make a closed block, its hinge is mirrored and it
turns the mirrored way (the turn of its free edge mirrored); one undo step.
Things: three lights with a facing, picked with clicks: «низ к низу» puts them at one height, «Зеркально по Y»
mirrors their places and facings.
Save → reopen keeps all of it; a draft build has the mirrored door with its hinge in the BSP.
Usage: arrange.py [scale]
Own sandbox scratchpad/sbarrange, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import glob, json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbarrange'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfarrange.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'arrange{int(scale * 100)}'
for d in ('maps', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

SF_REV = 2


def wait(cond, limit=20, step=0.3):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def px(p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def click3(p, shift=False, frames=8):
    if shift:
        ed.inp({'move': px(p)}, {'wait': 4}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=frames)
    else:
        ed.inp({'move': px(p)}, {'wait': 4}, {'click': 'left'}, frames=frames)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    ids = ed.call(cmd='brush', op='info')['ids']
    ed.key('Escape', frames=4)
    return ids[0]


def picked():
    return sorted(ed.call(cmd='brush', op='info')['ids'])


def box(b):
    cs = ed.call(cmd='brush', op='corners', brush=b)['corners']
    return [min(c[k] for c in cs) for k in range(3)], [max(c[k] for c in cs) for k in range(3)], len(cs)


def owner(brush):
    return ed.call(cmd='mech', op='owner', brush=brush)


def head(i):
    return {k: v for k, v in ed.call(cmd='io', op='get', ent=i)['kv']}


def thing(i):
    return ed.call(cmd='list', expr=f'id={i}', limit=1)['entities'][0]


def vec(s):
    return [float(x) for x in s.split()]


def cclick(name, frames=8):
    """A card button, scrolled into the card's view first."""
    ed.wait_rect(name)
    for _ in range(24):
        rs = ed.rects()
        r, w = rs.get(name), rs.get('card:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
    ed.click(name, frames)


def arrange(name):
    ed.wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    ed.wait_rect(f'arrange:sel.{name}')
    print(ed.shot(f'menu_{name}'))
    ed.click(f'arrange:sel.{name}', frames=10)


def palette(words, g):
    ed.inp({'move': px((680, 200, g + 40))}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in words:
        ed.inp({'text': c}, frames=2)
    print(ed.shot('palette'))
    ed.key('Enter', frames=10)


def turn_z(p, o, deg):
    s, c = math.sin(math.radians(deg)), math.cos(math.radians(deg))
    d = [p[0] - o[0], p[1] - o[1]]
    return [o[0] + d[0] * c - d[1] * s, o[1] + d[0] * s + d[1] * c, p[2]]


def door_deg(k):
    return float(k.get('distance', 90)) * (-1 if int(k.get('spawnflags', 0)) & SF_REV else 1)


def bsp_ents(text):
    return [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Расставить'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        ed.call(cmd='move', ids=[s['id']], to=[-900, -900, ground_z(-900, -900) + 8])
    ed.key('Escape')

    g = round(max(ground_z(x, y) for x in (0, 300, 760) for y in (-340, 0, 80))) + 16
    A = new_box([0, 0, g], [64, 64, g + 64])
    Bk = new_box([160, 40, g], [192, 72, g + 128])
    C = new_box([400, -16, g], [496, 80, g + 32])
    # a lamp on top of A goes with it; one on top of C, which stays, stays
    la = ed.call(cmd='place', **{'class': 'light'}, pos=[32, 32, g + 68], ground=False)['id']
    lc = ed.call(cmd='place', **{'class': 'light'}, pos=[448, 32, g + 36], ground=False)['id']
    ed.key('Escape')
    cam([248, -700, g + 260], [18, 90])

    # 1. three blocks picked with clicks, lined up on their low Y edges
    click3((32, 0, g + 32))
    click3((176, 40, g + 64), shift=True)
    click3((448, -16, g + 16), shift=True)
    check(picked() == sorted([A, Bk, C]), f'click and two Shift+clicks pick the three blocks: {picked()}')
    check(ed.call(cmd='brush', op='info').get('carried') == 2, 'the two lamps on them go along')
    arrange('align_y_min')
    ys = [box(b)[0][1] for b in (A, Bk, C)]
    check(ys == [-16, -16, -16], f'«Выровнять по Y: к хвосту»: the low Y edges on one line: {ys}')
    check(box(A)[0][0] == 0 and box(C)[0][0] == 400 and box(Bk)[1][2] == g + 128, 'nothing else moved')
    pa, pc = thing(la)['origin'], thing(lc)['origin']
    check(abs(pa[1] - 16) < 0.01 and abs(pc[1] - 32) < 0.01, f'the lamp on the moved block went with it, the one on the block that stayed did not: {pa} {pc}')
    print(ed.shot('1_aligned'))
    ctrl('z')
    ys = [box(b)[0][1] for b in (A, Bk, C)]
    check(ys == [0, 40, -16], f'one undo puts all three back: {ys}')
    check(picked() == sorted([A, Bk, C]), f'still picked: {picked()}')

    # 2. spaced out along X: 496 wide, 192 of blocks, two gaps of 152
    arrange('spread_x')
    xs = [box(b)[0][0] for b in (A, Bk, C)]
    check(xs == [0, 216, 400], f'«Поровну вдоль X»: equal gaps, the first and last stay: {xs}')
    print(ed.shot('2_spread'))
    ed.key('Escape')

    # 3. a hinged door and a block, mirrored along X from the command search
    D = new_box([600, 0, g], [608, 64, g + 96])
    E = new_box([700, 0, g], [764, 32, g + 32])
    cam([680, -520, g + 200], [15, 90])
    click3((604, 0, g + 48))
    cclick('mech:make:swing', frames=10)
    door = owner(picked()[0]).get('id') if picked() else None
    k0 = head(door) if door else {}
    check(k0.get('classname') == 'func_door_rotating', f'«Дверь» makes a hinged door: {k0}')
    D = picked()[0]
    ed.key('Escape')
    click3((604, 0, g + 48))
    click3((732, 0, g + 16), shift=True)
    check(picked() == sorted([D, E]), f'the door and the block picked: {picked()}')
    o0 = vec(k0['origin'])
    free0 = turn_z([604, 32, g + 48], o0, door_deg(k0))
    palette('зеркально вдоль x', g)
    k1 = head(door)
    bd, be = box(D), box(E)
    check(bd[0][0] == 756 and bd[1][0] == 764 and bd[2] == 8, f'the door stands mirrored, a closed block of 8 corners: {bd}')
    check(be[0][0] == 600 and be[1][0] == 664 and be[2] == 8, f'the block stands mirrored: {be}')
    o1 = vec(k1['origin'])
    check(o1 == [1364 - o0[0], o0[1], o0[2]], f'the hinge is mirrored: {o0} → {o1}')
    free1 = turn_z([760, 32, g + 48], o1, door_deg(k1))
    check(abs(free1[0] - (1364 - free0[0])) < 0.01 and abs(free1[1] - free0[1]) < 0.01, f'it opens the mirrored way: {free0} → {free1}, flags {k0.get("spawnflags")} → {k1.get("spawnflags")}')
    print(ed.shot('3_mirrored'))
    ctrl('z')
    check(box(D)[0][0] == 600 and vec(head(door)['origin']) == o0, 'one undo puts the door and its hinge back')
    ctrl('y')
    check(box(D)[0][0] == 756, 'redo mirrors again')
    ed.key('Escape')

    # 4. things: three lights at different heights, facing 30°
    L = [ed.call(cmd='place', **{'class': 'light'}, pos=p, angles=[0, 30, 0], ground=False)['id'] for p in ([0, -300, g + 40], [120, -260, g + 90], [260, -330, g + 60])]
    ed.call(cmd='set', ids=L, kv={'angles': '0 30 0'})
    ed.key('Escape')
    cam([130, -760, g + 120], [5, 90])
    o = [thing(i)['origin'] for i in L]
    a0 = [head(i).get('angles') for i in L]
    check(all(a and vec(a)[1] == 30 for a in a0), f'the lights face 30°: {a0}')
    click3(o[0])
    click3(o[1], shift=True)
    click3(o[2], shift=True)
    sel = [thing(i)['selected'] for i in L]
    check(all(sel), f'three lights picked with clicks: {sel}')
    arrange('align_z_min')
    zs = [thing(i)['origin'][2] for i in L]
    check(abs(zs[0] - zs[1]) < 0.01 and abs(zs[1] - zs[2]) < 0.01 and abs(zs[0] - (g + 40)) < 1, f'«низ к низу»: one height: {zs}')
    arrange('mirror_y')
    o2 = [thing(i)['origin'] for i in L]
    a2 = [vec(head(i).get('angles', '0 0 0')) for i in L]
    c = (min(p[1] for p in o) + max(p[1] for p in o)) / 2
    check(all(abs(o2[n][1] - (2 * c - o[n][1])) < 1 and abs(o2[n][0] - o[n][0]) < 0.01 for n in range(3)), f'«Зеркально по Y»: places mirrored: {o} → {o2}')
    check(all(a and abs(a[1] - 330) < 0.01 for a in a2), f'and facings: {a2}')
    print(ed.shot('4_things'))

    # 5. save, reopen, build
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(box(D)[0][0] == 756 and vec(head(door)['origin']) == o1 and head(door).get('spawnflags') == k1.get('spawnflags'), 'reopened: the mirrored door and its hinge')
    check([box(b)[0][0] for b in (A, Bk, C)] == [0, 216, 400], 'reopened: the spaced blocks')
    check(all(abs(thing(i)['origin'][1] - o2[n][1]) < 0.01 for n, i in enumerate(L)), 'reopened: the mirrored lights')
    ed.click('tool:Собрать', frames=10)
    wait(lambda: ed.rect('build:go'), 20)
    ed.click('build:mode:draft')
    ed.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 300:
        job = ed.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job.get("exit"), job.get("error"))}')
    bsps = sorted(glob.glob(W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bool(bsps), 'a BSP came out')
    if bsps:
        text = B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace').replace('\x1b', ',')
        r = [e for e in bsp_ents(text) if e.get('classname') == 'func_door_rotating']
        check(r and r[0].get('model', '').startswith('*') and vec(r[0].get('origin', '0 0 0')) == o1 and r[0].get('spawnflags') == k1.get('spawnflags'), f'BSP: the mirrored door with its hinge and turn: {r}')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
