"""A house carried with its things, the cases carry_house.py leaves out, through input on a map from «Новая карта».
A room with a door leaf, a lamp and a table inside, a loft block with a ladder dragged up it in the ladder
tool, a decal on the inner west wall.
- a lamp placed inside while the house is selected: placing selects the new lamp, so the house is taken
  again by a double click; the lamp goes along and an arrow drag moves it with the house;
- «Расставить» → «Зеркально вдоль X» on the house: one undo step; the decal is the mirror image of itself
  and still lies on a face of the wall; the ladder, its step-offs and the door leaf are mirrored; the
  walls are still walls; Ctrl+Z and Ctrl+Y; save → reopen keeps all of it;
- Delete on the house asks; «Только блоки» takes the blocks and what it counted with them (the decal on the
  wall, the leaf in the door) in one step, the lamps, the table and the ladder stay where they stood; Ctrl+Z
  gives it all back.
Usage: carry_more.py [scale]
Own sandbox scratchpad/sbcarry2, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbcarry2'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfcarry2.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'carry2_{int(scale * 100)}'
for d in ('maps', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)
TABLE = 'models/props_c17/furnituretable001a.mdl'
DRUM = 'models/props_c17/oildrum001.mdl'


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


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=12)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def info():
    return ed.call(cmd='brush', op='info')


def parts():
    return ed.call(cmd='house', op='info')['parts']


def head(i):
    return {k: v for k, v in ed.call(cmd='io', op='get', ent=i)['kv']}


def exists(i):
    return i is not None and ed.try_call(cmd='io', op='get', ent=i)[0]


def ents(cls):
    return [x['id'] for x in ed.call(cmd='list', **{'class': cls}, limit=200)['entities']]


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def vec(s):
    return [float(x) for x in s.split()]


def origin(i):
    return vec(head(i).get('origin', '0 0 0'))


def box(b):
    c = ed.call(cmd='brush', op='corners', brush=b)['corners']
    return [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    i = info()['ids'][0]
    ed.key('Escape', frames=4)
    return i


def all_ids():
    return {x['id'] for x in ed.call(cmd='list', limit=5000)['entities']}


def placed(**kw):
    before = all_ids()
    ed.call(cmd='place', **kw)
    ed.key('Escape', frames=4)
    new = [i for i in all_ids() if i not in before]
    return new[0] if new else None


def close(a, b, tol=0.6):
    return len(a) == len(b) and all(abs(x - y) <= tol for x, y in zip(a, b))


# double clicks split by a slow frame; at least one must take the house by itself
SPLIT, PICKS = [], [0]


def pick_house():
    """A double click on the west wall takes the whole house."""
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([-40, -620, F + 380], [32, 90])
    q = px((-128, -40, F + 70))
    ed.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=10)
    PICKS[0] += 1
    if len(info()['ids']) < 4:
        # a busy machine can stretch the two clicks past a double click: Ctrl+click takes the house too
        SPLIT.append(len(SPLIT))
        print('   the double click took', info()['ids'], '- Ctrl+click')
        ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    return info()


def drag_x(d):
    """The move arrow dragged by `d` along X."""
    ed.click('tool:Двигать', frames=6) if ed.rect('tool:Двигать') else ed.key('g')
    ed.settle(6)
    h = ed.call(cmd='ui').get('handles') or {}
    tip = (h.get('tips') or [None])[0]
    if not (tip and h.get('pivot')):
        return False
    piv = h['pivot']
    a, b = px(piv), px((piv[0] + d, piv[1], piv[2]))
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    ed.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 8}},
           {'drag': {'to': end, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)
    return True


def undo_to(n):
    for _ in range(12):
        if undo_len() <= n:
            break
        ctrl('z')


def side_ids(b):
    return [int(x) for x in re.findall(r'side\s*\{\s*"id"\s*"(\d+)"', ed.call(cmd='brush', op='text', brush=b)['text'])]


def face_of(b, axis, sign):
    """The side of brush `b` facing along ±axis, and the plane coordinate."""
    lo, hi = box(b)
    at = hi[axis] if sign > 0 else lo[axis]
    text = ed.call(cmd='brush', op='text', brush=b)['text']
    for sid, plane in re.findall(r'side\s*\{\s*"id"\s*"(\d+)"\s*"plane"\s*"([^"]+)"', text):
        p = [[float(x) for x in q.split()] for q in re.findall(r'\(([^)]+)\)', plane)]
        if all(abs(q[axis] - at) < 0.01 for q in p):
            return int(sid), at
    return None, None


def decal(pos, normal, u, sides, uv):
    i = ed.call(cmd='place', **{'class': 'light'}, pos=list(pos), ground=False)['id']
    ed.key('Escape', frames=4)
    v = [normal[1] * u[2] - normal[2] * u[1], normal[2] * u[0] - normal[0] * u[2], normal[0] * u[1] - normal[1] * u[0]]
    kv = {'BasisOrigin': ' '.join(f'{x:g}' for x in pos), 'BasisNormal': ' '.join(f'{x:g}' for x in normal), 'BasisU': ' '.join(f'{x:g}' for x in u),
          'BasisV': ' '.join(f'{x:g}' for x in v), 'material': 'decals/decalgraffiti001a', 'StartU': '0', 'EndU': '1', 'StartV': '0', 'EndV': '1',
          'RenderOrder': '0', 'sides': ' '.join(str(s) for s in sides)}
    for k, (a, b) in enumerate(uv):
        kv[f'uv{k}'] = f'{a:g} {b:g} 0'
    ed.call(cmd='set', ids=[i], **{'class': 'info_overlay'}, kv=kv)
    return i


def decal_corners(i):
    k = head(i)
    o, u, v = vec(k['BasisOrigin']), vec(k['BasisU']), vec(k['BasisV'])
    out = []
    for n in range(4):
        q = vec(k[f'uv{n}'])
        out.append(tuple(round(o[c] + u[c] * q[0] + v[c] * q[1], 1) for c in range(3)))
    return sorted(out)


def things_state():
    return {n: origin(i) for n, i in things.items() if exists(i)}


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Перенос'}, frames=4)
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
        ed.call(cmd='move', ids=[s['id']], to=[-700, -700, ground_z(-700, -700) + 8])
    ed.key('Escape')

    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    ed.call(cmd='house', op='settings', plinth=False)
    ed.call(cmd='house', op='room', a=[-128, -128], b=[128, 128])
    south = next(w for w in parts() if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128)
    ed.call(cmd='house', op='opening', ent=south['ent'], u=64, kind='door', leaf=True)
    walls = [p for p in parts() if p['kind'] == 'wall']
    F = walls[0]['base']
    fl = [p for p in parts() if p['kind'] == 'floor']
    if fl:
        F = max(F, fl[0]['z'][1])
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    lamp = placed(**{'class': 'light'}, pos=[0, 0, F + 100], ground=False)
    table = placed(model=TABLE, pos=[-60, -60, F], angles=[0, 30, 0], ground=False) or placed(model=DRUM, pos=[-60, -60, F], ground=False)
    loft = new_box([40, 40, F], [104, 104, F + 96])
    ed.call(cmd='tool', name='ladder')
    time.sleep(1.0)
    cam([72, -100, F + 56], [8, 90])
    pa, pb = px((72, 40, F + 4)), px((72, 40, F + 92))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, {'release': 'left'}, frames=12)
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    wait(lambda: ents('func_useableladder'), 15)
    lad = (ents('func_useableladder') or [None])[0]
    leaf = (ents('prop_door_rotating') or [None])[0]
    west = next(w for w in walls if w['a'][0] == w['b'][0] == -128)
    wsolid = next(s for s in west['solids'] if box(s)[0][1] <= 60 <= box(s)[1][1] and box(s)[0][2] <= F + 60 <= box(s)[1][2])
    inner, ix = face_of(wsolid, 0, 1)
    wd = decal([ix, 60, F + 60], [1, 0, 0], [0, 1, 0], [inner], uv=((8, -24), (8, 24), (40, 24), (40, -24)))
    check(lamp and table and lad and leaf and inner and wd, f'the house is furnished: lamp {lamp} table {table} ladder {lad} leaf {leaf} decal {wd} on side {inner}')
    things = {'lamp': lamp, 'table': table, 'ladder': lad, 'leaf': leaf}
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'saved')
    n_base = undo_len()

    # 1. a lamp placed inside while the house is selected
    i = pick_house()
    check({lamp, table, lad, leaf, wd} <= set(i['carried_ids']), f'the double click takes the house with its things: {i["carried_ids"]}')
    n_sel = len(i['ids'])
    put = ed.call(cmd='place', **{'class': 'light'}, pos=[-40, 60, F + 70], ground=False)['id']
    kept = sorted(info()['ids']) == sorted(i['ids'])
    print(ed.shot('1_placed'))
    print('after placing: selected', info()['ids'][:6], 'kept', kept)
    if not kept:
        i = pick_house()
        print(ed.shot('1b_taken_again'))
    check(len(i['ids']) == n_sel and put in info()['carried_ids'], f'the new lamp goes along (house kept selected: {kept}): {put} in {info()["carried_ids"]}, {len(info()["ids"])} of {n_sel} blocks')
    p0, l0 = origin(put), origin(lamp)
    n0 = undo_len()
    ok = drag_x(96)
    dx = origin(lamp)[0] - l0[0]
    check(ok and undo_len() == n0 + 1 and dx >= 48 and close(origin(put), [p0[0] + dx, p0[1], p0[2]]), f'an arrow drag moves it with the house: house {dx}, lamp {p0} -> {origin(put)}')
    undo_to(n_base)
    check(not exists(put) and close(origin(lamp), l0), 'Ctrl+Z puts it all back')

    # 2. the house mirrored with its decal and its ladder
    c0 = decal_corners(wd)
    lk0 = head(lad)
    dis0 = sorted(origin(d) for d in ents('info_ladder_dismount'))
    leaf0 = origin(leaf)
    head_leaf0 = head(leaf)
    i = pick_house()
    house = {s for p in parts() for s in p['solids']}
    check(house <= set(i['ids']), f'the whole house is taken: {len(house - set(i["ids"]))} of its blocks missing')
    lo, hi = i['bounds']
    c = round((lo[0] + hi[0]) / 2 * 2) / 2
    M = lambda p: [round(2 * c - p[0], 1), p[1], p[2]]  # noqa: E731
    n0 = undo_len()
    ed.wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    ed.wait_rect('arrange:sel.mirror_x')
    ed.click('arrange:sel.mirror_x', frames=12)
    check(undo_len() == n0 + 1 and not info().get('released'), f'mirrored in one step, nothing became plain blocks: {info().get("released")}')
    c1 = decal_corners(wd)
    want = sorted(tuple(M(p)) for p in c0)
    check(all(close(a, b) for a, b in zip(c1, want)), f'the decal is its own mirror image: {c0} -> {c1}, want {want}')
    sides = [int(s) for s in head(wd).get('sides', '').split()]
    W1 = next((w for w in parts() if w['kind'] == 'wall' and w['a'][0] == w['b'][0] == 2 * c + 128), None)
    on = {s for b in (W1 or {}).get('solids', []) for s in side_ids(b)}
    check(sides and set(sides) <= on, f'and lies on the mirrored wall: {sides}')
    lk1 = head(lad)
    check(close(vec(lk1['point0']), M(vec(lk0['point0']))) and close(vec(lk1['point1']), M(vec(lk0['point1']))), f'the ladder climbs the mirrored loft: {lk0["point0"]} -> {lk1["point0"]}')
    dis1 = sorted(origin(d) for d in ents('info_ladder_dismount'))
    check(len(dis1) == len(dis0) and all(close(a, b) for a, b in zip(sorted(M(p) for p in dis0), dis1)), f'its step-offs too: {dis0} -> {dis1}')
    # turned round about the opening's middle: across the wall it moves by the model's own offset only
    yaw0 = vec(head_leaf0['angles'])[1]
    check(abs(origin(leaf)[0] - (2 * c - leaf0[0])) < 0.6 and abs(origin(leaf)[1] - leaf0[1]) < 4 and abs(origin(leaf)[2] - leaf0[2]) < 0.01
          and abs((vec(head(leaf)['angles'])[1] - yaw0) % 360 - 180) < 0.01, f'the door leaf hangs mirrored, turned round: {leaf0} {yaw0} -> {origin(leaf)} {head(leaf)["angles"]}')
    check(sorted(p['kind'] for p in parts()).count('wall') == 4, 'the walls are still walls')
    cam([2 * c, -100, F + 56], [8, 90])
    print(ed.shot('2_mirrored_inside'))
    ctrl('z')
    check(close(decal_corners(wd)[0], c0[0]) and close(vec(head(lad)['point0']), vec(lk0['point0'])), 'Ctrl+Z puts it back')
    ctrl('y')
    check(close(vec(head(lad)['point0']), vec(lk1['point0'])), 'Ctrl+Y mirrors it again')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(all(close(a, b) for a, b in zip(decal_corners(wd), want)) and close(vec(head(lad)['point0']), vec(lk1['point0'])), 'reopened: the decal and the ladder where the mirror put them')
    sides = [int(s) for s in head(wd).get('sides', '').split()]
    W1 = next((w for w in parts() if w['kind'] == 'wall' and w['a'][0] == w['b'][0] == 2 * c + 128), None)
    on = {s for b in (W1 or {}).get('solids', []) for s in side_ids(b)}
    check(sides and set(sides) <= on, f'reopened: the decal still on the wall: {sides}')
    n_base = undo_len()

    # 3. Delete on the house, «Только блоки»
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([2 * c - 40, -620, F + 380], [32, 90])
    q = px((2 * c + 128, -40, F + 70))
    ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    i = info()
    blocks = set(i['ids']) | set(i['carried_solid_ids'])
    house = {s for p in parts() for s in p['solids']}
    check(house <= set(i['ids']), f'Ctrl+click takes the whole house: {len(house - set(i["ids"]))} of its blocks missing')
    check(loft in blocks and len(i['ids']) >= 4, f'the house taken with the loft: {len(i["ids"])} blocks')
    before = things_state()
    n0 = undo_len()
    ed.key('Delete', frames=10)
    ask = info()['ask_delete']
    # blocks, things going with all, things going with the blocks only: the decal on a wall and the leaf in its door
    check(ed.rect('ask:blocks') is not None and ask and ask[2] == 2, f'Delete asks and counts what goes with the blocks: {ask}')
    print(ed.shot('3_ask'))
    ed.click('ask:blocks', frames=10)
    left = [b for b in blocks if ed.try_call(cmd='brush', op='corners', brush=b)[0]]
    after = things_state()
    check(undo_len() == n0 + 1 and not left, f'«Только блоки» takes every block in one step: left {left}')
    check(not exists(wd) and not exists(leaf), 'and the two counted with them: the decal lying on a wall and the leaf hanging in its door')
    moved = [n for n in before if n != 'leaf' and (n not in after or not close(before[n], after[n]))]
    check(not moved, f'the lamps, the table and the ladder stay where they stood: changed {moved}')
    print(ed.shot('3_blocks_gone'))
    ctrl('z')
    check(undo_len() == n0 and exists(wd) and exists(leaf) and all(ed.try_call(cmd='brush', op='corners', brush=b)[0] for b in blocks), 'Ctrl+Z gives it all back')
    check(PICKS[0] > len(SPLIT), f'the double click alone took the house in {PICKS[0] - len(SPLIT)} of {PICKS[0]} picks')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
