"""A house moved, turned, copied and deleted with everything in it, on a map from «Новая карта», through input.
A room with a door opening, a door on hinges inside, a button that opens it, a lamp and a table; one barrel
outside against the east wall and one further off.
- a double click on a wall takes the house; the lamp, the table, the door and the button go along, the
  barrels do not; the chip «с вещами внутри: N» on the selection bar says so and switches it off and on;
- a drag of the move arrow: one undo step, everything keeps its place relative to the walls, barrels stay;
- ⟳ 90°: positions and angles turned about the same pivot, the door's hinge too;
- Ctrl+D: the copy's door has a name of its own and the copy's button opens the copy's door;
- Delete asks how much goes; «Отмена» keeps all, «Удалить всё» takes the copy's things, Ctrl+Z gives them back;
- save → reopen keeps the links; a draft build has both doors by name and both buttons' outputs.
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


def pick_house(off=(0, 0)):
    """A double click on the west wall of the house (or of its copy `off` away) takes the whole house."""
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([-40 + off[0], -620 + off[1], F + 380], [32, 90])
    q = px((-128 + off[0], -40 + off[1], F + 70))
    ed.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=10)
    return info()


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
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
