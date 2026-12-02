"""«Рычаг» and the button as a switch, on a map from «Новая карта», through input.

A block's card makes it a lever (func_rot_button turning about its bottom, a switch from the start); its moments
are «Когда включили» / «Когда выключили»; each gets a light: «Зажечь» / «Потушить» by a click on the lamp. A second
block becomes a button, «как выключатель» makes it the switch a map like rp_duskfall uses (flags 1057, wait -1),
«Вид: рычаг» turns it into a lever and «Вид: кнопка» back. Save: the file only gains, and the VMF holds exactly
the recipe (classes, keys, each output row, targets that resolve to one named lamp); reopen shows the same card;
a draft build has the same chain in the BSP entity lump.
Usage: mech_lever.py [scale]. Sandbox scratchpad/sbmech_lever, exe from WF_EXE (default mechtarget release)."""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_lever', scale)
ed = R.ed

try:
    R.new_map('Рычаг')
    g = round(max(R.ground_z(x, y) for x in (0, 16, 200, 216) for y in (0, 8)))
    A = R.new_box([0, 0, g - 8], [16, 8, g + 48])
    Bx = R.new_box([200, 0, g - 8], [216, 8, g + 24])
    lamp = R.place('light', [8, 160, g + 100])
    check(lamp is not None, f'a lamp is placed: {lamp}')
    R.cam([8, -260, g + 60], [6, 90])

    # 1. the block becomes a lever, a switch from the start
    R.click3((8, 0, g + 30))
    check(R.picked() == [A], 'a click picks the block')
    check(ed.rect('mech:make:lever') is not None, 'the card offers «Рычаг»')
    print(ed.shot('1_offer'))
    R.cclick('mech:make:lever', frames=10)
    o = R.owner(R.picked()[0]) if R.picked() else {}
    lever = o.get('id')
    check(o.get('class') == 'func_rot_button', f'«Рычаг» makes a func_rot_button: {o}')
    k = R.head(lever) if lever else {}
    check(k.get('origin') == f'8 4 {g - 8}' and k.get('spawnflags') == '1120' and k.get('distance') == '45' and k.get('wait') == '-1',
          f'it turns about its bottom along X, a switch used with E: {k}')
    check(ed.rect('mech:switch:on') and ed.rect('mech:look:lever') and ed.rect('mech:num:distance') and ed.rect('mech:preview'),
          'its card: look, switch, angle, show the motion')
    j = R.links(lever)
    # the moments the card offers: a switch has no plain «Когда нажали»
    check([m[0] for m in j['moments']] == ['Когда включили', 'Когда выключили'], f'moments read: {j["moments"]}')
    check(ed.rect('mech:moment:0') and ed.rect('mech:moment:1'), 'two moments offered: включили / выключили')
    print(ed.shot('1_lever_card'))

    # 2. «Когда включили» → the lamp → «Зажечь»; «Когда выключили» → «Потушить»
    for i, act in ((0, 'TurnOn'), (1, 'TurnOff')):
        R.cclick(f'mech:moment:{i}', frames=4)
        R.cclick('mech:add', frames=6)
        R.cam([8, -60, g + 160], [20, 90])
        R.click3((8, 160, g + 100))
        check(ed.rect(f'mech:act:{act}') is not None, f'the lamp is taken: {act} offered')
        R.cclick(f'mech:act:{act}', frames=10)
        R.cam([8, -260, g + 60], [6, 90])
    j = R.links(lever)
    rows = [(l['row']['event'], l['row']['input']) for l in j['links']]
    check(rows == [('OnIn', 'TurnOn'), ('OnOut', 'TurnOff')], f'two rows: {rows}')
    check([l['moment'] for l in j['links']] == ['Когда включили', 'Когда выключили'], f'in plain words: {[l["moment"] for l in j["links"]]}')
    print(ed.shot('2_links'))
    R.cclick('mech:preview', frames=2)
    time.sleep(0.35)
    print(ed.shot('2_preview'))
    ed.key('Escape')

    # 3. a button as a switch, then a lever and back
    R.cam([208, -260, g + 60], [6, 90])
    R.click3((208, 0, g + 10))
    check(R.picked() == [Bx], 'the second block is picked')
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(R.head(btn).get('classname') == 'func_button' if btn else False, 'a button')
    R.cclick('mech:switch:on', frames=8)
    k = R.head(btn)
    check(k.get('spawnflags') == '1057' and k.get('wait') == '-1', f'«как выключатель»: flags 1057, wait -1: {k}')
    R.cclick('mech:look:lever', frames=8)
    k = R.head(btn)
    check(k.get('classname') == 'func_rot_button' and k.get('spawnflags') == '1120' and k.get('origin') == f'208 4 {g - 8}' and 'movedir' not in k,
          f'«Вид: рычаг»: a lever, still a switch, not «not solid»: {k}')
    print(ed.shot('3_button_lever'))
    R.cclick('mech:look:button', frames=8)
    k = R.head(btn)
    check(k.get('classname') == 'func_button' and k.get('spawnflags') == '1057' and 'origin' not in k and 'distance' not in k,
          f'«Вид: кнопка» again: {k}')
    ed.key('Escape')

    # 4. save: the recipe in the file
    R.save()
    R.kept_as_written()
    ents = vmf_ents(open(R.path, encoding='utf-8').read())
    lv = [e for e in by_class(ents, 'func_rot_button')]
    check(len(lv) == 1, f'one lever in the file: {len(lv)}')
    lights = [e for e in by_class(ents, 'light') if e['kv'].get('targetname')]
    check(len(lights) == 1, f'the lamp got a name: {[e["kv"] for e in lights]}')
    if lv and lights:
        tn = lights[0]['kv']['targetname']
        kv = lv[0]['kv']
        check({k: kv.get(k) for k in ('origin', 'distance', 'speed', 'wait', 'spawnflags')} == {'origin': f'8 4 {g - 8}', 'distance': '45', 'speed': '90', 'wait': '-1', 'spawnflags': '1120'},
              f'lever keys: {kv}')
        check(lv[0]['solids'] == 1, 'the lever keeps its block')
        check(lv[0]['out'] == [('OnIn', tn, 'TurnOn', '', '0', '-1'), ('OnOut', tn, 'TurnOff', '', '0', '-1')], f'lever rows: {lv[0]["out"]}')
    bt = by_class(ents, 'func_button')
    check(len(bt) == 1 and bt[0]['kv'].get('spawnflags') == '1057' and bt[0]['kv'].get('wait') == '-1', f'the switch button: {[e["kv"] for e in bt]}')
    names, dangling = names_ok(ents)
    check(not dangling and all(len(v) == 1 for v in names.values()), f'targets resolve, names unique: {dangling} {names}')

    # 5. reopen: the same card
    R.reopen()
    R.cam([8, -260, g + 60], [6, 90])
    R.click3((8, 0, g + 30))
    o = R.owner(R.picked()[0]) if R.picked() else {}
    check(o.get('class') == 'func_rot_button', f'reopened: the lever: {o}')
    if o.get('id'):
        j = R.links(o['id'])
        check([l['moment'] for l in j['links']] == ['Когда включили', 'Когда выключили'], f'reopened: its rows in words: {j["links"]}')
    check(ed.rect('mech:switch:on') is not None and ed.rect('mech:moment:1') is not None, 'reopened: the switch card')
    print(ed.shot('5_reopened'))

    # 6. the BSP has the chain
    bents = R.draft()
    if bents:
        lv = by_class(bents, 'func_rot_button')
        li = [e for e in by_class(bents, 'light') if e['kv'].get('targetname')]
        check(len(lv) == 1 and lv[0]['kv'].get('model', '').startswith('*') and lv[0]['kv'].get('spawnflags') == '1120', f'BSP: the lever with its brush model: {[e["kv"] for e in lv]}')
        if lv and li:
            tn = li[0]['kv']['targetname']
            check(sorted(lv[0]['out']) == sorted([('OnIn', tn, 'TurnOn', '', '0', '-1'), ('OnOut', tn, 'TurnOff', '', '0', '-1')]), f'BSP: lever rows: {lv[0]["out"]}')
        check(li and li[0]['kv'].get('style', '0') not in ('', '0'), f'BSP: the named lamp got a switchable style: {li and li[0]["kv"]}')
        bt = by_class(bents, 'func_button')
        check(len(bt) == 1 and bt[0]['kv'].get('spawnflags') == '1057', f'BSP: the switch button: {[e["kv"] for e in bt]}')
finally:
    R.done()
