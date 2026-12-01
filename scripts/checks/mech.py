"""«Механизмы» on a map from «Новая карта», through input: blocks become a door that slides, a door on hinges
and a button from their card; the door's settings in plain words change its keys; «Показать движение» plays;
the button's «Добавить действие» takes the door by a click in the view and «Открыть» writes OnPressed → Open
with the door named on the way; a rename follows into the button's row and is one undo step; a zone drawn with
«Блок» switches to «один раз» and «всё» and turns a light on; a row to a name nobody has shows in «Проблемы»
and its row jumps to the button; a door from «Проём → Со створкой» is a working door with its own card;
save → the file only gains; reopen keeps the links; a draft build has the doors, the button's output and the
zone in the BSP.
Usage: mech.py [scale] [look]  — `look` only makes the mechanisms and takes pictures.
Own sandbox scratchpad/sbmech, exe from WF_EXE (default lighttarget release); deleted when everything passed."""
import difflib, glob, json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbmech'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfmech.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
look = 'look' in sys.argv[2:]
tag = f'mech{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


class Done(Exception):
    pass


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


def click3(p, frames=8):
    q = px(p)
    ed.inp({'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def head(i):
    h = ed.call(cmd='io', op='get', ent=i)
    h['k'] = {k: v for k, v in h['kv']}
    return h


def sel_brushes():
    return ed.call(cmd='brush', op='info')['ids']


def owner(brush):
    return ed.call(cmd='mech', op='owner', brush=brush)


def links(i):
    return ed.call(cmd='mech', op='links', ent=i)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    ids = sel_brushes()
    ed.key('Escape', frames=4)
    return ids[0]


def cclick(name, frames=8, view='card:view'):
    """A card button, scrolled into view first: the card is taller than the window at a large scale."""
    r = ed.wait_rect(name)
    for _ in range(24):
        rs = ed.rects()
        r, w = rs.get(name), rs.get(view)
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            ed.settle(10)
            rs = ed.rects()
            r, w = rs.get(name), rs.get(view)
            if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
                break
        up = r is not None and r[1] < w[1] + 2
        ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
    ed.click(name, frames)


def fmt(v):
    return str(int(v)) if float(v).is_integer() else f'{v:g}'


def type_name(mark, text):
    cclick(mark, frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, {'key': 'Enter'}, frames=12)


def blocks(text):
    out, i, n = [], 0, len(text)
    while i < n:
        m = re.compile(r'\s*([A-Za-z_]+)\s*\{').match(text, i)
        if not m:
            break
        depth, j = 0, m.end() - 1
        while j < n:
            if text[j] == '{':
                depth += 1
            elif text[j] == '}':
                depth -= 1
                if depth == 0:
                    break
            j += 1
        out.append((m.group(1), text[m.start():j + 1]))
        i = j + 1
    return out


def bsp_ents(text):
    return [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Механизмы'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    # the new map's spawn stands where the mechanisms go: it moves aside before the file is taken as «before»
    for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        ed.call(cmd='move', ids=[s['id']], to=[-600, -600, ground_z(-600, -600) + 8])
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'the new map saved before anything was added')
    before = open(path, encoding='utf-8').read()

    g = round(ground_z(0, 0))
    A = new_box([-32, -8, g], [32, 0, g + 96])
    Bx = new_box([96, -8, g], [160, 0, g + 96])
    C = new_box([-120, -8, g + 40], [-96, 0, g + 64])
    cam([24, -420, g + 70], [6, 90])

    # 1. a block becomes a door that slides up
    click3((0, -8, g + 48))
    check(sel_brushes() == [A], f'a click picks the block: {sel_brushes()}')
    check(ed.rect('mech:make:slide') and ed.rect('mech:make:swing') and ed.rect('mech:make:button'), 'the block card offers the mechanisms')
    print(ed.shot('1_offer'))
    cclick('mech:make:slide', frames=10)
    ids = sel_brushes()
    o = owner(ids[0]) if ids else {}
    check(o.get('class') == 'func_door', f'«Сделать дверью: едет» makes a func_door of the block: {o}')
    door = o.get('id')
    h = head(door)
    check(h['brush'] and h['k'].get('movedir') == '-90 0 0' and int(h['k']['spawnflags']) & 288 == 288 and h['k'].get('wait') == '-1',
          f'it goes up on use and stays: {h["k"]}')
    check(ed.rect('mech:dir:Вверх') and ed.rect('mech:locked') and ed.rect('mech:preview'), 'its card: where, lock, show')
    print(ed.shot('1_slide_card'))
    if look:
        cclick('mech:preview', frames=2)
        time.sleep(0.5)
        print(ed.shot('1_slide_preview'))
        raise Done
    cclick('mech:dir:Вбок →', frames=8)
    check(head(door)['k'].get('movedir') == '0 0 0', f'«Вбок →» turns it along its long side: {head(door)["k"].get("movedir")}')
    cclick('mech:dir:Вверх', frames=8)
    cclick('mech:locked', frames=8)
    check(int(head(door)['k']['spawnflags']) & 2048, '«Заперта» sets Starts locked')
    cclick('mech:locked', frames=8)
    cclick('mech:autoclose', frames=8)
    k = head(door)['k']
    check(k.get('wait') == '3' and not int(k['spawnflags']) & 32, f'«Закрывается сама» waits 3 s and drops Toggle: {k}')
    ctrl('z')
    k = head(door)['k']
    check(k.get('wait') == '-1' and int(k['spawnflags']) & 32, f'one undo puts it back: {k}')
    cclick('mech:preview', frames=2)
    time.sleep(0.6)
    print(ed.shot('1_slide_preview'))

    # 2. a door on hinges: the hinge goes where it is chosen
    ed.key('Escape')
    click3((128, -8, g + 48))
    check(sel_brushes() == [Bx], f'a click picks the second block: {sel_brushes()}')
    cclick('mech:make:swing', frames=10)
    swing = owner(sel_brushes()[0])['id']
    k = head(swing)['k']
    check(k.get('classname') == 'func_door_rotating' and k.get('origin') == f'96 -4 {g + 48}', f'hinged at one end: {k}')
    cclick('mech:hinge:1', frames=8)
    check(head(swing)['k'].get('origin') == f'160 -4 {g + 48}', f'«с другого края» moves the hinge: {head(swing)["k"].get("origin")}')
    print(ed.shot('2_swing_hinge'))
    cclick('mech:hinge:2', frames=8)
    k = head(swing)['k']
    check(k.get('origin') == f'128 -4 {g}' and int(k['spawnflags']) & 64, f'«снизу» lays the hinge along the bottom: {k}')
    cclick('mech:hinge:0', frames=8)
    cclick('mech:preview', frames=2)
    time.sleep(0.5)
    print(ed.shot('2_swing_preview'))

    # 3. a button opens the sliding door: the target is clicked in the view
    ed.key('Escape')
    click3((-108, -8, g + 52))
    check(sel_brushes() == [C], f'a click picks the small block: {sel_brushes()}')
    cclick('mech:make:button', frames=10)
    button = owner(sel_brushes()[0])['id']
    check(head(button)['k'].get('classname') == 'func_button', 'it is a button')
    type_name('mech:name', 'Кнопка у входа')
    k = head(button)['k']
    check(k.get('rh_name') == 'Кнопка у входа' and k.get('targetname') == 'knopka_u_vhoda', f'the plain name and its map name: {k}')
    cclick('mech:add', frames=6)
    check(ed.rect('mech:pick:cancel') is not None, '«Добавить действие» waits for a click in the view')
    ed.inp({'move': px((0, -8, g + 60))}, {'wait': 6}, frames=4)
    print(ed.shot('3_picking'))
    click3((0, -8, g + 60))
    check(ed.rect('mech:act:Open') is not None, 'the door is taken and its actions offered')
    print(ed.shot('3_actions'))
    cclick('mech:act:Open', frames=10)
    l = links(button)
    row = l['links'][0]['row'] if l['links'] else {}
    dn = head(door)['k'].get('targetname')
    check(dn and row.get('event') == 'OnPressed' and row.get('target') == dn and row.get('input') == 'Open', f'OnPressed → {dn} → Open: {row}')
    check(l['links'] and l['links'][0]['moment'] == 'Когда нажали' and l['links'][0]['act'] == 'Открыть', f'said in plain words: {l["links"][:1]}')
    # a second one with a delay, to the hinged door
    cclick('mech:add', frames=6)
    click3((128, -8, g + 60))
    cclick('mech:delay', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '2'}, {'key': 'Enter'}, frames=6)
    cclick('mech:act:Open', frames=10)
    l = links(button)
    check(len(l['links']) == 2 and l['links'][1]['delay'] == 2.0, f'«через 2 с» is kept: {l["links"][1:]}')
    print(ed.shot('3_button_card'))

    # 4. a rename follows into the row; one undo takes both back
    ed.key('Escape')
    click3((0, -8, g + 48))
    type_name('mech:name', 'Дверь у входа')
    check(head(door)['k'].get('targetname') == 'dver_u_vhoda', f'door renamed: {head(door)["k"].get("targetname")}')
    check(links(button)['links'][0]['row']['target'] == 'dver_u_vhoda', 'the button\'s row follows the new name')
    print(ed.shot('4_door_links'))
    ctrl('z')
    check(head(door)['k'].get('targetname') == dn and links(button)['links'][0]['row']['target'] == dn, 'one undo puts the name and the row back')
    ctrl('y')
    check(links(button)['links'][0]['row']['target'] == 'dver_u_vhoda', 'and redo brings them again')

    # 5. a zone from «Блок» turns a light on
    ed.key('Escape')
    ed.call(cmd='place', **{'class': 'light'}, pos=[0, 160, g + 100], ground=False)
    lamp = ed.call(cmd='list', **{'class': 'light'}, limit=10)['entities'][0]['id']
    ed.key('Escape')
    if not ed.rect('tool:Блок'):
        ed.click('group:build', frames=6)
    if not ed.rect('tool:Блок') and ed.rect('group:more:build'):
        ed.click('group:more:build', frames=6)
    ed.click('tool:Блок', frames=6)
    ed.click('block:zone', frames=4)
    cam([0, -520, g + 300], [35, 90])
    a, b = px((-64, -200, g)), px((64, -120, g))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    zs = sel_brushes()
    z = owner(zs[0]) if zs else {}
    check(z.get('class') == 'trigger_multiple', f'a zone drawn with «Блок»: {z}')
    zone = z.get('id')
    hz = head(zone) if zone else {'k': {}}
    check(hz['k'].get('spawnflags') == '1', f'it works on players: {hz["k"]}')
    ed.click('block:zone', frames=4)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    print(ed.shot('5_zone'))
    ed.key('Escape')
    click3((0, -160, g + 30))
    check(zs and sel_brushes() == zs, f'a click on the see-through zone picks it: {sel_brushes()} {zs}')
    cclick('mech:zone:once', frames=8)
    cclick('mech:zone:all', frames=8)
    k = head(zone)['k']
    check(k.get('classname') == 'trigger_once' and int(k.get('spawnflags', 0)) & 64, f'«один раз», «всё»: {k}')
    cclick('mech:add', frames=6)
    cam([0, -60, g + 160], [20, 90])
    click3((0, 160, g + 100))
    check(ed.rect('mech:act:TurnOn') is not None, 'the light is taken: «Включить» offered')
    cclick('mech:act:TurnOn', frames=10)
    l = links(zone)
    check(l['links'] and l['links'][0]['row']['event'] == 'OnStartTouch' and l['links'][0]['row']['input'] == 'TurnOn', f'«Когда вошли» → свет → «Включить»: {l["links"]}')
    print(ed.shot('5_zone_light'))

    # 6. a row to nobody shows in «Проблемы» and leads to its button
    ed.call(cmd='io', op='add', ent=button, event='OnPressed', target='nobody_here', input='Open')
    pr = ed.call(cmd='problems')
    bad = [p for p in pr['items'] if p['kind'] == 'broken_link']
    check(len(bad) == 1 and bad[0]['id'] == button, f'«действие ни к чему не ведёт» for the button: {bad}')
    ed.key('Escape')
    ed.call(cmd='ui', problems=True)
    ed.settle(10)
    print(ed.shot('6_problems'))
    ed.click(f'problem:row:{button}', frames=10)
    picked = sel_brushes()
    check(bool(picked) and owner(picked[0])['id'] == button, f'the row picks the button: {picked}')
    ed.call(cmd='ui', problems=False)
    ed.settle(6)
    cclick('mech:link:2:remove', frames=10)
    check(len(links(button)['links']) == 2 and not [p for p in ed.call(cmd='problems')['items'] if p['kind'] == 'broken_link'], 'its ✕ takes the row away and the problem goes')

    # 7. «Проём → Со створкой»: a working door with its own card
    ed.key('Escape')
    gr = max(round(ground_z(x, y)) for x in (300, 556) for y in (-200, 56))
    print('room ground', gr, 'camera ground', round(ground_z(428, -700)))
    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    ed.click('seg:Комната')
    # after «Блок» the view tilts down on its own for a moment: the camera is set once it has
    time.sleep(1.5)
    cam([428, -760, gr + 420], [30, 90])
    a, b = px((300, -200, gr)), px((556, 56, gr))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 2}, {'release': 'left'}, frames=10)
    walls = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall']
    south = [w for w in walls if w['a'][1] == w['b'][1] and w['a'][1] < 0]
    check(len(walls) >= 4 and south, f'«Комната» stands: {len(walls)} walls, south {[w["a"] for w in south]}')
    sy = south[0]['a'][1] if south else -208
    print(ed.shot('7_room'))
    ed.click('seg:Проём')
    ed.click('build:op:door')
    if not ed.call(cmd='house', op='info').get('op_leaf'):
        # at 1.5 «Со створкой» is below the bottom of the build panel
        cclick('build:op_leaf', view='build:view')
    check(ed.call(cmd='house', op='info').get('op_leaf'), '«Со створкой» is on')
    click3((428, sy + 2, gr + 40))
    leaves = ed.call(cmd='house', op='info')['leaves']
    print(ed.shot('7_opening'))
    pd = [x for x in ed.call(cmd='list', **{'class': 'prop_door_rotating'}, limit=50)['entities']]
    check(len(pd) == 1 and 'door01_left' in (pd[0].get('model') or ''), f'the opening got a prop_door_rotating: {pd} {leaves}')
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    if pd:
        ed.call(cmd='select', ids=[pd[0]['id']])
        ed.settle(8)
        check(ed.rect('mech:opendir:1') and ed.rect('mech:num:distance') and ed.rect('mech:locked') and ed.rect('mech:autoclose'), 'the door card: opens which way, angle, locked, closes itself')
        check(ed.rect('card:kind:1') is None, 'no «как ведёт себя модель» on a working door')
        mine = [x['kind'] for x in ed.call(cmd='problems')['items'] if x['id'] == pd[0]['id']]
        check(not mine, f'the door under its lintel is no problem: {mine}')
        cclick('mech:opendir:1', frames=8)
        cclick('mech:autoclose', frames=8)
        k = head(pd[0]['id'])['k']
        check(k.get('opendir') == '1' and k.get('returndelay') == '3' and k.get('hardware') == '1', f'«от себя», closes after 3 s: {k}')
        cam([428, -420, g + 90], [8, 90])
        cclick('mech:preview', frames=2)
        time.sleep(0.4)
        print(ed.shot('7_prop_door'))

    # 7b. a hinged door moved and turned takes its hinge along
    ed.key('Escape')
    ed.call(cmd='mech', op='select', ent=swing)
    ed.settle(6)
    ed.call(cmd='brush', op='move', delta=[256, 0, 0])
    k = head(swing)['k']
    check(k.get('origin') == f'352 -4 {g + 48}', f'moved 256: the hinge moved with it: {k.get("origin")}')
    cclick('brush:rot_r', frames=10)
    k = head(swing)['k']
    lo, hi = ed.call(cmd='brush', op='info')['bounds']
    ends = [f'{fmt((lo[0] + hi[0]) / 2)} {fmt(y)} {fmt((lo[2] + hi[2]) / 2)}' for y in (lo[1], hi[1])]
    check(hi[1] - lo[1] > hi[0] - lo[0] and k.get('origin') in ends and not int(k['spawnflags']) & 192,
          f'turned 90: the hinge is on an end of the turned door, still upright: {k.get("origin")} {ends}')
    swing_origin = k.get('origin')
    ctrl('z')
    check(head(swing)['k'].get('origin') == f'352 -4 {g + 48}', 'one undo turns the hinge back with the door')
    ctrl('y')
    check(head(swing)['k'].get('origin') == swing_origin, 'redo turns it again')
    cam([384, -260, g + 120], [12, 90])
    cclick('mech:preview', frames=2)
    time.sleep(0.5)
    print(ed.shot('7_swing_moved'))

    # 8. save: the file only gains; reopen keeps the links
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    after = open(path, encoding='utf-8').read()
    skip = ('versioninfo', 'viewsettings', 'cameras', 'cordons', 'cordon')
    bb = [b for n, b in blocks(before) if n not in skip]
    ab = [b for n, b in blocks(after) if n not in skip]
    lost = []
    for b in bb:
        name = b.split('{', 1)[0].strip()
        cands = [x for x in ab if x.split('{', 1)[0].strip() == name]
        ok = any(all(op[0] in ('equal', 'insert') for op in difflib.SequenceMatcher(None, b.splitlines(), x.splitlines(), autojunk=False).get_opcodes()) for x in cands)
        if not ok:
            lost.append(b[:100])
    check(not lost, f'everything of the map before is still there as written: {lost}')
    classes = [re.search(r'"classname" "([^"]+)"', b).group(1) for n, b in blocks(after) if n == 'entity']
    for c in ('func_door', 'func_door_rotating', 'func_button', 'trigger_once', 'prop_door_rotating', 'light'):
        check(c in classes, f'saved: {c}')
    rot = [b for n, b in blocks(after) if n == 'entity' and '"func_door_rotating"' in b]
    check(rot and f'"origin" "{swing_origin}"' in rot[0], f'the file has the hinge where the turned door is: {swing_origin}')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    l = links(button)
    check([x['row']['target'] for x in l['links']] == ['dver_u_vhoda', head(swing)['k'].get('targetname')], f'reopened: the button\'s links: {l["links"]}')

    # 9. a draft build has them in the BSP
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
        ents = bsp_ents(text)
        by = lambda c: [e for e in ents if e.get('classname') == c]
        d = [e for e in by('func_door') if e.get('targetname') == 'dver_u_vhoda']
        check(d and d[0].get('model', '').startswith('*'), f'BSP: the sliding door with its own brush model: {d}')
        bt = by('func_button')
        check(bt and bt[0].get('model', '').startswith('*') and 'OnPressed' in bt[0] and 'dver_u_vhoda,Open,,0,-1' in text,
              f'BSP: the button with OnPressed → dver_u_vhoda,Open: {bt}')
        r = by('func_door_rotating')
        check(r and r[0].get('model', '').startswith('*') and r[0].get('origin'), f'BSP: the hinged door turns about its origin: {r}')
        t = by('trigger_once')
        check(t and t[0].get('model', '').startswith('*') and 'TurnOn' in text, f'BSP: the zone with its output: {t}')
        p = by('prop_door_rotating')
        check(p and 'door01_left' in p[0].get('model', ''), f'BSP: the working door of the opening: {p}')
    print(ed.shot('9_built'))
except Done:
    pass
finally:
    ed.stop()
if not nmlib.FAILS and not look:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
