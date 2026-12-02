"""«Проверить карту» through real input. A new map is clean: «Файл → Проверить карту…» lists nothing and the hole
test (vbsp on a copy) finds the map sealed. Then the map is broken on purpose, one fact per row: the spawn sunk
into the ground, a prop with a model that is nowhere, a ground square with a material that is nowhere (put into
the saved file while the map is closed, as a map from elsewhere would have it; the row's faces get a real material
again at the end), an output
aimed at a name nobody has, the sun deleted (no light at all), a crate past the engine's edge (outside the map,
past ±16384, size limit over), the east sky wall lifted (a hole), unsaved. Every row must show, and clicking it
must go to its place: the hole row draws the trail at the hole, the spawn row selects the spawn, the model row
selects the prop, the light row takes the light tool, the limits row opens «Лимиты движка», the unsaved row saves.
The build dialog shows the rows on top. Save → close → reopen: the same rows (but «не сохранена»). Undo all → the
list is empty again and the hole test says sealed.
Usage: newmap_ready.py [scale]. Exits nonzero on any failure."""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmr{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()
NOWHERE_MDL = 'models/rh_nowhere/crate.mdl'
NOWHERE_MAT = 'RH_NOWHERE/GROUND'


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def open_ready(e):
    e.click('menu:Файл', frames=6)
    e.click('file:ready', frames=8)
    return wait_holes(e)


def wait_holes(e, timeout=300):
    t0 = time.time()
    while time.time() - t0 < timeout:
        st = e.call(cmd='ready')
        if st['holes']['state'] not in ('running', 'not_run'):
            e.settle(6)
            return e.call(cmd='ready')
        time.sleep(0.5)
    raise RuntimeError('hole test did not finish')


def click_row(e, key, frames=8):
    """A row as a hand reaches it: the list scrolled with the wheel until the row is in sight, then clicked."""
    mark = 'ready:row:' + key
    lst = e.wait_rect('ready:list')
    cx, cy = (lst[0] + lst[2]) / 2, (lst[1] + lst[3]) / 2
    for wheel in [-2] * 15 + [2] * 30:
        r = e.rect(mark)
        if r and r[3] - r[1] >= 30:
            e.click(mark, frames=frames)
            return
        e.inp({'move': [cx, cy]}, {'wheel': wheel}, frames=4)
    raise RuntimeError(f'row {key} not reached')


def close_map(e):
    e.click('menu:Файл', frames=6)
    e.click('file:file.close', frames=10)
    t0 = time.time()
    while not e.app().get('start_screen') and time.time() - t0 < 30:
        e.settle(3)


def reopen(e):
    e.click('recent:0', frames=6)
    e.wait_loaded()
    no_tour(e)


def keys(st):
    return {r['key'].split(':')[0] for r in st['rows']}


def row_key(st, prefix):
    return next((r['key'] for r in st['rows'] if r['key'].startswith(prefix)), None)


def dist(a, b):
    return math.sqrt(sum((a[k] - b[k]) ** 2 for k in range(3)))


def ids_of(e, cls):
    return [x['id'] for x in e.call(cmd='list', expr=f'class={cls}', limit=50)['entities']]


e = Ed(tag, scale=scale)
try:
    e.settle(10)
    e.call(cmd='new_map', name='проверка', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    path = e.app()['map']
    no_tour(e)

    # a clean map: nothing listed, sealed
    st = open_ready(e)
    print('clean:', [r['key'] for r in st['rows']], st['holes'])
    check(st['rows'] == [], f'a clean new map lists nothing: {[r["text"] for r in st["rows"]]}')
    check(st['holes']['state'] == 'sealed', f'the hole test finds it sealed: {st["holes"]}')
    check(e.rect('ready:clean') is not None, '«Мешающего не найдено» in the window')
    print(e.shot('clean'))

    # a block whose material is nowhere, as a map from elsewhere would have it: the editor itself refuses to put a
    # missing material, so the saved file is changed while the map is closed, then opened again
    ground_mat = 'TILE/TILEFLOOR021A'
    block = e.call(cmd='brush', op='box', lo=[200, -264, 0], hi=[264, -200, 64], material=ground_mat)['created']
    e.call(cmd='brush', op='clear')
    save(e)
    e.call(cmd='ready', op='close')
    close_map(e)
    t = open(path, encoding='utf-8', newline='').read()
    at = t.index(f'"id" "{block}"')
    end = t.index('\n\t}', at)
    t = t[:at] + t[at:end].replace(ground_mat, NOWHERE_MAT) + t[end:]
    open(path, 'w', encoding='utf-8', newline='').write(t)
    reopen(e)

    # broken on purpose
    bx = e.call(cmd='bounds')['box']
    lo, hi = bx['lo'], bx['hi']
    spawn = ids_of(e, 'info_player_start')[0]
    sun = ids_of(e, 'light_environment')
    e.call(cmd='move', ids=[spawn], to=[0, 0, -40])
    crate = e.call(cmd='place', model='models/props_junk/wood_crate001a.mdl', pos=[300, 300, 0])
    crate_id = crate.get('id') or (crate.get('ids') or [None])[0]
    e.call(cmd='io', op='set', ent=crate_id, kv={'model': NOWHERE_MDL})
    e.call(cmd='io', op='add', ent=spawn, event='OnUser1', target='nobody_here', input='Kill')
    e.call(cmd='delete', ids=sun)
    t = open(path, encoding='utf-8').read().replace('\r\n', '\n')
    east = None
    for m in re.finditer(r'\tsolid\n\t\{\n\t\t"id" "(\d+)"(.*?)\n\t\}', t, re.S):
        xs = [float(v) for v in re.findall(r'\(([-\d.]+) [-\d.]+ [-\d.]+\)', m.group(2))]
        if 'TOOLSSKYBOX' in m.group(2) and xs and min(xs) >= hi[0] - 0.5:
            east = int(m.group(1))
    e.call(cmd='brush', op='select', brush=east)
    e.call(cmd='brush', op='move', delta=[0, 0, 256])
    e.call(cmd='brush', op='clear')
    e.call(cmd='select', clear=True)
    e.settle(10)

    # the slit first: the hole row leads to the hole
    st = open_ready(e)
    print('slit:', sorted(keys(st)), st['holes'])
    check('hole' in keys(st) and 'Дыра наружу' in next(r['text'] for r in st['rows'] if r['key'] == 'hole'), 'row: a hole in the wall')
    click_row(e, 'hole', frames=10)
    lk = e.call(cmd='leak')
    d = dist(e.call(cmd='camera')['pos'], lk['hole'])
    check(lk['shown'] and d < 300 and lk['hole'][0] >= hi[0] - 2, f'hole row: trail drawn, view {d:.0f} from the hole {lk.get("hole")} in the east wall')
    print(e.shot('hole_row'))
    e.click('leak:hide', frames=6)

    # a crate past the engine's edge: outside the map, past the limit, and vbsp names it as the leak
    far = e.call(cmd='place', model='models/props_junk/wood_crate001a.mdl', pos=[17000, 0, 0], ground=False)
    far_id = far.get('id') or (far.get('ids') or [None])[0]
    e.call(cmd='select', clear=True)
    e.settle(6)
    e.click('ready:again', frames=8)
    st = wait_holes(e)
    t0 = time.time()
    while 'limits' not in keys(st) and time.time() - t0 < 30:
        time.sleep(0.5)
        st = e.call(cmd='ready')
    k = keys(st)
    print('broken:', sorted(k), st['holes'])
    for want, what in [('hole', 'a hole'), ('spawn_stuck', 'the spawn in the ground'), ('missing_model', 'a model that is nowhere'),
                       ('missing_material', 'a material that is nowhere'), ('links', 'an output to a missing name'), ('no_light', 'no light at all'),
                       ('outside', 'a thing outside the map'), ('edge', 'past the engine edge'), ('limits', 'the size limit'), ('unsaved', 'unsaved')]:
        check(want in k, f'row: {what} ({want})')
    check(len(k) == 10, f'no other rows: {sorted(k)}')
    check(st['stops'] >= 5, f'stops counted: {st["stops"]}')
    print(e.shot('broken'))

    # each row goes to its place
    hole_text = next(r['text'] for r in st['rows'] if r['key'] == 'hole')
    check('снаружи карты' in hole_text, f'the leak row names the crate in the void: {hole_text}')
    click_row(e, 'hole', frames=10)
    lk = e.call(cmd='leak')
    d = dist(e.call(cmd='camera')['pos'], [17000, 0, 0])
    check(lk['shown'] and d < 300, f'leak row: view {d:.0f} from the crate in the void')
    check(e.rect('leak:note') is not None, 'the card says what it is')
    print(e.shot('outside_row'))
    e.click('leak:pick', frames=8)
    sel = [x['id'] for x in e.call(cmd='list', selected=True)['entities']]
    check(sel == [far_id] and e.rect('leak:note') is None, f'«Выбрать её» selects the crate and the card steps aside: {sel}')
    print(e.shot('outside_picked'))
    e.call(cmd='select', clear=True)
    click_row(e, row_key(st, 'spawn_stuck'))
    sel = e.call(cmd='status').get('selected') or []
    sel_ids = [s if isinstance(s, int) else s.get('id') for s in sel] if isinstance(sel, list) else []
    check(spawn in sel_ids or e.call(cmd='list', selected=True)['entities'][0]['id'] == spawn, f'spawn row selects the spawn: {sel_ids}')
    click_row(e, 'missing_model')
    check(crate_id in [x['id'] for x in e.call(cmd='list', selected=True)['entities']], 'model row selects the prop')
    cam0 = e.call(cmd='camera')['pos']
    click_row(e, 'missing_material')
    fi = e.call(cmd='face', op='info')
    check(fi.get('selected', 0) == 6 and (fi.get('material') or '').upper() == NOWHERE_MAT, f'material row selects the faces with it: {fi.get("selected")} {fi.get("material")}')
    check(dist(e.call(cmd='camera')['pos'], cam0) > 1, 'material row brings the view to them')
    print(e.shot('material_row'))
    e.call(cmd='face', op='clear')
    e.call(cmd='select', clear=True)
    click_row(e, 'limits')
    check(e.call(cmd='limits').get('open'), 'limits row opens «Лимиты движка»')
    e.call(cmd='limits', open=False)
    click_row(e, 'no_light')
    check(e.ui().get('tool') == 'Light', f'light row takes the light tool: {e.ui().get("tool")}')
    e.key('Escape', frames=4)
    click_row(e, 'unsaved')
    t0 = time.time()
    while e.call(cmd='status')['unsaved'] and time.time() - t0 < 30:
        time.sleep(0.2)
    check(not e.call(cmd='status')['unsaved'], 'unsaved row saves the map')
    e.settle(20)
    check('unsaved' not in keys(e.call(cmd='ready')), 'the unsaved row is gone after saving')

    # the build dialog shows them on top
    e.click('ready:build', frames=12)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    tops = [k for k in e.rects() if k.startswith('build:ready:')]
    check(len(tops) == 4 and e.rect('build:ready_open') is not None, f'build dialog: 4 rows on top and «Ещё…»: {tops}')
    print(e.shot('build_dialog'))
    e.key('Escape', frames=6)

    # undo every edit: only the file's own material is left
    e.call(cmd='ready', op='close')
    n = e.call(cmd='status')['undo']
    for _ in range(n + 5):
        if e.call(cmd='status')['undo'] == 0:
            break
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=4)
    check(e.call(cmd='status')['undo'] == 0, f'every edit undone ({n})')
    st = open_ready(e)
    print('after undo:', sorted(keys(st)), st['holes'])
    check(keys(st) == {'missing_material', 'unsaved'} and st['holes']['state'] == 'sealed', f'undone: only the material from the file and «не сохранена» left, sealed: {[r["text"] for r in st["rows"]]}, {st["holes"]["state"]}')
    print(e.shot('undone'))

    # redo them all, save → close → reopen: the facts are in the file
    e.call(cmd='ready', op='close')
    for _ in range(n + 5):
        if e.call(cmd='status')['redo'] == 0:
            break
        e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=4)
    save(e)
    close_map(e)
    reopen(e)
    st = open_ready(e)
    t0 = time.time()
    while 'limits' not in keys(st) and time.time() - t0 < 30:
        time.sleep(0.5)
        st = e.call(cmd='ready')
    k2 = keys(st)
    check(k2 == k - {'unsaved'}, f'redone, saved and reopened: the same rows: {sorted(k2)}')

    # the material row fixed where it leads: its faces get a real material, the row goes
    click_row(e, 'missing_material')
    e.call(cmd='face', op='material', material=ground_mat)
    e.settle(20)
    k3 = keys(e.call(cmd='ready'))
    check('missing_material' not in k3 and 'unsaved' in k3, f'a real material on the faces: the row is gone: {sorted(k3)}')
    print(e.shot('fixed'))
finally:
    e.stop()
finish()
