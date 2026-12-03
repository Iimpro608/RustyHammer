"""The plinth is a block like any other, and so is a block of many pieces; by real input on the sbhouse test map:
- «Строить» → «Править» on the plinth under a wall, «Убрать»: the plinth goes, the wall reaches down to where
  the plinth's bottom was, one undo step;
- «Лифт» on that plinth: refused with the reason by the pointer (the wall stands on it), nothing changes;
  «Лифт» on a slab standing on a room's plinth: a lift that goes up its full way from the plinth top;
- «Проём» over the plinth top inside a room without a floor: a hatch through the plinth, rebuilt by its recipe;
  the saved map compiles with vbsp++ (h_vbsp.py);
- «Ширина» on the card of a block by outline (L), a pipe, a dome and a wall with a door: the whole thing scales
  round its own box, every piece with it, in one undo step; the outline and the pipe stay what they are, the
  dome (stretched one way it is no longer round) and the built wall become plain blocks.
Each change is saved, then taken back with one Ctrl+Z and saved again: the file is the same byte for byte.
Frames: sbhouse/shots/same_plinth_*.png
usage: same_plinth.py [scale]"""
import math, os, re, shutil, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'same_plinth'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
UPM = 52.4934
ed = None


def rround(x):
    # as Rust rounds: half away from zero
    return math.copysign(math.floor(abs(x) + 0.5), x)


def info():
    return ed.house(op='info')


def of(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def esc():
    ed.inp({'key': 'Escape'}, frames=4)


def undo_n():
    return ed.call(cmd='status')['undo']


def wait(cond, secs=6.0):
    t0 = time.time()
    while time.time() - t0 < secs:
        try:
            if cond():
                return True
        except RuntimeError:
            pass
        time.sleep(0.15)
    return bool(cond())


def ui():
    return ed.ui() or {}


def rects():
    return ui().get('rects') or {}


def save():
    ctrl('s')
    wait(lambda: not ed.call(cmd='status')['unsaved'], 60)
    time.sleep(0.5)
    return open(MAP, 'rb').read()


def snapshot(name):
    """The map as it is now, written to a file of its own: a save in place would make the editor read the
    file again, and a step that took a whole entity away no longer goes back over that."""
    p = f'{W}/maps/{tag}_{name}.vmf'
    if os.path.exists(p):
        os.remove(p)
    ed.call(cmd='save', path=p)
    return p, open(p, 'rb').read()


def hover(p3):
    q = px(p3)[0]
    ed.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 2}, {'move': q}, {'wait': 4}, frames=6)
    return q


def click3(p3, mod=None):
    hover(p3)
    if mod:
        ed.inp({'key_down': mod}, {'click': 'left'}, {'key_up': mod}, frames=8)
    else:
        ed.inp({'click': 'left'}, frames=8)
    ed.settle(6)


def cclick(name, frames=8):
    """A button of the side card, scrolled into the card's view first."""
    if not wait(lambda: name in rects(), 4):
        raise RuntimeError(f'no {name} on the card')
    for _ in range(30):
        rs = rects()
        r, w = rs.get(name), rs.get('card:view') or rs.get('build:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wait': 2}, {'wheel': 2 if up else -2}, frames=6)
    r = rects()[name]
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)
    return r


def type_into(mark, value):
    cclick(mark, frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'}, frames=8)


def select_tool():
    esc()
    esc()
    ed.call(cmd='tool', name='select')
    ed.settle(3)


def build_tool(seg):
    select_tool()
    if ed.rect('tool:Стена') is None:
        ed.click('group:build')
    ed.click('tool:Стена')
    ed.click(seg)


def binfo():
    return ed.call(cmd='brush', op='info')


def boxes(ids):
    """Each brush's box, measured one by one."""
    out = []
    for i in ids:
        ed.call(cmd='brush', op='select', ids=[i])
        b = binfo()['bounds']
        out.append((tuple(b[0]), tuple(b[1])))
    ed.call(cmd='brush', op='clear')
    return out


def union(bs):
    return ([min(b[0][k] for b in bs) for k in range(3)], [max(b[1][k] for b in bs) for k in range(3)])


def mapper(lo, hi, size):
    lo2 = [rround((lo[0] + hi[0]) / 2 - size[0] / 2), rround((lo[1] + hi[1]) / 2 - size[1] / 2), lo[2]]
    k = [size[i] / (hi[i] - lo[i]) for i in range(3)]
    return lambda p: tuple(lo2[i] + (p[i] - lo[i]) * k[i] for i in range(3))


def off_by(old, new, m):
    """How far the pieces' boxes stand from the old ones scaled, at worst."""
    want = [m(a) + m(b) for a, b in old]
    got = [tuple(a) + tuple(b) for a, b in new]
    if len(want) != len(got):
        return math.inf
    worst = 0.0
    for w in want:
        # each scaled box against the nearest new one, which is then taken
        d, i = min((max(abs(x - y) for x, y in zip(w, g)), i) for i, g in enumerate(got))
        worst = max(worst, d)
        got.pop(i)
    return worst


def matched(old, new, m, tol=0.05):
    return off_by(old, new, m) < tol


def head_of(brush):
    o = ed.call(cmd='mech', op='owner', brush=brush)
    return o, ({k: v for k, v in ed.call(cmd='io', op='get', ent=o['id'])['kv']} if o.get('id') else {})


def undo_same(text_a, what, n0):
    n = undo_n()
    if n <= n0:
        check(False, f'{what}: no step to take back')
        return
    # a save still finishing keeps the keys for a moment: pressed again until the step goes
    for _ in range(3):
        ctrl('z')
        if wait(lambda: undo_n() < n, 3):
            break
    print(f'      {what}: undo steps {n0} -> {n} -> {undo_n()}')
    text_b = save()
    check(text_b == text_a, f'{what}: one Ctrl+Z and a save give the map back byte for byte ({len(text_a)} / {len(text_b)})')


try:
    ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)

    # ---------------------------------------------------------------- 1. «Убрать» on the plinth
    build_tool('seg:Стена')
    ed.house(op='settings', plinth=True)
    ed.house(op='wall', a=[-728, 6], b=[-472, 6])
    pl = of('found')
    wall = of('wall')[0]
    check(len(pl) == 1 and wall['base'] == pl[0]['z'][1], f'a wall on its plinth strip: {[p["z"] for p in pl]}, base {wall["base"]}')
    z0 = pl[0]['z'][0]
    text_a = save()
    build_tool('seg:Править')
    cam([-600, -560, 190], [12, 90])
    ys = [q[1] for q in pl[0]['poly']]
    front = (-600, min(ys) - 0.5, (max(pl[0]['z'][0], 0) + pl[0]['z'][1]) / 2)
    click3(front)
    s = info().get('sel') or {}
    check(s.get('view') == 'found', f'a click on its front picks the plinth: {s}')
    ed.shot('1_picked')
    n0 = undo_n()
    ed.click('build:edit_delete', frames=10)
    wait(lambda: undo_n() > n0, 4)
    w1 = of('wall')
    check(undo_n() == n0 + 1 and not of('found'), f'«Убрать»: the plinth is gone in one undo step (steps {n0} -> {undo_n()}, plinths {len(of("found"))})')
    check(len(w1) == 1 and w1[0]['bottom'] == z0 and w1[0]['base'] == wall['base'] and w1[0]['top'] == wall['top'],
          f'the wall stays and reaches down to where the plinth reached: bottom {w1 and w1[0]["bottom"]} (plinth bottom {z0})')
    cam([-600, -560, 190], [12, 90])
    ed.shot('1_removed')
    _, text_c = snapshot('removed')
    solids = lambda t: len(re.findall(rb'(?m)^\s*solid\s*$', t))
    check(solids(text_c) == solids(text_a) - 1, f'written out: one block less ({solids(text_a)} -> {solids(text_c)})')
    undo_same(text_a, 'plinth removed', n0)
    check(len(of('found')) == 1, 'and the plinth is back')
    if not of('found'):
        raise SystemExit('the plinth is lost: the rest cannot run')

    # ---------------------------------------------------------------- 2. «Лифт» on the plinth
    select_tool()
    cam([-600, -560, 190], [12, 90])
    click3(front)
    pid = of('found')[0]
    ids = binfo()['ids']
    check(bool(ids) and wait(lambda: 'mech:make:lift' in rects(), 3), f'«Выбор» picks the plinth, the card offers «Лифт»: {ids}')
    n0 = undo_n()
    r = cclick('mech:make:lift', frames=10)
    wait(lambda: (ui().get('mode_note') or {}).get('text'), 3)
    note = ui().get('mode_note') or {}
    ed.shot('2_lift_refused')
    at = note.get('at')
    near = at is not None and abs(at[1] - (r[1] + r[3]) / 2) < 60
    check(undo_n() == n0 and 'стоит' in (note.get('text') or ''), f'«Лифт» on the plinth under a wall: refused, the reason said: «{note.get("text")}»')
    check(near, f'the words stand by the pointer: note at {at}, button at {r}')
    check(open(MAP, 'rb').read() == text_a and not ed.call(cmd='status')['unsaved'], 'nothing changed')

    # a slab standing on a room's plinth: the lift works there
    build_tool('seg:Комната')
    ed.house(op='settings', plinth=True)
    ed.house(op='room', a=[-1200, 300], b=[-800, 620], floor=False, ceiling=False)
    rp = [p for p in of('found') if min(q[0] for q in p['poly']) < -1000]
    check(len(rp) == 1, f'the room stands on a plinth: {len(rp)}')
    top = rp[0]['z'][1]
    select_tool()
    ed.call(cmd='brush', op='box', lo=[-1032, 380, top], hi=[-968, 444, top + 8])
    plat = binfo()['ids'][0]
    ed.call(cmd='brush', op='clear')
    text_a = save()
    cam([-1000, 150, 420], [45, 90])
    click3((-1000, 412, top + 8.5))
    check(binfo()['ids'] == [plat], f'a click picks the slab on the plinth: {binfo()["ids"]}')
    n0 = undo_n()
    cclick('mech:make:lift', frames=10)
    wait(lambda: undo_n() > n0, 4)
    # the platform's brush comes back under a new id in its new entity
    o, k = head_of(binfo()['ids'][0]) if binfo()['ids'] else ({}, {})
    span = 8 - 2
    up = span - float(k.get('lip', 0)) if k else None
    check(o.get('class') == 'func_door' and k.get('rh_mech') == 'lift' and up == 128, f'«Лифт» on the plinth top: a lift going up 128 from it: {o.get("class")}, way {up}')
    inc = ed.call(cmd='mech', op='links', ent=o['id'])['incoming'] if o.get('id') else []
    check(len(inc) == 2 and all(x['event'] == 'OnPressed' and x['input'] == 'Toggle' for x in inc), f'with its two buttons sending it: {len(inc)}')
    ed.shot('2_lift_made')
    undo_same(text_a, 'lift', n0)

    # ---------------------------------------------------------------- 3. a hatch in the plinth
    rp = [p for p in of('found') if min(q[0] for q in p['poly']) < -1000][0]
    h0 = len(rp['holes'])
    build_tool('seg:Проём')
    ed.click('build:op:door')
    cam([-1000, 150, 420], [45, 90])
    spot = (-1100, 520, top + 0.5)
    hover(spot)
    hint = info().get('hint') or ''
    ed.shot('3_hatch_aim')
    n0 = undo_n()
    ed.inp({'click': 'left'}, frames=12)
    wait(lambda: undo_n() > n0, 4)
    rp1 = [p for p in of('found') if min(q[0] for q in p['poly']) < -1000]
    holes = rp1[0]['holes'] if rp1 else []
    mid = [sum(q[k] for q in holes[-1]) / len(holes[-1]) for k in (0, 1)] if holes else None
    inside = mid is not None and abs(mid[0] - spot[0]) < 40 and abs(mid[1] - spot[1]) < 60
    check(undo_n() == n0 + 1 and len(holes) == h0 + 1 and inside, f'«Проём» over the plinth top: a hatch in it, one undo step (hint «{hint}», holes {holes})')
    check(rp1 and rp1[0]['brushes'] > rp['brushes'], f'the plinth is written again round the hole: {rp["brushes"]} -> {rp1 and rp1[0]["brushes"]} pieces')
    cam([-1100, 380, 260], [55, 90])
    ed.shot('3_hatch')
    vb, _ = snapshot('hatch')
    rc = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), vb], capture_output=True, text=True, encoding='utf-8', errors='replace')
    tail = '\n'.join(rc.stdout.strip().splitlines()[-4:])
    check(rc.returncode == 0, f'the map with the hatch compiles clean with vbsp++: exit {rc.returncode}\n{tail}')
    undo_same(text_a, 'hatch', n0)

    # ---------------------------------------------------------------- 4. «Ширина» of a block of many pieces
    def width_case(name, ids, aim, cam_at, want_kept, add=26):
        select_tool()
        cam(*cam_at)
        old = boxes(ids)
        lo, hi = union(old)
        text_a = save()
        click3(aim)
        got = sorted(binfo()['ids'])
        if got != sorted(ids):
            # Ctrl and a click: the whole of a built part
            click3(aim, 'Control')
            got = sorted(binfo()['ids'])
        check(got == sorted(ids), f'{name}: a click takes all its pieces: {len(got)} of {len(ids)}')
        has_w = wait(lambda: 'brush:width' in rects(), 3)
        check(has_w, f'{name}: the card has «Ширина»')
        if not has_w:
            ed.shot(f'4_{name}_card')
            return
        w0 = hi[0] - lo[0]
        metres = f'{(w0 + add) / UPM:.2f}'
        asked = rround(rround(float(metres) * UPM))
        n0 = undo_n()
        type_into('brush:width', metres)
        wait(lambda: undo_n() > n0, 5)
        ed.shot(f'4_{name}')
        now = sorted(binfo()['ids'])
        new = boxes(now)
        lo1, hi1 = union(new)
        m = mapper(lo, hi, [asked, hi[1] - lo[1], hi[2] - lo[2]])
        check(undo_n() == n0 + 1 and abs((hi1[0] - lo1[0]) - asked) < 0.6 and abs((hi1[1] - lo1[1]) - (hi[1] - lo[1])) < 0.6 and abs((hi1[2] - lo1[2]) - (hi[2] - lo[2])) < 0.6
              and abs((lo1[0] + hi1[0]) - (lo[0] + hi[0])) < 1.5 and abs(lo1[2] - lo[2]) < 0.01,
              f'{name}: one undo step, the whole of it {w0:.0f} -> {hi1[0] - lo1[0]:.0f} wide (asked {asked:.0f}), depth, height, middle and bottom kept')
        if want_kept == 'plain':
            # a dome's tiles have corners off whole units, measured through their planes: a quarter unit
            check(matched(old, new, m, 0.25), f'{name}: every piece scaled with it ({len(old)} -> {len(new)} pieces, off by {off_by(old, new, m):.4f} at worst)')
        else:
            print(f'      {name}: pieces {len(old)} -> {len(new)}, off the scaled boxes by {off_by(old, new, m):.3f} at worst (rebuilt from its numbers)')
        key = {'outline': '"rh_outline"', 'round': '"rh_round"'}.get(want_kept)
        if key:
            o, k = head_of(now[0])
            v = k.get(key.strip('"'), '')
            check(v and v != 'plain', f'{name}: stays what it is, its own numbers rebuilt it ({key} {v[:40]}…)')
            mark = 'brush:outline_edit' if want_kept == 'outline' else 'brush:round_sides:12'
            click3(aim)
            check(wait(lambda: mark in rects(), 3), f'{name}: its card still offers {mark}')
        else:
            o, k = head_of(now[0])
            plain = all(k.get(x, 'plain') == 'plain' for x in ('rh_outline', 'rh_round')) and 'rh_part' not in k
            check(plain, f'{name}: became plain blocks in the same step: {[(x, k.get(x)) for x in ("rh_outline", "rh_round", "rh_part")]}')
        undo_same(text_a, name, n0)

    select_tool()
    pts = [[-728, -1000, 0], [-472, -1000, 0], [-472, -936, 0], [-600, -936, 0], [-600, -808, 0], [-728, -808, 0]]
    outline = ed.call(cmd='brush', op='outline', **{'from': pts}, dist=136)['created']
    pipe = ed.call(cmd='brush', op='round', lo=[-400, -1000, 0], hi=[-200, -800, 136], shape='pipe')['created']
    dome = ed.call(cmd='brush', op='round', lo=[-120, -1000, 0], hi=[80, -800, 0], shape='dome', dist=100)['created']
    ed.call(cmd='brush', op='clear')
    build_tool('seg:Стена')
    ed.house(op='settings', plinth=False)
    we = ed.house(op='wall', a=[200, -900], b=[456, -900])['ent']
    ed.house(op='opening', ent=we, u=128.0, kind='door')
    wpart = next(p for p in of('wall') if p['ent'] == we or p['a'] == [200, -900])
    view = ([-200, -1700, 300], [14, 90])
    width_case('outline', outline, (-660, -1000.5, 60), view, 'outline')
    width_case('pipe', pipe, (-300, -1000.5, 60), view, 'round')
    width_case('dome', dome, (-20, -1001, 15), view, 'plain')
    wpart = next(p for p in of('wall') if p['a'][1] == -900)
    width_case('wall', wpart['solids'], (220, -906.5, 100), ([300, -1500, 200], [10, 90]), 'plain')
finally:
    if ed:
        ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
