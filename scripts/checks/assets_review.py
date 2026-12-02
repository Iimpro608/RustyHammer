"""Game cards and prefab wires by hand at scale 1.0. The catalogue answers while the game's FGD is read; a key
written twice in an entity is edited on its card and both copies carry the new value in the saved file; a button
wired to a door it is saved without asks first, «Добавить в выделение» takes the door in, and the lamp the door
lights, and the piece is saved with them, «Сохранить без них» saves the button alone; put down on another map, the lone button says once which
wire is empty there. Usage: assets_review.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'review_{str(scale).replace(".", "")}'
install_copy()
PREF = W + '/lad/RustyHammer/prefabs'
shutil.rmtree(PREF, ignore_errors=True)


def brush_ent(eid, cls, keys, solid, conn=''):
    k = ''.join(f'\t"{a}" "{b}"\n' for a, b in keys)
    c = f'\tconnections\n\t{{\n{conn}\t}}\n' if conn else ''
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n{k}{c}{solid}}}\n'


EXTRA = (brush_ent(400, 'func_door', [('targetname', 'vorota_1'), ('speed', '100'), ('movedir', '0 0 0'), ('spawnflags', '0')], box(200, 200, 0, 264, 216, 96, WALL, 40),
                   '\t\t"OnOpen" "lampa,TurnOn,,0,-1"\n')
         + 'entity\n{\n\t"id" "602"\n\t"classname" "light"\n\t"targetname" "lampa"\n\t"_light" "255 200 120 200"\n\t"origin" "232 160 80"\n}\n'
         + brush_ent(401, 'func_button', [('targetname', 'knopka'), ('speed', '5'), ('wait', '3'), ('spawnflags', '256')], box(300, 200, 0, 332, 232, 16, WALL, 41),
                     '\t\t"OnPressed" "vorota_1,Open,,0,-1"\n')
         + 'entity\n{\n\t"id" "600"\n\t"classname" "env_shake"\n\t"amplitude" "4"\n\t"radius" "500"\n\t"duration" "1"\n\t"frequency" "2.5"\n'
           '\t"amplitude" "6"\n\t"spawnflags" "1"\n\t"origin" "120 400 32"\n}\n')

vmf = make_map('rhrev', EXTRA, roof=False)
ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(8)

    # the catalogue keeps answering while the descriptions are read
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    t_click = time.time()
    ed.click('cat:game', frames=1)
    slowest, n = 0.0, 0
    while time.time() - t_click < 4:
        t = time.time()
        rep = ed.call(cmd='ui')
        slowest = max(slowest, time.time() - t)
        n += 1
        if ((rep.get('thing') or {}).get('fgd') or 0) > 300 and n > 5:
            break
    check(((ed.call(cmd='ui').get('thing') or {}).get('fgd') or 0) > 300, 'the game\'s FGD is read')
    check(slowest < 0.5, f'the window answered every ask while it was read: slowest {slowest * 1000:.0f} ms of {n}')
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)

    # a key written twice: the card edits it and both copies carry the value
    ed.call(cmd='select', ids=[600])
    ed.call(cmd='ui', panel='props')
    ed.settle(8)
    ed.wait_rect('fgd:amplitude')
    ed.shot('1_twice_card')
    ed.click('fgd:amplitude', frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=2)
    ed.inp({'text': '7.5'}, frames=2)
    ed.key('Enter', frames=6)
    kv = ed.call(cmd='io', op='get', ent=600)['kv']
    amps = [v for k, v in kv if k.lower() == 'amplitude']
    check(amps == ['7.5', '7.5'], f'both copies of the key take the edit: {amps}')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    text = open(vmf, encoding='utf-8', newline='').read()
    shake = [e for e in ents_of(text) if e['class'] == 'env_shake'][0]
    check(re.findall(r'"amplitude" "([^"]*)"', shake['body']) == ['7.5', '7.5'], f'the file says 7.5 in both: {re.findall(r"amplitude.*", shake["body"])}')

    # a button saved without the door it opens
    screen = floor_map(ed)
    ed.inp({'move': screen(316, 216)}, {'wait': 2}, {'click': 'left'}, frames=6)
    check(ed.call(cmd='brush', op='info').get('ids') == [41], 'the button is chosen by a click')
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.click('brush:prefab', frames=6)
    ed.wait_rect('prefab:name')
    ed.click('prefab:name', frames=3)
    ed.inp({'text': 'Кнопка с воротами'}, frames=3)
    ed.click('prefab:save', frames=10)
    r = ed.wait_rect('prefab:outside:add')
    ed.shot('2_outside_asked')
    check(r is not None and ed.call(cmd='prefab', op='list') == [], 'saving asks first about the door left out, nothing written yet')
    ed.click('prefab:outside:add', frames=8)
    ed.wait_rect('prefab:name')
    check(sorted(ed.call(cmd='brush', op='info').get('ids') or []) == [40, 41], f'«Добавить в выделение» takes the door in: {ed.call(cmd="brush", op="info").get("ids")}')
    toast = ed.call(cmd='ui').get('toast') or ''
    check('Добавлено в заготовку: 2 вещи' in toast, f'it says how many it took in, the door and the lamp it lights one wire further: {toast}')
    ed.shot('3_door_added')
    ed.click('prefab:save', frames=10)
    lst = ed.call(cmd='prefab', op='list')
    check(len(lst) == 1 and lst[0]['name'] == 'Кнопка с воротами' and lst[0]['things'] == 3, f'saved with the door and the lamp: {lst}')

    # and once more without it
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    ed.inp({'move': screen(316, 216)}, {'wait': 2}, {'click': 'left'}, frames=6)
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.click('brush:prefab', frames=6)
    ed.wait_rect('prefab:name')
    ed.click('prefab:name', frames=3)
    ed.inp({'text': 'Кнопка одна'}, frames=3)
    ed.click('prefab:save', frames=10)
    ed.wait_rect('prefab:outside:keep')
    ed.click('prefab:outside:keep', frames=10)
    lst = ed.call(cmd='prefab', op='list')
    lone = [p for p in lst if p['name'] == 'Кнопка одна']
    check(len(lst) == 2 and lone and lone[0]['things'] == 1, f'«Сохранить без них» saves the button alone: {lst}')
    ed.stop()

    # on another map the lone button says which wire is empty there, once
    vmf2 = make_map('rhrev2', roof=False)
    ed = Ed(tag + 'b', args=[vmf2], scale=scale)
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(8)
    screen = floor_map(ed)
    hold_and_put(ed, screen, lone[0]['slug'] if lone else '', 256, 300, 0)
    ed.settle(4)
    toast = (ed.call(cmd='ui').get('toast') or '')
    ed.shot('4_missing_said')
    check('«vorota_1»' in toast and toast.count('vorota_1') == 1, f'the copy says once that its wire to vorota_1 is empty: {toast}')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved on the other map')
    b = [e for e in ents_of(open(vmf2, encoding='utf-8', newline='').read()) if e['class'] == 'func_button']
    check(len(b) == 1 and [i.split(',')[0] for _, i in b[0]['conn']] == ['vorota_1'], f'the wire is kept, nothing dropped: {b[0]["conn"] if b else None}')
finally:
    ed.stop()
finish()
if not FAILS:
    for n in ('rhrev', 'rhrev2'):
        shutil.rmtree(f'{MAPS}/{n}', ignore_errors=True)
