"""«Игровые» on a map from «Новая карта», through input: the tiles put a spawn on the ground (with its card saying it
stands free), a sound, fire, smoke, steam, sparks, glow and a reflection point; copy, undo and delete work on them;
«Проблемы» says when the map has no spawn and «Поставить» takes the tool, and finds a spawn in a block or under the
ground; the model card switches how a model behaves; a sound from «Ресурсы» starts placing it; save → the file differs
only by the new things; reopen keeps them; a draft build carries them into the BSP.
Usage: things.py [scale] [look]  — `look` only opens the tool and the cards and takes pictures.
Own sandbox scratchpad/sbthing, exe from WF_EXE (default apptarget); deleted when everything passed."""
import glob, json, math, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbthing'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfthing.exe'
built = os.environ.get('WF_EXE', SB + '/apptarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
look = 'look' in sys.argv[2:]
tag = f'thing{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'drop', 'other'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
for f in glob.glob(f'{nmlib.SHOTS}/{tag}_*.png'):
    os.remove(f)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))

KINDS = {'spawn': 'info_player_start', 'sound': 'ambient_generic', 'fire': 'env_fire', 'smoke': 'env_smokestack',
         'steam': 'env_steam', 'spark': 'env_spark', 'glow': 'env_sprite', 'cubemap': 'env_cubemap'}
ed = Ed(tag, scale=scale)


class Done(Exception):
    pass


def wait(cond, limit=30, step=0.3):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def of(cls):
    return [x for x in ed.call(cmd='list', **{'class': cls}, limit=500)['entities']]


def has(name, limit=10):
    """The rect of a widget once it is drawn; frames go on meanwhile."""
    try:
        return ed.wait_rect(name, limit)
    except RuntimeError:
        return None


def ui_thing():
    return ed.ui().get('thing') or {}


def view_mid(dx=0.0, dy=0.0):
    v = ed.ui()['view_rect']
    return [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + dy]


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else None


def take_tool():
    if not ed.rect('tool:Игровые'):
        ed.click('group:things', frames=6)
    if not ed.rect('tool:Игровые') and ed.rect('group:more:things'):
        ed.click('group:more:things', frames=6)
    ed.click('tool:Игровые', frames=6)
    check(ed.ui().get('tool') == 'Thing', f'«Игровые» taken: {ed.ui().get("tool")}')


def select(i):
    ed.call(cmd='select', ids=[i])
    ed.settle(6)
    # the «На карте» list keeps its tab on a selection; the card is one click away, as for a hand
    tab = next((k for k in ed.rects() if k.startswith('seg:Свойства')), None)
    if tab:
        ed.click(tab, frames=6)


def problems():
    return ed.call(cmd='problems')


def blocks(text):
    """Top-level blocks of a VMF: (name, text), in order."""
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
        out.append((m.group(1), text[m.start():j + 1].strip()))
        i = j + 1
    return out


def kv(block):
    return dict(re.findall(r'^\t"([^"]+)" "([^"]*)"', block, re.M))


def wav(path, rate=22050, seconds=0.5):
    n = int(rate * seconds)
    data = b''.join(struct.pack('<h', int(6000 * math.sin(k * 2 * math.pi * 330 / rate))) for k in range(n))
    fmt = struct.pack('<HHIIHH', 1, 1, rate, rate * 2, 2, 16)
    # a sampler loop over the whole sound: the game repeats it
    smpl = struct.pack('<9I', 0, 0, 0, 60, 0, 0, 0, 1, 0) + struct.pack('<6I', 0, 0, 0, n - 1, 0, 0)
    body = b'WAVE' + b'fmt ' + struct.pack('<I', len(fmt)) + fmt + b'data' + struct.pack('<I', len(data)) + data + b'smpl' + struct.pack('<I', len(smpl)) + smpl
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'wb').write(b'RIFF' + struct.pack('<I', len(body)) + body)
    return path


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Вещи'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'the new map saved before anything was added')
    before = open(path, encoding='utf-8').read()
    spawn0 = [x['id'] for x in of('info_player_start')]
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    ed.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
    ed.settle(10)

    # 1. the tool: eight tiles with names, one line on what the chosen one does
    take_tool()
    check(all(ed.rect(f'thing:kind:{k}') for k in KINDS), f'eight kinds: {[k for k in KINDS if not ed.rect(f"thing:kind:{k}")]}')
    print(ed.shot('1_tool'))
    ed.click('thing:kind:sound', frames=6)
    check(ui_thing().get('kind') == 'sound' and ed.rect('thing:sound:play') and ed.rect('thing:tool:search'), 'the sound kind shows its sound, a listen button and a search')
    ed.click('thing:tool:search')
    ed.inp({'text': 'вода'}, frames=10)
    ed.settle(10)
    check(ed.rect('thing:tool:item:0') is not None, 'a search for «вода» finds the game\'s water sounds')
    print(ed.shot('1_sound_search'))
    if look:
        ed.click('thing:kind:spawn')
        ed.inp({'move': view_mid(0, 150)}, frames=10)
        print(ed.shot('1_spawn_ghost'))
        raise Done
    ed.click('thing:tool:item:0', frames=6)
    picked = ui_thing().get('sound', '')
    check('water' in picked, f'a click on a found sound takes it: {picked}')
    ed.click('thing:tool:search')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=6)

    # 2. one click per kind, spread across the view
    spots = {'spawn': (-260, 140), 'sound': (-160, 60), 'fire': (-60, 140), 'smoke': (40, 60), 'steam': (140, 140),
             'spark': (240, 60), 'glow': (-200, 220), 'cubemap': (200, 220)}
    placed = {}
    for k, (dx, dy) in spots.items():
        cls = KINDS[k]
        n0 = len(of(cls))
        ed.click(f'thing:kind:{k}', frames=4)
        ed.inp({'move': view_mid(dx, dy)}, frames=6)
        if k == 'spawn':
            ed.inp({'wheel': 2}, frames=6)
            print(ed.shot('2_spawn_ghost'))
        ed.click_at(*view_mid(dx, dy), frames=8)
        got = wait(lambda: (lambda x: x if len(x) == n0 + 1 else None)(of(cls)), 10)
        check(got is not None, f'{k}: one click puts one {cls}')
        if got:
            placed[k] = next(x for x in got if x['id'] not in spawn0)
    print(ed.shot('2_all_placed'))

    sp = placed.get('spawn')
    if sp:
        o = sp['origin']
        g = ground_z(o[0], o[1])
        check(g is not None and 0.0 <= o[2] - g <= 3.0, f'the spawn stands on the ground: z {o[2]:.1f}, ground {g}')
        check(abs((sp.get('angles') or [0, 0, 0])[1]) > 1, f'the wheel turned where the player looks: {sp.get("angles")}')
    for k in ('steam', 'spark'):
        a = (placed.get(k) or {}).get('angles')
        check(a is not None and a[0] < -45, f'{k} points away from the ground it stands on: {a}')
    so = (placed.get('sound') or {}).get('origin')
    if so:
        check(so[2] - (ground_z(so[0], so[1]) or 0) > 8, f'the sound hangs above the ground: {so}')

    # 2b. fire stays off walls: a word by the cursor, and a click puts nothing
    box = ed.call(cmd='brush', op='box', lo=[-80, 300, 0], hi=[80, 420, 300])
    # a selected block is passed through by the placing tools
    ed.call(cmd='brush', op='clear')
    ed.call(cmd='camera', pos=[0, -100, 120], ang=[0, 90])
    ed.settle(10)
    ed.click('thing:kind:fire', frames=4)
    # the middle of the wall's face on screen
    c = ed.call(cmd='house', op='screen', pts=[[0, 300, 120]])['px'][0]
    # the hover ray is not cast every frame: wait for its answer, nudging the mouse as a hand does
    t = wait(lambda: (lambda x: x if x.get('refuse') else None)((ed.inp({'move': [c[0] + 1, c[1]]}, {'move': c}, frames=4), ui_thing())[1]), 10) or ui_thing()
    check(t.get('ghost') is None and t.get('refuse') and ed.rect('thing:refuse'), f'on a wall the fire is refused with a word by the cursor: {t.get("refuse")}')
    print(ed.shot('2b_fire_wall'))
    ed.click_at(*c, frames=8)
    check(len(of('env_fire')) == 1, f'a click on the wall puts no fire: {len(of("env_fire"))}')
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    check(len(of('env_fire')) == 1, 'undo took the block away, not the fire')
    ed.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
    ed.settle(6)

    # 3. cards: plain words, the spawn says it stands free
    ed.key('Escape', frames=8)
    if sp:
        select(sp['id'])
        check(has('thing:spawn:ok', 10) is not None, 'the spawn card says the player fits')
        check((ui_thing().get('spawn') or {}).get('trouble') is None, f'no trouble for the spawn: {ui_thing().get("spawn")}')
        print(ed.shot('3_spawn_card'))
    if placed.get('sound'):
        select(placed['sound']['id'])
        check(has('thing:sound:loop', 10) is not None, 'the sound card has «Повторять»')
        ed.click('thing:sound:loop', frames=6)
        print(ed.shot('3_sound_card'))
    if placed.get('smoke'):
        select(placed['smoke']['id'])
        check(has('thing:smoke:height', 10) is not None, 'the smoke card has its height')
        print(ed.shot('3_smoke_card'))

    # 4. copy, undo, delete
    fire = placed.get('fire')
    if fire:
        select(fire['id'])
        ed.inp({'key_down': 'Control'}, {'key': 'd'}, {'key_up': 'Control'}, frames=8)
        check(wait(lambda: len(of('env_fire')) == 2, 10), f'Ctrl+D copies the fire: {len(of("env_fire"))}')
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        check(wait(lambda: len(of('env_fire')) == 1, 10), 'Ctrl+Z takes the copy back in one step')
        select(fire['id'])
        ed.key('Delete', frames=8)
        check(wait(lambda: len(of('env_fire')) == 0, 10), 'Delete removes the fire')
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        check(wait(lambda: len(of('env_fire')) == 1, 10), 'Ctrl+Z brings it back')
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        n_sound = len(of('ambient_generic'))
        check(wait(lambda: len(of('env_fire')) == 1, 3) and n_sound == 1, 'the next undo is a different step')
        ed.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=8)

    # 5. «Проблемы»: no spawn → «Поставить» takes the tool; a spawn in a block and under the ground
    ed.key('Escape')
    ed.call(cmd='delete', ids=[x['id'] for x in of('info_player_start')])
    pr = problems()
    check(pr['counts'].get('no_spawn') == 1, f'«на карте нет точки появления» found: {pr["counts"]}')
    ed.call(cmd='ui', problems=True)
    ed.settle(10)
    print(ed.shot('5_no_spawn'))
    ed.click('problem:fix:0', frames=8)
    check(ed.ui().get('tool') == 'Thing' and ui_thing().get('kind') == 'spawn', f'«Поставить» takes the tool with the spawn: {ed.ui().get("tool")} {ui_thing().get("kind")}')
    ed.call(cmd='ui', problems=False)
    ed.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
    ed.settle(6)
    ed.click_at(*view_mid(0, 140), frames=8)
    sp2 = wait(lambda: of('info_player_start'), 10)
    check(sp2 and len(sp2) == 1, 'a click puts the spawn back')
    check(wait(lambda: problems()['counts'].get('no_spawn') is None, 10), 'the problem is gone')
    ed.key('Escape')
    if sp2:
        s = sp2[0]
        o = s['origin']
        box = ed.call(cmd='brush', op='box', lo=[o[0] - 48, o[1] - 48, o[2] + 8], hi=[o[0] + 48, o[1] + 48, o[2] + 120])
        pr = problems()
        stuck = [p for p in pr['items'] if p['kind'] == 'spawn_stuck']
        check(stuck and stuck[0]['id'] == s['id'] and 'блок' in stuck[0]['detail'], f'a spawn inside a block: {stuck}')
        ed.call(cmd='ui', problems=True)
        ed.settle(10)
        print(ed.shot('5_in_block'))
        ed.try_call(cmd='select', ids=[])
        ed.click(f'problem:row:{s["id"]}', frames=8)
        selected = [x['id'] for x in ed.call(cmd='list', selected=True)['entities']]
        check(selected == [s['id']], f'a click on the row picks the spawn: {selected}')
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        check(wait(lambda: not [p for p in problems()['items'] if p['kind'] == 'spawn_stuck'], 10), 'undoing the block clears it')
        ed.call(cmd='move', ids=[s['id']], to=[o[0], o[1], o[2] - 40])
        stuck = [p for p in problems()['items'] if p['kind'] == 'spawn_stuck']
        check(stuck and 'земл' in stuck[0]['detail'], f'a spawn under the ground: {stuck}')
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
        check(wait(lambda: not [p for p in problems()['items'] if p['kind'] == 'spawn_stuck'], 10), 'and moved back it is fine')
    ed.call(cmd='ui', problems=False)

    # 6. how a model behaves
    crate = 'models/props_junk/wood_crate001a.mdl'
    ed.call(cmd='place', model=crate, pos=[300, 300, 400], ground=True)
    m = wait(lambda: [x for x in ed.call(cmd='list', model='wood_crate001a')['entities']], 10)
    check(bool(m), 'a crate to switch')
    if m:
        select(m[0]['id'])
        check(has('card:kind:1', 10) is not None, 'the model card offers how it behaves')
        print(ed.shot('6_model_kind'))
        ed.click('card:kind:1', frames=8)
        # motion disabled (8) must survive; gravity-gun motion (64) means «hitbox render box» on a dynamic prop
        ed.call(cmd='set', ids=[m[0]['id']], kv={'spawnflags': '72'})
        c1 = ed.call(cmd='list', model='wood_crate001a')['entities'][0]['class']
        check(c1.startswith('prop_physics'), f'«Можно толкать» makes it prop_physics: {c1}')
        ed.click('card:kind:2', frames=8)
        c2 = ed.call(cmd='list', model='wood_crate001a')['entities'][0]['class']
        check(c2 == 'prop_dynamic', f'«Подвижная» makes it prop_dynamic: {c2}')
        ed.click('card:kind:1', frames=8)
    ed.key('Escape')

    # 7. a sound from «Ресурсы» starts placing it
    brook = wav(W + '/drop/ruchey.wav')
    ed.click('seg:Вещи', frames=6)
    ed.click('seg:Ресурсы', frames=6)
    ed.inp({'move': [700, 400]}, {'drag_file': brook}, {'drop': brook}, frames=6)
    rel = wait(lambda: next((e['rel'] for e in ed.call(cmd='assets', op='state')['entries'] if e['rel'].endswith('ruchey.wav')), None), 30)
    check(bool(rel), f'the sound came into the project: {rel}')
    ed.settle(10)
    if rel:
        ed.click(f'res:{rel}', frames=8)
        t = ui_thing()
        check(ed.ui().get('tool') == 'Thing' and t.get('kind') == 'sound' and t.get('sound', '').endswith('ruchey.wav'), f'its tile takes «Звук в точке» with it: {ed.ui().get("tool")} {t}')
        ed.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
        ed.settle(6)
        ed.click_at(*view_mid(80, 200), frames=8)
        own = wait(lambda: [x for x in of('ambient_generic') if x['id'] != (placed.get('sound') or {}).get('id')], 10)
        check(bool(own), 'a click puts the own sound')
        ed.key('Escape')
        if own:
            select(own[0]['id'])
            print(ed.shot('7_own_sound'))
            check(has('thing:sound:change', 10) is not None, 'its card offers «Сменить звук…»')

    # 8. save: only the new things are new; reopen keeps them
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    after = open(path, encoding='utf-8').read()
    bb, ab = blocks(before), blocks(after)
    keep = lambda bl: [b for n, b in bl if n not in ('versioninfo', 'viewsettings', 'cameras', 'cordons', 'cordon')]
    old_ents = [b for b in keep(bb) if not (b.startswith('entity') and kv(b).get('classname') == 'info_player_start')]
    new = [b for b in keep(ab) if b not in old_ents]
    gone = [b[:120] for b in old_ents if b not in keep(ab)]
    check(not gone, f'nothing of the map changed: {gone}')
    new_classes = sorted(kv(b).get('classname', '?') for b in new)
    want = sorted(['info_player_start', 'ambient_generic', 'ambient_generic', 'env_fire', 'env_smokestack', 'env_steam', 'env_spark', 'env_sprite', 'env_cubemap', 'prop_physics'])
    check(new_classes == want, f'only the new things were added: {new_classes}')
    by = {kv(b).get('classname'): kv(b) for b in new}
    snd = [kv(b) for b in new if kv(b).get('classname') == 'ambient_generic' and 'water' in kv(b).get('message', '')]
    check(snd and int(snd[0].get('spawnflags', '0')) & 32 == 32 and snd[0].get('radius') == '1250', f'«Повторять» off writes flag 32: {snd}')
    check(by.get('env_sprite', {}).get('model') == 'sprites/glow01.vmt', f'glow has its sprite: {by.get("env_sprite")}')
    check(by.get('env_smokestack', {}).get('SmokeMaterial', '').lower() == 'particle/smokestack.vmt', f'smoke has its material: {by.get("env_smokestack")}')
    check(by.get('prop_physics', {}).get('spawnflags') == '8', f'the crate kept «motion disabled» through the switches and lost only bit 64: {by.get("prop_physics")}')
    check(by.get('env_fire', {}).get('spawnflags') == '21', f'fire stays where it was put (flag 16): {by.get("env_fire")}')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    for k, cls in KINDS.items():
        check(len(of(cls)) >= 1, f'reopened: {cls} is there')

    # 9. a draft build carries them into the BSP
    ed.click('tool:Собрать', frames=10)
    has('build:go', 20)
    ed.click('build:mode:draft')
    ed.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 300:
        job = ed.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    print(ed.shot('9_built'))
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job.get("exit"), job.get("error"))}')
    bsps = sorted(glob.glob(W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bool(bsps), 'a BSP came out')
    if bsps:
        data = open(bsps[-1], 'rb').read()
        ents = B.lump(data, 0).decode('latin1', errors='replace')
        classes = re.findall(r'"classname" "([^"]+)"', ents)
        for cls in ('info_player_start', 'ambient_generic', 'env_fire', 'env_smokestack', 'env_steam', 'env_spark', 'env_sprite', 'prop_physics'):
            check(cls in classes, f'BSP entities carry {cls}')
        check(classes.count('ambient_generic') == 2 and 'ruchey.wav' in ents, 'both sounds, the own one by its file')
        check(len(B.lump(data, 42)) // 16 >= 1, f'the reflection point became a cubemap sample: {len(B.lump(data, 42)) // 16}')

    # 10. another map whose spawn has the same id: its card must not show this map's answer
    ed.key('Escape')
    sid = of('info_player_start')[0]['id']
    select(sid)
    check(has('thing:spawn:ok', 10) is not None, 'this map: the spawn stands free')
    text = open(path, encoding='utf-8').read()
    m2 = re.search(r'("classname" "info_player_start"[^{}]*?"origin" ")([-\d.]+) ([-\d.]+) ([-\d.]+)"', text)
    # outside the first map's project, so nothing of that project is laid over it
    os.makedirs(W + '/other', exist_ok=True)
    other = W + '/other/veschi_b.vmf'
    open(other, 'w', encoding='utf-8', newline='').write(text[:m2.start(2)] + f'{m2.group(2)} {m2.group(3)} {float(m2.group(4)) - 40:g}' + text[m2.end(4):])
    ed.call(cmd='open', path=other, force=True)
    ed.wait_loaded()
    time.sleep(1)
    sid2 = of('info_player_start')[0]['id']
    o2 = of('info_player_start')[0]['origin']
    check(abs(o2[2] - (float(m2.group(4)) - 40)) < 0.5, f'the other map opened as written: {o2}')
    check(sid2 == sid, f'the spawn of the other map has the same id: {sid} / {sid2}')
    select(sid2)
    check(has('thing:spawn:warn', 10) is not None and not ed.rect('thing:spawn:ok'), f'and its card says it is in the ground: {ui_thing().get("spawn")}')
    print(ed.shot('10_other_map'))
except Done:
    pass
finally:
    ed.stop()
if not nmlib.FAILS and not look:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'drop', 'other', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
