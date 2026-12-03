"""«Игровые объекты» by hand at scale 1.0: the catalogue chip opens them, ten kinds are put down by clicks on the
floor (weapon, ammo, health, armour, a zombie, hurt, push and hint zones, a teleport with its exit, a text in the
air); the saved VMF holds what the game needs (classes, keys, a trigger brush in the tool texture, the teleport's
target is its exit, the hint zone fires Display on its game_text); a teleport is one undo step; the card made
from the game's FGD edits exactly the key it shows (a number, a flag, a choice) on a foreign map's entities;
the untouched foreign entities are byte for byte the same after the save; «Другие объекты» finds a class and puts
it down; reopen keeps everything; the draft build has the entities in its BSP. Usage: assets_game.py [scale]"""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'game_{str(scale).replace(".", "")}'
install_copy()
NAME = 'rhgame'
FLOOR = 'DEV/DEV_MEASUREGENERIC01B'

FOREIGN = (
    'entity\n{\n\t"id" "500"\n\t"classname" "env_shake"\n\t"amplitude" "4"\n\t"radius" "500"\n\t"duration" "1"\n\t"frequency" "2.5"\n'
    '\t"spawnflags" "1"\n\t"targetname" "quake"\n\t"origin" "940 940 32"\n\teditor\n\t{\n\t\t"color" "200 0 0"\n\t\t"visgroupshown" "1"\n'
    '\t\t"visgroupautoshown" "1"\n\t\t"logicalpos" "[0 500]"\n\t}\n}\n'
    'entity\n{\n\t"id" "504"\n\t"classname" "env_shake"\n\t"amplitude" "9"\n\t"radius" "300"\n\t"duration" "2"\n\t"frequency" "40"\n'
    '\t"spawnflags" "5"\n\t"origin" "940 840 32"\n\teditor\n\t{\n\t\t"color" "200 0 0"\n\t\t"visgroupshown" "1"\n\t\t"visgroupautoshown" "1"\n'
    '\t\t"logicalpos" "[0 1000]"\n\t}\n}\n'
    'entity\n{\n\t"id" "501"\n\t"classname" "logic_relay"\n\t"targetname" "relay1"\n\t"spawnflags" "0"\n\tconnections\n\t{\n'
    '\t\t"OnTrigger" "quake,StartShake,,0,-1"\n\t\t"OnTrigger" "quake,StopShake,,2.5,1"\n\t}\n\t"origin" "940 740 32"\n\teditor\n\t{\n'
    '\t\t"color" "0 100 250"\n\t\t"visgroupshown" "1"\n\t\t"visgroupautoshown" "1"\n\t\t"logicalpos" "[0 1500]"\n\t}\n}\n'
    'entity\n{\n\t"id" "505"\n\t"classname" "prop_physics"\n\t"model" "models/props_c17/oildrum001.mdl"\n\t"spawnflags" "256"\n\t"angles" "0 0 0"\n\t"origin" "840 940 0"\n}\n'
)


def brush_ent(eid, cls, keys, solid):
    k = ''.join(f'\t"{a}" "{b}"\n' for a, b in keys)
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n{k}{solid}\teditor\n\t{{\n\t\t"color" "220 30 220"\n\t\t"visgroupshown" "1"\n\t\t"visgroupautoshown" "1"\n\t\t"logicalpos" "[0 2000]"\n\t}}\n}}\n'


def make_game_map():
    """An open yard 1024×1024 with a low fence, a spawn, a light and a few entities of a map made elsewhere."""
    d = f'{MAPS}/{NAME}'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    t = 16
    solids = [box(-t, -t, -t, 1024 + t, 1024 + t, 0, FLOOR, 2), box(-t, -t, 0, 0, 1024 + t, 64, WALL, 4), box(1024, -t, 0, 1024 + t, 1024 + t, 64, WALL, 5),
              box(0, -t, 0, 1024, 0, 64, WALL, 6), box(0, 1024, 0, 1024, 1024 + t, 64, WALL, 7)]
    ill = brush_ent(502, 'func_illusionary', [('rendermode', '0'), ('renderamt', '255'), ('rendercolor', '255 255 255')], box(880, 60, 0, 960, 140, 48, WALL, 9).replace('\tsolid', '\tsolid', 1))
    wall = brush_ent(506, 'func_wall', [('rendermode', '0'), ('renderamt', '255'), ('rendercolor', '255 255 255'), ('disablereceiveshadows', '0')], box(880, 200, 0, 960, 280, 48, WALL, 11))
    sky = 'tools/toolsskybox'
    skybox = [box(-64, -64, 512, 1088, 1088, 528, sky, 20), box(-64, -64, -64, 1088, 1088, -48, sky, 21), box(-64, -64, -48, -48, 1088, 512, sky, 22),
              box(1072, -64, -48, 1088, 1088, 512, sky, 23), box(-48, -64, -48, 1072, -48, 512, sky, 24), box(-48, 1072, -48, 1072, 1088, 512, sky, 25)]
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(solids + skybox) + '}\n'
           'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "512 120 8"\n}\n'
           'entity\n{\n\t"id" "101"\n\t"classname" "light_environment"\n\t"_light" "255 240 220 300"\n\t"_ambient" "120 130 150 60"\n\t"angles" "-60 30 0"\n\t"pitch" "-60"\n\t"origin" "512 512 400"\n}\n'
           + FOREIGN + ill + wall)
    open(f'{d}/{NAME}.vmf', 'w', newline='\r\n').write(vmf)
    json.dump({'format': 1, 'name': NAME, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{NAME}.rhproj', 'w'), indent=1)
    return f'{d}/{NAME}.vmf'


def vmf_entities(text):
    """(classname, block text, keys) of every top-level entity block, in file order."""
    out = []
    for m in re.finditer(r'^entity\r?\n\{\r?\n(.*?)^\}\r?\n', text, re.S | re.M):
        body = m.group(0)
        keys = {}
        depth = 0
        for line in body.splitlines()[2:]:
            s = line.strip()
            if s == '{':
                depth += 1
            elif s == '}':
                depth -= 1
            elif depth == 0:
                kv = re.match(r'^"([^"]*)" "([^"]*)"$', s)
                if kv:
                    keys.setdefault(kv.group(1), kv.group(2))
        out.append((keys.get('classname', ''), body, keys))
    return out


def conns(body):
    m = re.search(r'connections\r?\n\t\{\r?\n(.*?)\t\}', body, re.S)
    return re.findall(r'"([^"]+)" "([^"]+)"', m.group(1)) if m else []


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if pred():
            return True
        time.sleep(0.2)
    check(False, f'timed out: {what}')
    return False


vmf = make_game_map()
original = open(vmf, encoding='utf-8', newline='').read()
ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[512, 512, 1500], ang=[89.9, 90])
    ed.settle(8)
    ed.key('Escape', frames=3)
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:game', frames=8)
    rep = ed.call(cmd='ui')
    check(rep.get('tool') in ('Thing', 'thing') or (rep.get('thing') or {}).get('kind') is not None, f'«Игровые объекты» from the catalogue chip takes the tool: {rep.get("tool")}')
    wait(lambda: ((ed.call(cmd='ui').get('thing') or {}).get('fgd') or 0) > 300, 'the game\'s FGD read', 60)
    for g in ('player', 'weapons', 'npc', 'zones', 'doors', 'text', 'other'):
        check(ed.rect(f'thing:group:{g}') is not None, f'section {g} is shown')
    ed.shot('1_panel')

    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def ghost_at(x, y):
        ed.inp({'move': [x, y]}, frames=4)
        return (ed.call(cmd='ui').get('thing') or {}).get('ghost')

    # what one pixel is on the floor, from where the ghost lands under two pointer positions
    ed.click('thing:kind:armor', frames=4)
    g0 = ghost_at(cx, cy)
    g1 = ghost_at(cx + 100, cy - 100)
    check(g0 is not None and g1 is not None, f'the ghost follows the pointer over the floor: {g0} {g1}')
    kx = (g1[0] - g0[0]) / 100.0
    ky = (g1[1] - g0[1]) / -100.0

    def screen(x, y):
        return [cx + (x - g0[0]) / kx, cy - (y - g0[1]) / ky]

    def put(kind, x, y, variant=None, text=None, frames=8):
        ed.click(f'thing:kind:{kind}', frames=4)
        if variant:
            ed.click(f'thing:variant:{variant}', frames=4)
        if text is not None:
            ed.click('thing:text', frames=3)
            ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=2)
            ed.inp({'text': text}, frames=3)
            ed.key('Enter', frames=3)
        s = screen(x, y)
        ed.inp({'move': s}, frames=5)
        ed.inp({'click': 'left'}, frames=frames)

    spots = {'weapon': (160, 300), 'ammo': (300, 300), 'health': (440, 300), 'armor': (580, 300), 'npc': (720, 300),
             'hurt': (180, 560), 'push': (420, 560), 'teleport': (660, 560), 'message': (180, 820), 'hint': (420, 820)}
    put('weapon', *spots['weapon'], variant='weapon_shotgun')
    put('ammo', *spots['ammo'])
    put('health', *spots['health'], variant='item_healthvial')
    put('armor', *spots['armor'])
    put('npc', *spots['npc'], variant='npc_zombie')
    put('hurt', *spots['hurt'])
    put('push', *spots['push'])
    undo_before = ed.call(cmd='status').get('undo')
    put('teleport', *spots['teleport'], frames=10)
    tele = ed.call(cmd='list', **{'class': 'info_teleport_destination'})['entities']
    check(len(tele) == 1, f'the teleport put its exit down: {len(tele)}')
    ed.ctrl('z', frames=10)
    check(len(ed.call(cmd='list', **{'class': 'info_teleport_destination'})['entities']) == 0, 'one Ctrl+Z takes the teleport and its exit away')
    ed.ctrl('y', frames=10)
    check(len(ed.call(cmd='list', **{'class': 'info_teleport_destination'})['entities']) == 1, 'Ctrl+Y brings both back')
    put('message', *spots['message'], text='Колодец')
    put('hint', *spots['hint'], text='Найди ключ')
    ed.settle(6)
    ed.shot('2_placed')

    # the generated card of a foreign entity: a number, a flag
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    ed.call(cmd='select', ids=[500])
    ed.call(cmd='ui', panel='props')
    ed.settle(8)
    before = dict(ed.call(cmd='io', op='get', ent=500)['kv'])
    r = ed.wait_rect('fgd:amplitude')
    ed.shot('3_fgd_card')
    ed.click('fgd:amplitude', frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=2)
    ed.inp({'text': '7.5'}, frames=2)
    ed.key('Enter', frames=6)
    after = dict(ed.call(cmd='io', op='get', ent=500)['kv'])
    changed = {k for k in set(before) | set(after) if before.get(k) != after.get(k)}
    check(changed == {'amplitude'} and after.get('amplitude') == '7.5', f'the number field writes amplitude only: {changed} {after.get("amplitude")}')
    flag_rect = ed.rect('fgd:flag:4')
    check(flag_rect is not None, 'the flags of env_shake show as ticks')
    if flag_rect:
        ed.click('fgd:flag:4', frames=6)
        a2 = dict(ed.call(cmd='io', op='get', ent=500)['kv'])
        ch2 = {k for k in set(after) | set(a2) if after.get(k) != a2.get(k)}
        check(ch2 == {'spawnflags'} and a2.get('spawnflags') == '5', f'the tick sets bit 4 only: {ch2} {a2.get("spawnflags")}')

    # the options of a pushable model
    ed.key('Escape', frames=3)
    ed.call(cmd='select', ids=[505])
    ed.call(cmd='ui', panel='props')
    ed.settle(8)
    p0 = dict(ed.call(cmd='io', op='get', ent=505)['kv'])
    ok_p = ed.rect('card:phys:8') is not None
    check(ok_p, 'a pushable model shows its physics options')
    if ok_p:
        ed.click('card:phys:8', frames=6)
        p1 = dict(ed.call(cmd='io', op='get', ent=505)['kv'])
        chp = {k for k in set(p0) | set(p1) if p0.get(k) != p1.get(k)}
        check(chp == {'spawnflags'} and p1.get('spawnflags') == '264', f'«Заморожена» sets bit 8 only: {chp} {p1.get("spawnflags")}')
        ed.shot('3b_physics')

    # the generated card of a foreign brush entity: a choice
    ed.key('Escape', frames=3)
    ed.call(cmd='brush', op='select', ids=[9])
    ed.call(cmd='ui', panel='props')
    ed.settle(8)
    b0 = dict(ed.call(cmd='io', op='get', ent=502)['kv'])
    ok_rm = ed.rect('fgd:rendermode') is not None
    check(ok_rm, 'the brush card of func_illusionary shows «Render Mode» as a list')
    if ok_rm:
        ed.click('fgd:rendermode', frames=6)
        ed.shot('4_choice_open')
        ed.click('fgd:rendermode:2', frames=6)
        b1 = dict(ed.call(cmd='io', op='get', ent=502)['kv'])
        ch3 = {k for k in set(b0) | set(b1) if b0.get(k) != b1.get(k)}
        check(ch3 == {'rendermode'} and b1.get('rendermode') == '2', f'the list writes rendermode only: {ch3} {b1.get("rendermode")}')

    # a zone's hand-made card: the hurt zone burns
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    text = open(vmf, encoding='utf-8', newline='').read()
    E = vmf_entities(text)
    by = {}
    for c, body, k in E:
        by.setdefault(c, []).append((body, k))
    hurt = by.get('trigger_hurt', [])
    if hurt:
        sid = int(re.search(r'solid\r?\n\t\{\r?\n\t\t"id" "(\d+)"', hurt[0][0]).group(1))
        ed.call(cmd='brush', op='select', ids=[sid])
        ed.call(cmd='ui', panel='props')
        ed.settle(8)
        ed.click('game:hurt:type:8', frames=6)
        ed.shot('5_hurt_card')
        eid = int(hurt[0][1]['id'])
        hk = dict(ed.call(cmd='io', op='get', ent=eid)['kv'])
        check(hk.get('damagetype') == '8', f'«огнём» on the hurt card sets damagetype 8: {hk.get("damagetype")}')
    ed.key('Escape', frames=3)

    # «Другие объекты»: find a class by name and put it down
    ed.click('seg:Вещи', frames=4)
    ed.click('cat:game', frames=6)
    ed.click('thing:link:other', frames=6)
    ed.click('thing:find', frames=3)
    ed.inp({'text': 'env_shooter'}, frames=8)
    ok_o = ed.rect('thing:other:env_shooter') is not None
    check(ok_o, 'the search over the game\'s classes finds env_shooter')
    if ok_o:
        ed.click('thing:other:env_shooter', frames=4)
        ed.inp({'move': screen(660, 820)}, frames=5)
        ed.inp({'click': 'left'}, frames=8)
    ed.shot('6_other')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved again')
    text = open(vmf, encoding='utf-8', newline='').read()
    E = vmf_entities(text)
    by = {}
    for c, body, k in E:
        by.setdefault(c, []).append((body, k))

    def one(c):
        v = by.get(c, [])
        check(len(v) == 1, f'one {c} in the VMF: {len(v)}')
        return v[0] if v else (None, {})

    def on_floor(k, what, lo=0.0, hi=3.0):
        o = [float(x) for x in k.get('origin', '0 0 -99').split()]
        check(lo <= o[2] <= hi, f'{what} stands on the floor: z {o[2]}')

    for c in ('weapon_shotgun', 'item_ammo_smg1', 'item_healthvial', 'item_battery', 'npc_zombie'):
        b, k = one(c)
        if b:
            on_floor(k, c)
    b, k = one('trigger_hurt')
    if b:
        check('tools/toolstrigger' in b.lower(), 'the hurt zone is a brush in the trigger texture')
        check(k.get('damage') == '10' and int(k.get('spawnflags', '0')) & 1 == 1, f'hurt zone: 10 damage a half second, players: {k.get("damage")} {k.get("spawnflags")}')
    b, k = one('trigger_push')
    if b:
        check(re.fullmatch(r'0 \d+ 0', k.get('pushdir', '')) is not None and k.get('speed') == '400', f'push zone: pushdir {k.get("pushdir")} speed {k.get("speed")}')
    b, k = one('trigger_teleport')
    dest = by.get('info_teleport_destination', [])
    if b:
        names = [d[1].get('targetname') for d in dest]
        check(k.get('target') and k.get('target') in names, f'the teleport sends to its exit: target {k.get("target")} exits {names}')
    b, k = one('point_message')
    if b:
        check(k.get('message') == 'Колодец' and k.get('radius') == '256', f'point_message: {k.get("message")} radius {k.get("radius")}')
        o = [float(x) for x in k.get('origin', '0 0 0').split()]
        check(40 <= o[2] <= 56, f'the text hangs above the floor: z {o[2]}')
    hint = [x for x in by.get('trigger_multiple', []) if any(i.split(',')[1] == 'Display' for _, i in conns(x[0]))]
    texts = by.get('game_text', [])
    check(len(hint) == 1 and len(texts) == 1, f'a hint zone and its game_text: {len(hint)} {len(texts)}')
    if hint and texts:
        tgt = [i.split(',')[0] for e, i in conns(hint[0][0]) if e == 'OnStartTouch']
        check(tgt == [texts[0][1].get('targetname')], f'the zone fires Display on its text: {tgt} {texts[0][1].get("targetname")}')
        check(texts[0][1].get('message') == 'Найди ключ', f'game_text message: {texts[0][1].get("message")}')
    check(len(by.get('env_shooter', [])) == 1, f'env_shooter put down from «Другие объекты»: {len(by.get("env_shooter", []))}')
    # the foreign entities nobody touched are the same bytes as in the file the map came from
    orig_blocks = {k.get('id'): body for c, body, k in vmf_entities(original)}
    now_blocks = {k.get('id'): body for c, body, k in E}
    for i in ('504', '501', '506'):  # 505 was changed above
        check(orig_blocks.get(i) is not None and orig_blocks.get(i) == now_blocks.get(i), f'untouched foreign entity {i} is byte for byte the same')
    ed.stop()

    # reopened: everything is still there
    ed = Ed(tag + 'r', args=[vmf], scale=scale)
    ed.wait_loaded()
    for c in ('weapon_shotgun', 'npc_zombie', 'info_teleport_destination', 'point_message', 'game_text', 'env_shooter'):
        n = len(ed.call(cmd='list', **{'class': c})['entities'])
        check(n == 1, f'after reopening: {c} {n}')
    tid = int(by['trigger_teleport'][0][1]['id']) if by.get('trigger_teleport') else 0
    ok_t, got = ed.try_call(cmd='io', op='get', ent=tid)
    check(ok_t and str(got.get('class', '')).lower() == 'trigger_teleport', f'after reopening: the teleport zone {got if not ok_t else got.get("class")}')
    ed.call(cmd='camera', pos=[512, 300, 900], ang=[60, 90])
    ed.settle(10)
    ed.shot('7_reopened')

    # draft build: the entities are in the BSP
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'draft build finished: exit {s.get("exit")} {s.get("error")}')
    bsp = W + f'/out/{NAME}/{NAME}.bsp'
    if os.path.isfile(bsp):
        ent_text = bsp_lump(open(bsp, 'rb').read(), 0).decode('utf-8', 'replace')
        for c in ('weapon_shotgun', 'item_ammo_smg1', 'item_healthvial', 'item_battery', 'npc_zombie', 'trigger_hurt', 'trigger_push', 'trigger_teleport',
                  'info_teleport_destination', 'point_message', 'game_text', 'trigger_multiple', 'env_shooter', 'env_shake', 'logic_relay', 'prop_physics'):
            check(f'"classname" "{c}"' in ent_text, f'BSP has {c}')
        tl = re.search(r'\{[^{}]*"classname" "trigger_teleport"[^{}]*\}', ent_text)
        check(tl is not None and re.search(r'"model" "\*\d+"', tl.group(0)) is not None, 'the teleport is a brush model in the BSP')
        log = open(W + f'/out/{NAME}/{NAME}.log', encoding='utf-8', errors='replace').read() if os.path.isfile(W + f'/out/{NAME}/{NAME}.log') else ''
        check('leaked' not in log.lower(), 'no leak')
    else:
        check(False, 'no BSP')
finally:
    ed.stop()
finish()
if not FAILS:
    shutil.rmtree(f'{MAPS}/{NAME}', ignore_errors=True)
