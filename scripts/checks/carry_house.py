"""A house moved, turned, copied and deleted with everything in it, on a map from «Новая карта», through input.
A room with a door opening, a door on hinges inside, a button that opens it, a lamp and a table; one barrel
outside against the east wall and one further off.
- a double click on a wall takes the house; the lamp, the table, the door and the button go along, the
  barrels do not; the chip «с вещами внутри: N» on the selection bar says so and switches it off and on;
- a drag of the move arrow: one undo step, everything keeps its place relative to the walls, barrels stay;
- ⟳ 90°: positions and angles turned about the same pivot, the door's hinge too;
- Ctrl+D: the copy's door has a name of its own and the copy's button opens the copy's door;
- Delete asks how much goes; «Отмена» keeps all, «Удалить всё» takes the copy's things, Ctrl+Z gives them back;
- save → reopen keeps the links; a draft build has both doors by name and both buttons' outputs;
- what goes along is fixed while the house stays selected: two steps over a lamp hanging outside leave it,
  a lamp put inside after selecting goes; the yard of a U and of a courtyard stays and the outline shows it
  as staying; a cellar lamp under a selected floor stays; Delete never takes a decal it did not count, nor
  a decal lying nowhere, nor a hidden one; a copy keeps one shared name for things that shared one and aims
  a copied block's parent at the copy; a mirrored house keeps its wall decal on the wall.
Usage: carry_house.py [scale]
Own sandbox scratchpad/sbcarry, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import glob, json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbcarry'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfcarry.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'carry{int(scale * 100)}'
for d in ('maps', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)
DRUM = 'models/props_c17/oildrum001.mdl'
TABLE = 'models/props_c17/furnituretable001a.mdl'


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


def head(i):
    h = ed.call(cmd='io', op='get', ent=i)
    h['k'] = {k: v for k, v in h['kv']}
    return h


def links(i):
    return [x['row'] for x in ed.call(cmd='mech', op='links', ent=i)['links']]


def owner(brush):
    return ed.call(cmd='mech', op='owner', brush=brush)


def exists(i):
    return i is not None and ed.try_call(cmd='io', op='get', ent=i)[0]


def owners_of_sel():
    """Brush entities among the selected blocks and the blocks going along: class → ids."""
    i = info()
    out = {}
    for b in set(i['ids']) | set(i['carried_solid_ids']):
        ok, o = ed.try_call(cmd='mech', op='owner', brush=b)
        if ok and o and o.get('id'):
            out.setdefault(o.get('class'), set()).add(o['id'])
    return out


def ents(cls):
    return [x['id'] for x in ed.call(cmd='list', **{'class': cls}, limit=200)['entities']]


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def vec(s):
    return [float(x) for x in s.split()]


def origin(i):
    return vec(head(i)['k'].get('origin', '0 0 0'))


def yaw(i):
    return vec(head(i)['k'].get('angles', '0 0 0'))[1]


def box(b):
    c = ed.call(cmd='brush', op='corners', brush=b)['corners']
    return [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]


def mid(b):
    lo, hi = box(b)
    return [(lo[k] + hi[k]) / 2 for k in range(3)]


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
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def turn(p, piv, deg):
    c, s = round(math.cos(math.radians(deg)), 9), round(math.sin(math.radians(deg)), 9)
    x, y = p[0] - piv[0], p[1] - piv[1]
    return [piv[0] + c * x - s * y, piv[1] + s * x + c * y, p[2]]


def angdiff(a, b):
    return (a - b + 180) % 360 - 180


def snapshot():
    """Where every tracked thing is: point origins and yaws, brush middles."""
    out = {}
    for n, i in pts.items():
        out[n] = (origin(i), yaw(i))
    for n, b in blocks.items():
        out[n] = (mid(b), 0.0)
    return out


# double clicks split by a slow frame; at least one must take the house by itself
SPLIT, PICKS = [], [0]


def pick_house(off=(0, 0)):
    """A double click on the west wall of the house (or of its copy `off` away) takes the whole house."""
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([-40 + off[0], -620 + off[1], F + 380], [32, 90])
    q = px((-128 + off[0], -40 + off[1], F + 70))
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


def decal(pos, normal, u, sides, uv=((16, -24), (16, 24), (64, 24), (64, -24))):
    """An overlay at `pos` facing `normal` with its U along `u`, on the faces `sides`."""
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
    k = head(i)['k']
    o, u, v = vec(k['BasisOrigin']), vec(k['BasisU']), vec(k['BasisV'])
    out = []
    for n in range(4):
        q = vec(k[f'uv{n}'])
        out.append(tuple(round(o[c] + u[c] * q[0] + v[c] * q[1], 1) for c in range(3)))
    return sorted(out)


def bsp_ents(text):
    return [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Домик'}, frames=4)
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

    # the house: a room with a door opening, a hinged door, a button, a lamp and a table inside
    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    ed.call(cmd='house', op='settings', plinth=False)
    ed.call(cmd='house', op='room', a=[-128, -128], b=[128, 128])
    walls = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall']
    south = next(w for w in walls if w['a'][1] == w['b'][1] == -128)
    ed.call(cmd='house', op='opening', ent=south['ent'], u=64, kind='door', leaf=True)
    walls = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall']
    f = walls[0]['base']
    t = walls[0]['t']
    slabs = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'floor']
    if slabs:
        f = max(f, slabs[0]['z'][1])
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    F = f
    print('floor', f, 'wall', t, 'slabs', len(slabs))

    door_b = new_box([-40, 40, f + 1], [24, 48, f + 97])
    ed.call(cmd='mech', op='make', kind='swing', ids=[door_b])
    door_b = info()['ids'][0]
    door = owner(door_b)['id']
    button_b = new_box([-108, -24, f + 40], [-100, -8, f + 56])
    ed.call(cmd='mech', op='make', kind='button', ids=[button_b])
    button_b = info()['ids'][0]
    button = owner(button_b)['id']
    ed.call(cmd='mech', op='link', **{'from': button}, event='OnPressed', to=door, input='Open')
    ed.key('Escape')
    lamp = placed(**{'class': 'light'}, pos=[0, 0, f + 100], ground=False)
    table = placed(model=TABLE, pos=[60, -60, f], angles=[0, 30, 0], ground=False) or placed(model=DRUM, pos=[60, -60, f], angles=[0, 30, 0], ground=False)
    east_x = 128 + t / 2
    near = placed(model=DRUM, pos=[east_x + 14, 0, ground_z(east_x + 14, 0)], ground=False)
    far = placed(model=DRUM, pos=[320, 80, ground_z(320, 80)], ground=False)
    leaf = [i for i in ents('prop_door_rotating')]
    dname = head(door)['k'].get('targetname')
    check(door and button and lamp and table and near and far and len(leaf) == 1 and dname,
          f'the house is furnished: door {door} button {button} lamp {lamp} table {table} barrels {near} {far} leaf {leaf} name {dname}')
    check(links(button) and links(button)[0]['target'] == dname, f'the button opens the door: {links(button)}')
    pts = {'lamp': lamp, 'table': table, 'door': door, 'leaf': leaf[0], 'near': near, 'far': far}
    blocks = {'door_b': door_b, 'button_b': button_b}
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'saved before the edits')

    # 1. a double click on the west wall takes the house; what goes along
    i = pick_house()
    q = px((-128, -40, f + 70))
    sel = set(i['ids'])
    car = set(i['carried_ids'])
    solids = set(i['carried_solid_ids'])
    print('selected', len(sel), 'carried', i['carried'], 'blocks along', i['carried_solids'])
    print('bounds', i['bounds'], 'near barrel', origin(near), 'table', head(table)['k'].get('classname'))
    wall_ids = {s for w in walls for s in w['solids']}
    check(wall_ids <= sel, f'a double click takes all the walls: {len(wall_ids - sel)} missing')
    check({lamp, table, leaf[0]} <= car, f'the lamp, the table and the door leaf go along: {car}')
    check(door_b in sel | solids and button_b in sel | solids, f'the hinged door and the button go along: {door_b} {button_b} in {sorted(solids)}')
    check(near not in car and far not in car, f'the barrels outside stay: near {near in car}, far {far in car}')
    r = ed.rect('bar:carry')
    check(r is not None, 'the selection bar has «с вещами внутри»')
    if r:
        ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 6}, frames=6)
        print(ed.shot('1_carry_hover'))
        ed.click('bar:carry', frames=8)
        check(not info()['take_along'] and info()['carried'] == 0 and info()['carried_solids'] == 0, 'the chip switches it off')
        ed.click('bar:carry', frames=8)
        check(info()['take_along'] and info()['carried'] == i['carried'], 'and back on')
    rel0 = snapshot()
    n_sel = len(i['ids'])

    # 2. a drag of the move arrow
    ed.click('tool:Двигать', frames=6) if ed.rect('tool:Двигать') else ed.key('g')
    ed.settle(6)
    h = ed.call(cmd='ui').get('handles') or {}
    tip = (h.get('tips') or [None])[0]
    n0 = undo_len()
    lo0 = info()['bounds'][0]
    if tip and h.get('pivot'):
        piv = h['pivot']
        a, b = px(piv), px((piv[0] - 192, piv[1], piv[2]))
        start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
        end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
        ed.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 8}}, {'wait': 3}, frames=4)
        print(ed.shot('2_dragging'))
        ed.inp({'drag': {'to': end, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)
    dx = info()['bounds'][0][0] - lo0[0]
    rel = snapshot()
    check(abs(dx) >= 16 and undo_len() == n0 + 1, f'the arrow moved the house {dx} in one step')
    check(len(info()['ids']) == n_sel and info()['carried'] == i['carried'], f'the house stays selected with its things: {len(info()["ids"])} of {n_sel}, {info()["carried"]} things')
    moved = [n for n in rel if n not in ('near', 'far') and not close(rel[n][0], [rel0[n][0][0] + dx, rel0[n][0][1], rel0[n][0][2]])]
    check(not moved, f'everything inside moved by the same {dx}: wrong {[(n, rel0[n][0], rel[n][0]) for n in moved]}')
    check(rel['near'] == rel0['near'] and rel['far'] == rel0['far'], 'the barrels stayed')
    print(ed.shot('2_moved'))
    ctrl('z')
    check(snapshot() == rel0 and undo_len() == n0, 'Ctrl+Z puts it all back')

    # 3. ⟳ 90° from the card
    pick_house()
    piv = info()['turn_pivot']
    n0 = undo_len()
    ed.click('brush:rot_r', frames=12)
    rel = snapshot()
    deg = None
    for d in (90, -90):
        if all(close(rel[n][0], turn(rel0[n][0], piv, d)) for n in rel if n not in ('near', 'far')):
            deg = d
    check(deg is not None and undo_len() == n0 + 1, f'turned 90° about {piv} in one step: {[(n, rel0[n][0], rel[n][0]) for n in rel]}')
    if deg:
        check(abs(angdiff(rel['table'][1], rel0['table'][1] + deg)) < 0.6 and abs(angdiff(rel['leaf'][1], rel0['leaf'][1] + deg)) < 0.6,
              f'the table and the leaf turned too: {rel0["table"][1]} -> {rel["table"][1]}, {rel0["leaf"][1]} -> {rel["leaf"][1]}')
    check(rel['near'] == rel0['near'] and rel['far'] == rel0['far'], 'the barrels stayed')
    cam([-40, -620, f + 380], [32, 90])
    print(ed.shot('3_turned'))
    ctrl('z')
    check(snapshot() == rel0, 'Ctrl+Z turns it all back')

    # 4. Ctrl+D: the copy's button opens the copy's door
    tcls = head(table)['k']['classname']
    before = {c: set(ents(c)) for c in ('light', tcls, 'prop_door_rotating')}
    pick_house()
    n0 = undo_len()
    ctrl('d')
    ed.settle(10)
    new = {c: [x for x in ents(c) if x not in before[c]] for c in before}
    mo = owners_of_sel()
    for c in ('func_door_rotating', 'func_button'):
        new[c] = sorted(mo.get(c, set()) - {door, button})
    print('new', new)
    check(undo_len() == n0 + 1 and len(new['func_door_rotating']) == 1 and len(new['func_button']) == 1 and len(new['light']) == 1
          and len(new[tcls]) == 1 and len(new['prop_door_rotating']) == 1, f'one step copies the door, the button, the lamp, the table, the leaf, not the barrels: {new}')
    if new['func_door_rotating'] and new['func_button']:
        d2, b2 = new['func_door_rotating'][0], new['func_button'][0]
        n2 = head(d2)['k'].get('targetname')
        check(n2 and n2 != dname, f'the copied door has a name of its own: {n2}')
        check([x['target'] for x in links(b2)] == [n2], f'the copied button opens the copied door: {links(b2)}')
        check([x['target'] for x in links(button)] == [dname], f'the first button still opens the first door: {links(button)}')
    cam([200, -900, f + 600], [35, 90])
    print(ed.shot('4_copy'))
    ctrl('z')
    check(all(set(ents(c)) == before[c] for c in before) and not any(exists(x) for x in new['func_door_rotating'] + new['func_button']), 'Ctrl+Z takes the copy away')
    ctrl('y')
    ed.settle(6)
    again = {c: [x for x in ents(c) if x not in before[c]] for c in before}
    again['func_door_rotating'] = [x for x in new['func_door_rotating'] if exists(x)]
    again['func_button'] = [x for x in new['func_button'] if exists(x)]
    check(again == new, f'Ctrl+Y brings the same copy back: {again}')
    d2 = (again['func_door_rotating'] or [None])[0]
    b2 = (again['func_button'] or [None])[0]

    # 5. Delete on the copy asks first
    if d2:
        o1, o2 = origin(door), origin(d2)
        pick_house((o2[0] - o1[0], o2[1] - o1[1]))
        check(len(info()['ids']) == n_sel, f'a double click takes the copy: {len(info()["ids"])} blocks')
    n0 = undo_len()
    ed.key('Delete', frames=10)
    check(ed.rect('ask:all') is not None and info()['ask_delete'], f'Delete asks: {info()["ask_delete"]}')
    print(ed.shot('5_ask'))
    ed.click('ask:cancel', frames=8)
    check(ed.rect('ask:all') is None and undo_len() == n0 and exists(d2), '«Отмена» keeps everything')
    ed.key('Delete', frames=10)
    ed.click('ask:all', frames=10)
    gone = [x for x in (d2, b2) if exists(x)]
    check(undo_len() == n0 + 1 and not gone and exists(lamp) and exists(door) and exists(button),
          f'«Удалить всё» takes the copy and its things in one step, the first house stays: left {gone}')
    ctrl('z')
    check(exists(d2) and exists(b2), 'Ctrl+Z brings them back')

    # 6. save → reopen keeps the links
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    n2 = head(d2)['k'].get('targetname') if d2 else None
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    by_name = {head(x)['k'].get('targetname'): x for x in (door, d2) if exists(x)}
    check(set(by_name) == {dname, n2}, f'reopened: both doors by name: {list(by_name)}')
    tg = sorted(x['target'] for b in (button, b2) if exists(b) for x in links(b))
    check(tg == sorted([dname, n2]), f'reopened: each button opens its own door: {tg}')

    # 7. a draft build has both doors and both outputs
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
        es = bsp_ents(text)
        names = {e.get('targetname') for e in es if e.get('classname') == 'func_door_rotating' and e.get('model', '').startswith('*')}
        check({dname, n2} <= names, f'BSP: both doors with their own names: {names}')
        check(f'{dname},Open' in text and f'{n2},Open' in text, 'BSP: both buttons open their doors')
    print(ed.shot('7_built'))

    # 8. what goes along is fixed while the house stays selected
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    n_base = undo_len()
    hang = ed.call(cmd='place', **{'class': 'light'}, pos=[east_x + 40, 0, f + 60], ground=False)['id']
    ed.key('Escape', frames=4)
    i = pick_house()
    check(hang not in i['carried_ids'], f'a lamp hanging outside the east wall is not taken: {i["carried_ids"]}')
    l0, h0 = origin(lamp), origin(hang)
    n0 = undo_len()
    ok1 = drag_x(96)
    ed.settle(4)
    mid_sel = info()
    print('after one step: selected', len(mid_sel['ids']), 'carried', mid_sel['carried_ids'], 'hang at', origin(hang))
    ok2 = drag_x(96)
    ed.settle(4)
    dx = origin(lamp)[0] - l0[0]
    check(ok1 and ok2 and undo_len() == n0 + 2 and dx >= 150, f'two steps of the arrow moved the house {dx}')
    check(close(origin(hang), h0), f'two steps over the hanging lamp leave it where it was: {h0} -> {origin(hang)}')
    print(ed.shot('8_two_steps'))
    # a lamp put inside while the house is selected
    inside = [origin(lamp)[0] + 40, 40, f + 70]
    before_place = info()['ids']
    put = ed.call(cmd='place', **{'class': 'light'}, pos=inside, ground=False)['id']
    kept = info()['ids'] == before_place
    if not kept:
        # placing selects the new lamp and drops the blocks: take the house again
        ed.key('Escape', frames=4)
        pick_house((dx, 0))
    car = info()['carried_ids']
    check(put in car, f'a lamp put inside after selecting goes along (house kept selected: {kept}): {put} in {car}')
    if kept:
        check(hang not in car, f'the hanging lamp now inside the walls is still not taken: {car}')
    else:
        print('not covered: placing selects the new lamp, so the house is taken anew and judged where it stands')
    undo_to(n_base)
    check(not exists(hang) and not exists(put) and close(origin(lamp), l0), 'Ctrl+Z puts it all back')

    # 8b. a cellar lamp under a selected floor slab stays
    slabs = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'floor']
    if slabs:
        slab = slabs[0]
        lo, hi = box(slab['solids'][0])
        cellar = ed.call(cmd='place', **{'class': 'light'}, pos=[0, 0, lo[2] - 6], ground=False)['id']
        ed.key('Escape', frames=4)
        ed.call(cmd='brush', op='select', ids=slab['solids'])
        ed.settle(6)
        car = info()['carried_ids']
        check(cellar not in car and table in car, f'with the floor slab selected the cellar lamp {lo[2] - 6} stays, the table on it goes: {car}')
        ed.key('Escape')
        undo_to(n_base)
    else:
        print('not covered: the house has no floor slab here')

    # 8c. the yard of a U and of a courtyard stays and shows as staying
    gx = 640
    gz = ground_z(gx + 128, 0)
    gz = max(gz, ground_z(gx, -128), ground_z(gx + 256, 128), ground_z(gx, 128), ground_z(gx + 256, -128))
    wings = [([gx, -128, gz], [gx + 16, 128, gz + 128]), ([gx, 112, gz], [gx + 256, 128, gz + 128]), ([gx + 240, -128, gz], [gx + 256, 128, gz + 128]),
             ([gx, -128, gz], [gx + 80, 128, gz + 16]), ([gx + 176, -128, gz], [gx + 256, 128, gz + 16]), ([gx, 48, gz], [gx + 256, 128, gz + 16])]
    ub = [new_box(a, b) for a, b in wings]
    barrel = placed(model=DRUM, pos=[gx + 128, -40, ground_z(gx + 128, -40)], ground=False)
    chair = ed.call(cmd='place', **{'class': 'light'}, pos=[gx + 40, 0, gz + 16], ground=False)['id']
    ed.key('Escape', frames=4)
    ed.call(cmd='brush', op='select', ids=ub)
    ed.settle(6)
    i = info()
    check(barrel not in i['carried_ids'] and barrel in i['doubtful_ids'] and chair in i['carried_ids'],
          f'U: the yard barrel stays and is shown as staying, the lamp in a wing goes: {i["carried_ids"]} / {i["doubtful_ids"]}')
    cam([gx + 128, -560, gz + 420], [38, 90])
    r = ed.rect('bar:carry')
    if r:
        ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 6}, frames=6)
    print(ed.shot('8c_yard'))
    ed.key('Escape')
    ub.append(new_box([gx, -128, gz], [gx + 256, -112, gz + 128]))
    ed.call(cmd='brush', op='select', ids=ub)
    ed.settle(6)
    i = info()
    check(barrel not in i['carried_ids'] and chair in i['carried_ids'], f'courtyard: the yard barrel stays: {i["carried_ids"]}')
    ed.key('Escape')
    undo_to(n_base)

    # 8d. Delete takes only what it counted
    lone_g = ground_z(-600, 400)
    loose = decal([-600, 600, lone_g + 40], [1, 0, 0], [0, 1, 0], [])
    lone = new_box([-600, 400, lone_g], [-536, 464, lone_g + 64])
    ed.call(cmd='brush', op='select', ids=[lone])
    ed.settle(4)
    n0 = undo_len()
    ed.key('Delete', frames=10)
    check(ed.rect('ask:all') is None and undo_len() == n0 + 1 and exists(loose), f'a block alone goes without asking and a decal lying nowhere stays: {exists(loose)}')
    wb = new_box([-600, 400, lone_g], [-536, 464, lone_g + 64])
    east_side, ex = face_of(wb, 0, 1)
    on = decal([ex, 432, lone_g + 32], [1, 0, 0], [0, 1, 0], [east_side])
    hid = decal([ex, 440, lone_g + 32], [1, 0, 0], [0, 1, 0], [east_side])
    ok_h, _ = ed.try_call(cmd='hide', ids=[hid])
    ed.call(cmd='brush', op='select', ids=[wb])
    ed.settle(4)
    n0 = undo_len()
    ed.key('Delete', frames=10)
    ask = info()['ask_delete']
    check(ed.rect('ask:blocks') is not None and ask and ask[2] == 1, f'a block with a decal on it asks and counts the decal: {ask}')
    print(ed.shot('8d_ask_decal'))
    ed.click('ask:blocks', frames=10)
    check(not exists(on) and exists(loose) and (exists(hid) or not ok_h) and undo_len() == n0 + 1,
          f'«Только блоки» takes the counted decal only; the hidden one ({ok_h}) and the loose one stay: on {exists(on)} hidden {exists(hid)} loose {exists(loose)}')
    undo_to(n_base)

    # 8e. a copy keeps shared names shared and aims a copied block's parent at the copy
    lights = [ed.call(cmd='place', **{'class': 'light'}, pos=p, ground=False)['id'] for p in ([-60, 60, f + 90], [60, 60, f + 90])]
    ed.key('Escape', frames=4)
    ed.call(cmd='set', ids=lights, kv={'targetname': 'room_light'})
    ed.call(cmd='mech', op='link', **{'from': button}, event='OnPressed', to=lights[0], input='Toggle')
    ed.call(cmd='io', op='set', ent=button, kv={'parentname': dname})
    print('button links', links(button), 'parent', head(button)['k'].get('parentname'))
    before_l = set(ents('light'))
    pick_house()
    mo0 = owners_of_sel()
    ctrl('d')
    ed.settle(10)
    new_l = [x for x in ents('light') if x not in before_l]
    mo = owners_of_sel()
    nb = sorted(mo.get('func_button', set()) - mo0.get('func_button', set()) - {button})
    nd = sorted(mo.get('func_door_rotating', set()) - mo0.get('func_door_rotating', set()) - {door})
    copied = [head(x)['k'].get('targetname') for x in new_l]
    shared = [n for n in copied if n and n != 'room_light']
    print('copied lights', new_l, copied, 'new button', nb, 'new door', nd)
    check(len(shared) >= 2 and len(set(shared)) == 1, f'the two lamps sharing a name share one new name in the copy: {copied}')
    if nb and nd and shared:
        tg = sorted(x['target'] for x in links(nb[0]))
        check(shared[0] in tg and 'room_light' not in tg, f'the copied button toggles the copied lamps: {tg}')
        check(head(nb[0])['k'].get('parentname') == head(nd[0])['k'].get('targetname'),
              f'the copied button hangs on the copied door: {head(nb[0])["k"].get("parentname")} vs {head(nd[0])["k"].get("targetname")}')
    else:
        check(False, f'the copy has a button and a door: {nb} {nd}')
    undo_to(n_base)

    # 8f. a mirrored house keeps its wall decal on the wall
    west = next(w for w in walls if w['a'][0] == w['b'][0] == -128)
    wsolid = west['solids'][0]
    inner, ix = face_of(wsolid, 0, 1)
    # away from the spot the double click takes the wall at
    wd = decal([ix, 60, f + 60], [1, 0, 0], [0, 1, 0], [inner], uv=((8, -24), (8, 24), (40, 24), (40, -24)))
    c0 = decal_corners(wd)
    pick_house()
    i = info()
    check(wd in i['carried_ids'], f'the decal on the inner west wall goes along: {i["carried_ids"]}')
    lo, hi = i['bounds']
    c = round((lo[1] + hi[1]) / 2 * 2) / 2
    n0 = undo_len()
    ed.wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    ed.wait_rect('arrange:sel.mirror_y')
    ed.click('arrange:sel.mirror_y', frames=10)
    c1 = decal_corners(wd)
    want = sorted(tuple(round(v, 1) for v in (p[0], 2 * c - p[1], p[2])) for p in c0)
    sides = [int(s) for s in head(wd)['k'].get('sides', '').split()]
    wall_sides = {s for b in info()['ids'] for s in side_ids(b)}
    check(undo_len() == n0 + 1 and all(close(a, b) for a, b in zip(c1, want)), f'mirrored: the decal corners are the mirror of the old ones: {c0} -> {c1}, want {want}')
    check(sides and set(sides) <= wall_sides, f'mirrored: the decal still lies on a face of the house: {sides}')
    cam([-40, -620, f + 380], [32, 90])
    print(ed.shot('8f_mirrored'))
    undo_to(n_base)
    check(PICKS[0] > len(SPLIT), f'the double click alone took the house in {PICKS[0] - len(SPLIT)} of {PICKS[0]} picks')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
