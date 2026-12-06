"""«Объекты» from the first screen of a new map, through real input: the tile on the strip opens the catalogue of
everything placed for the game, grouped in plain words, with a search that knows Russian words and the game's
class names. A player start, a zombie, a door, a model from the catalogue and one class through «Любой объект
игры» go down by clicks; a block becomes a trigger through «Сделать объектом игры…»; the thing of the game is
changed in its card (a number and a flag), moved, turned, copied, deleted, undone and redone. The saved VMF has the
classes, keys and places; reopened and saved again it is the same file; keys the editor does not know in a foreign
map stay as written; a draft build carries them all into the BSP entity lump.
Usage: things_entry.py [scale].  Own sandbox scratchpad/sbthings2, exe from WF_EXE; deleted when everything passed."""
import os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, blocks, vmf_ents, by_class  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbthings2', scale)
ed = R.ed
SECTIONS = ['player', 'light', 'props', 'npc', 'weapons', 'sound', 'zones', 'doors', 'fire', 'rope', 'text', 'other']


def of(cls):
    return ed.call(cmd='list', **{'class': cls}, limit=500)['entities']


def ids(cls):
    return {e['id'] for e in of(cls)}


def view_mid(dx=0.0, dy=0.0):
    v = ed.ui()['view_rect']
    return [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + dy]


def thing():
    return ed.ui().get('thing') or {}


def typed(mark, text, enter=False, card=False):
    if card:
        R.cclick(mark, frames=4)
    else:
        ed.click(mark, frames=4)
    steps = [{'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}]
    if text:
        steps.append({'text': text})
    if enter:
        steps.append({'key': 'Enter'})
    ed.inp(*steps, frames=8)


def put(cls, at, what):
    """A click in the view puts one `cls`; returns it."""
    before = ids(cls)
    ed.inp({'move': view_mid(*at)}, frames=6)
    ed.click_at(*view_mid(*at), frames=8)
    new = R.wait(lambda: [e for e in of(cls) if e['id'] not in before], 10)
    check(bool(new) and len(new) == 1, f'{what}: one click puts one {cls}')
    return new[0] if new else None


def marker_xy(i):
    for m in ed.ui().get('markers') or []:
        if m[0] == i:
            z = ed.ui().get('zoom') or 1.0
            return [m[1] / z, m[2] / z]
    return None


def pick(i, what, model=False):
    """Selects a thing by a click on its marker in the view, a model by a click on its middle."""
    ed.key('Escape', frames=4)
    ed.call(cmd='select', clear=True)
    ed.settle(6)
    if model:
        b = ent(i)['box']
        p = R.px([(b[0][k] + b[1][k]) / 2 for k in range(3)])
    else:
        p = R.wait(lambda: marker_xy(i), 10)
        check(p is not None, f'{what}: its marker is drawn in the view')
    if p:
        ed.click_at(*p, frames=8)
    got = [e['id'] for e in ed.call(cmd='list', selected=True)['entities']]
    check(got == [i], f'{what}: a click on it selects it ({got})')
    tab = next((k for k in ed.rects() if k.startswith('seg:Свойства')), None)
    if tab:
        ed.click(tab, frames=6)


def seg(name):
    k = next((k for k in ed.rects() if k.startswith(f'seg:{name}')), None)
    check(k is not None, f'«{name}» on the top bar')
    if k:
        ed.click(k, frames=10)


def ent(i):
    return ed.call(cmd='list', expr=f'id={i}', limit=1)['entities'][0]


try:
    R.new_map('Объекты')
    R.cam([0, -900, 500], [30, 90])

    # 1. the first screen: «Объекты» on the strip, one click opens the catalogue
    print(ed.shot('1_fresh'))
    check(ed.rect('group:game') is not None and ed.rect('tool:Объекты') is not None, 'the strip of a new map has «Объекты»')
    ed.click('group:game', frames=8)
    check(ed.ui().get('tool') == 'Thing', f'«Объекты» takes the catalogue at once: {ed.ui().get("tool")}')
    check(ed.rect('group:row:game') is None, 'no row of one tile beside it')
    missing = [g for g in SECTIONS if not ed.rect(f'thing:group:{g}')]
    check(not missing, f'every section is there: missing {missing}')
    check(all(ed.rect(f'thing:link:{k}') for k in ('light', 'models', 'other')), 'light, models and «Любой объект игры» are tiles of the catalogue')
    check((thing().get('fgd') or 0) > 300, f'the game\'s descriptions are read: {thing().get("fgd")} classes')
    print(ed.shot('1_catalogue'))

    # 2. search by Russian words and by class names
    typed('thing:find', 'зомби')
    check(ed.rect('thing:kind:npc') is not None and ed.rect('thing:kind:spawn') is None, '«зомби» finds the creatures and only them among the tiles')
    check(ed.rect('thing:found:npc_zombie') is not None, '«зомби» also finds npc_zombie of the game')
    typed('thing:find', 'npc_zombie')
    check(ed.rect('thing:found:npc_zombie') is not None, 'the class name npc_zombie is found')
    typed('thing:find', 'дверь')
    check(ed.rect('thing:kind:mech_slide') is not None and ed.rect('thing:kind:mech_swing') is not None, '«дверь» finds the doors')
    print(ed.shot('2_search_door'))
    typed('thing:find', '')

    # 3. a player start, a zombie
    spawn0 = ids('info_player_start')
    ed.click('thing:kind:spawn', frames=4)
    sp = put('info_player_start', (-260, 140), 'player start')
    ed.click('thing:kind:npc', frames=4)
    ed.click('thing:variant:npc_zombie', frames=4)
    zb = put('npc_zombie', (-120, 140), 'zombie')

    # 4. one class through «Любой объект игры», found by its name
    typed('thing:find', 'env_shake')
    ed.click('thing:found:env_shake', frames=6)
    check(thing().get('kind') == 'other' and thing().get('class') == 'env_shake', f'the found row takes env_shake: {thing()}')
    print(ed.shot('4_any_object'))
    sh = put('env_shake', (20, 140), 'env_shake')
    typed('thing:find', '')

    # 5. a door from «Двери и кнопки»
    ed.click('thing:kind:mech_slide', frames=4)
    print(ed.shot('5_door_ghost'))
    ed.try_call(cmd='brush', op='select', ids=[])
    ed.inp({'move': view_mid(180, 140)}, frames=6)
    ed.click_at(*view_mid(180, 140), frames=10)
    door_b = R.wait(lambda: R.picked(), 10) or []
    door = R.owner(door_b[0]) if len(door_b) == 1 else {}
    check(door.get('class') == 'func_door', f'door: one click puts one block that is a func_door: {door_b} {door}')
    if door_b:
        ed.call(cmd='brush', op='select', ids=door_b)
        lo, hi = ed.call(cmd='brush', op='info')['bounds']
        size = sorted(round(hi[k] - lo[k]) for k in range(2)) + [round(hi[2] - lo[2])]
        g = R.ground_z((lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2)
        check(size == [8, 64, 112] and abs(lo[2] - g) <= 2, f'the door is 64×8×112 and stands on the ground: {size}, bottom {lo[2]:.1f}, ground {g:.1f}')
    ed.key('Escape', frames=4)

    # 6. a model from the catalogue
    if ed.ui().get('tool') != 'Thing':
        ed.click('group:game', frames=8)
    ed.click('thing:link:models', frames=8)
    check(ed.ui().get('tool', '').startswith('Place'), f'«Модель из каталога» takes placing from the catalogue: {ed.ui().get("tool")}')
    R.wait(lambda: ed.rect('cat:search'), 60)
    typed('cat:search', 'wood_crate')
    rows = R.wait(lambda: [r for r in (ed.ui().get('cat_rows') or []) if 'crate' in r['model']], 90) or []
    check(bool(rows), f'the catalogue finds a crate: {[r["model"] for r in rows[:3]]}')
    ed.settle(10)
    i = next((k for k, r in enumerate(ed.ui().get('cat_rows') or []) if 'crate' in r['model']), 0)
    ed.click(f'model:{i}', frames=8)
    check('crate' in ed.ui().get('tool', ''), f'a crate in hand: {ed.ui().get("tool")}')
    props0 = ids('prop_static') | ids('prop_physics') | ids('prop_dynamic')
    ed.click_at(*view_mid(0, 230), frames=10)
    props = R.wait(lambda: [e for c in ('prop_static', 'prop_physics', 'prop_dynamic') for e in of(c) if e['id'] not in props0], 10) or []
    check(len(props) == 1 and 'crate' in props[0].get('model', ''), f'a click puts the crate: {props}')
    crate = props[0] if props else None
    ed.key('Escape', frames=6)
    if crate:
        pick(crate['id'], 'crate', model=True)
        R.cclick('card:kind:1')
        check(ent(crate['id'])['class'].startswith('prop_physics'), 'the crate can be pushed: prop_physics')

    # 7. a block made a trigger: «Сделать объектом игры…»
    gz = R.ground_z(-300, 400)
    b = R.new_box([-364, 336, gz], [-236, 464, gz + 96])
    R.cam([-300, 0, gz + 300], [35, 90])
    ed.call(cmd='select', clear=True)
    R.click3([-300, 400, gz + 96])
    check(R.picked() == [b], f'a click picks the block: {R.picked()}')
    tab = next((k for k in ed.rects() if k.startswith('seg:Свойства')), None)
    if tab:
        ed.click(tab, frames=6)
    R.cclick('brush:any_class')
    typed('brush:any_class:find', 'trigger_once', card=True)
    R.cclick('brush:any_class:trigger_once')
    # the block comes back under a new id inside its new owner, and stays picked
    now = lambda: (R.picked() or [None])[0]
    trig = R.wait(lambda: now() and R.owner(now()).get('class') == 'trigger_once' and R.owner(now()), 10) or {}
    check(bool(trig) and len(R.picked()) == 1, f'the block became trigger_once: {R.picked()} {now() and R.owner(now())}')
    print(ed.shot('7_trigger_card'))
    R.cam([0, -900, 500], [30, 90])

    # 8. env_shake changed in its card: a number and a flag
    if sh:
        pick(sh['id'], 'env_shake')
        print(ed.shot('8_shake_card'))
        f0 = int(R.head(sh['id']).get('spawnflags', '0'))
        R.cclick('fgd:amplitude')
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '8'}, {'key': 'Enter'}, frames=8)
        check(R.wait(lambda: R.head(sh['id']).get('amplitude') == '8', 10), f'the amplitude typed in the card: {R.head(sh["id"]).get("amplitude")}')
        R.cclick('fgd:flag:1')
        f1 = int(R.head(sh['id']).get('spawnflags', '0'))
        check(f1 == f0 ^ 1, f'the tick of flag 1 switches only that bit: {f0} → {f1}')

        # 9. moved, turned, copied, deleted, undone, redone
        o0 = ent(sh['id'])['origin']
        p = marker_xy(sh['id'])
        if p:
            ed.inp({'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [p[0] + 80, p[1] + 20], 'ms': 400}}, {'release': 'left'}, frames=10)
        o1 = ent(sh['id'])['origin']
        check(abs(o1[0] - o0[0]) + abs(o1[1] - o0[1]) > 16, f'dragged across the ground: {o0} → {o1}')
        seg('Полный')
        R.cclick('axis:Поворот:1')
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '90'}, {'key': 'Enter'}, frames=8)
        check(R.wait(lambda: abs((ent(sh['id']).get('angles') or [0, 0, 0])[1] - 90) < 0.5, 10), f'turned to 90°: {ent(sh["id"]).get("angles")}')
        seg('Простой')
        pick(sh['id'], 'env_shake')
        R.ctrl('d')
        check(R.wait(lambda: len(of('env_shake')) == 2, 10), 'Ctrl+D copies it')
        R.ctrl('z')
        check(R.wait(lambda: len(of('env_shake')) == 1, 10), 'Ctrl+Z takes the copy back')
        pick(sh['id'], 'env_shake')
        ed.key('Delete', frames=8)
        check(R.wait(lambda: len(of('env_shake')) == 0, 10), 'Delete removes it')
        R.ctrl('z')
        check(R.wait(lambda: len(of('env_shake')) == 1, 10), 'Ctrl+Z brings it back')
        R.ctrl('y')
        check(R.wait(lambda: len(of('env_shake')) == 0, 10), 'Ctrl+Y deletes it again')
        R.ctrl('z')
        check(R.wait(lambda: len(of('env_shake')) == 1, 10), 'and Ctrl+Z brings it back again')
        print(ed.shot('9_after_undo'))

    # 10. saved: classes, keys and places
    R.save()
    text = open(R.path, encoding='utf-8').read()
    ents = vmf_ents(text)
    R.kept_as_written()
    starts = [e for e in by_class(ents, 'info_player_start')]
    check(len(starts) == len(spawn0) + 1, f'the VMF has the new player start: {len(starts)}')
    if sp:
        o = sp['origin']
        g = R.ground_z(o[0], o[1])
        check(0 <= o[2] - g <= 3, f'the player start stands on the ground: z {o[2]:.1f}, ground {g:.1f}')
    zs = by_class(ents, 'npc_zombie')
    check(len(zs) == 1 and zs[0]['kv'].get('origin'), f'the zombie is saved with its place: {zs}')
    shs = by_class(ents, 'env_shake')
    check(len(shs) == 1 and shs[0]['kv'].get('amplitude') == '8' and shs[0]['kv'].get('angles', '').split()[1:2] == ['90'], f'env_shake keeps 8 and its turn: {shs and shs[0]["kv"]}')
    check(bool(shs) and all(k in shs[0]['kv'] for k in ('radius', 'duration', 'frequency')), f'env_shake has the game\'s defaults: {shs and shs[0]["kv"]}')
    ds = by_class(ents, 'func_door')
    check(len(ds) == 1 and ds[0]['solids'] == 1 and ds[0]['kv'].get('spawnflags'), f'the door is a block entity with its keys: {ds}')
    ts = by_class(ents, 'trigger_once')
    check(len(ts) == 1 and ts[0]['solids'] == 1 and int(ts[0]['kv'].get('spawnflags', '0')) & 1, f'the trigger has its block and «Clients»: {ts}')
    tb = [b for n, b in blocks(text) if n == 'entity' and '"trigger_once"' in b]
    check(len(tb) == 1 and 'toolstrigger' in tb[0].lower() and len(re.findall(r'"material"', tb[0])) == tb[0].lower().count('toolstrigger'), 'the trigger wears the trigger texture on every side')
    ps = [e for e in by_class(ents, 'prop_physics') if 'crate' in e['kv'].get('model', '')]
    check(len(ps) == 1, f'the crate is saved: {ps}')

    # 11. reopened and saved again: the same file
    R.reopen()
    for cls, n in (('npc_zombie', 1), ('env_shake', 1)):
        check(len(of(cls)) == n, f'reopened: {cls} ×{n}')
    for cls, i in (('func_door', door.get('id')), ('trigger_once', trig and trig.get('id'))):
        check(i is not None and R.head(i).get('classname') == cls, f'reopened: {cls} is there')
    ed.call(cmd='save')
    R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 30)
    time.sleep(2)
    again = open(R.path, encoding='utf-8').read()
    check(again == text, 'saved again after reopening it is the same file')

    # 12. keys the editor does not know stay as written
    foreign = R.W + '/maps/chuzhaya.vmf'
    m = re.search(r'"classname" "env_shake"\r?\n', text)
    nl = '\r\n' if '\r\n' in text else '\n'
    unknown = f'entity{nl}{{{nl}\t"id" "990001"{nl}\t"classname" "zz_custom_thing"{nl}\t"zz_key" "a b  c"{nl}\t"origin" "10 20 30"{nl}}}{nl}'
    ftext = text[:m.end()] + f'\t"zz_note" "оставить как есть"{nl}' + text[m.end():]
    ftext = ftext.replace(f'cameras{nl}', unknown + f'cameras{nl}', 1)
    open(foreign, 'w', encoding='utf-8', newline='').write(ftext)
    ed.call(cmd='open', path=foreign, force=True)
    ed.wait_loaded()
    time.sleep(1)
    sh2 = of('env_shake')[0]
    pick(sh2['id'], 'env_shake of the foreign map')
    R.cclick('fgd:amplitude')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '9'}, {'key': 'Enter'}, frames=8)
    R.wait(lambda: R.head(sh2['id']).get('amplitude') == '9', 10)
    ed.key('Escape')
    R.ctrl('s')
    R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 30)
    out = open(foreign, encoding='utf-8').read()
    check('"zz_note" "оставить как есть"' in out and '"amplitude" "9"' in out, 'a key the editor does not know stays beside the changed one')
    check(unknown in out, 'an entity of an unknown class stays byte for byte')
    ed.call(cmd='open', path=R.path, force=True)
    ed.wait_loaded()
    time.sleep(1)

    # 13. a draft build carries them into the BSP
    bents = R.draft()
    got = {e['kv'].get('classname') for e in bents}
    for cls in ('info_player_start', 'npc_zombie', 'env_shake', 'func_door', 'trigger_once', 'prop_physics'):
        check(cls in got, f'BSP entities carry {cls}')
    bs = by_class(bents, 'env_shake')
    check(bool(bs) and bs[0]['kv'].get('amplitude') == '8', f'with its keys: {bs and bs[0]["kv"]}')
    print(ed.shot('13_built'))
finally:
    R.done()
