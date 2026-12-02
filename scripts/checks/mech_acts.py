"""Real actions on things in a link, through input, on a map from «Новая карта».

A switch button: «Когда включили» → a crate model → «Показать», → two fires picked with Shift → «Зажечь», → a lamp
whose card says «В начале игры: не горит» → «Зажечь»; «Когда выключили» → the crate → «Спрятать», the fires →
«Потушить». The static crate becomes a prop_dynamic, the two fires share one new name (one row reaches both), the
lamp gets «Initially dark» and a name. «Показать» of a model is two rows read back as one action, and «×» takes
both. Save: the file only gains; the VMF holds exactly these rows, every target resolves; reopen reads the same;
a draft build has the same chain and the lamp's switchable style in the BSP.
Usage: mech_acts.py [scale]. Sandbox scratchpad/sbmech_acts, exe from WF_EXE (default mechtarget release)."""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

CRATE = 'models/props_junk/wood_crate001a.mdl'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_acts', scale)
ed = R.ed


try:
    R.new_map('Действия')
    g = round(max(R.ground_z(x, y) for x in (0, 16, 200) for y in (0, 8, 160)))
    Bx = R.new_box([0, 0, g - 8], [16, 8, g + 24])
    r = ed.call(cmd='place', model=CRATE, pos=[100, 160, g], ground=True)
    crate = r.get('id')
    ed.key('Escape')
    # the catalogue places this crate as a physics prop; decoration is static
    if crate and R.head(crate).get('classname') != 'prop_static':
        ed.call(cmd='io', op='set', ent=crate, kv={'classname': 'prop_static'})
    check(crate and R.head(crate).get('classname') == 'prop_static', f'a static crate: {crate and R.head(crate).get("classname")}')
    f1 = R.place('env_fire', [180, 160, g + 2])
    f2 = R.place('env_fire', [240, 160, g + 2])
    lamp = R.place('light', [20, 160, g + 100])
    check(all([f1, f2, lamp]), f'two fires and a lamp: {f1} {f2} {lamp}')
    for f in (f1, f2):
        k = R.head(f)
        if not k.get('spawnflags'):
            ed.call(cmd='io', op='set', ent=f, kv={'spawnflags': '21', 'firesize': '64', 'health': '30'})

    # 1. the lamp starts dark
    R.cam([20, -100, g + 140], [12, 90])
    R.click3((20, 160, g + 100))
    check(ed.rect('mech:start:off') is not None, 'the lamp card offers «В начале игры: не горит»')
    R.cclick('mech:start:off', frames=8)
    k = R.head(lamp)
    check(int(k.get('spawnflags', '0')) & 1 == 1 and k.get('targetname'), f'«не горит»: Initially dark and a name: {k}')
    print(ed.shot('1_lamp_dark'))
    ed.key('Escape')

    # 2. the button becomes a switch
    R.cam([8, -200, g + 60], [6, 90])
    R.click3((8, 0, g + 10))
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    R.cclick('mech:switch:on', frames=8)
    check(btn and R.head(btn).get('spawnflags') == '1057', 'a switch button')

    def link(moment, points, act):
        R.cam([8, -200, g + 60], [6, 90])
        R.cclick(f'mech:moment:{moment}', frames=4)
        R.cclick('mech:add', frames=6)
        R.cam([120, -260, g + 200], [24, 90])
        for i, p in enumerate(points):
            R.click3(p, shift=i < len(points) - 1)
        ok = ed.rect(f'mech:act:{act}') is not None
        check(ok, f'{act} offered for {len(points)} thing(s)')
        if ok:
            R.cclick(f'mech:act:{act}', frames=10)

    link(0, [(100, 160, g + 20)], 'Enable+EnableCollision')
    link(0, [(180, 160, g + 12), (240, 160, g + 12)], 'StartFire')
    link(0, [(20, 160, g + 100)], 'TurnOn')
    link(1, [(100, 160, g + 20)], 'Disable+DisableCollision')
    link(1, [(180, 160, g + 12), (240, 160, g + 12)], 'Extinguish:1')
    j = R.links(btn)
    got = [(l['moment'], l['act'], l['target']) for l in j['links']]
    print(got)
    check([x[:2] for x in got] == [('Когда включили', 'Показать'), ('Когда включили', 'Зажечь'), ('Когда включили', 'Зажечь'), ('Когда выключили', 'Спрятать'), ('Когда выключили', 'Потушить')],
          f'five actions in words: {got}')
    check(got and got[1][2].endswith('(2)'), f'one row for both fires: {got and got[1][2]}')
    check(R.head(crate).get('classname') == 'prop_dynamic', f'the crate is now a model that can be hidden: {R.head(crate).get("classname")}')
    check(R.head(f1).get('targetname') and R.head(f1).get('targetname') == R.head(f2).get('targetname'), 'both fires share one name')
    R.cam([8, -200, g + 60], [6, 90])
    print(ed.shot('2_links'))

    # 3. «×» on «Спрятать» takes both of its rows; Ctrl+Z brings them back
    n0 = len(ed.call(cmd='io', op='get', ent=btn)['outputs'])
    R.cclick('mech:link:4:remove', frames=8)
    n1 = len(ed.call(cmd='io', op='get', ent=btn)['outputs'])
    check(n0 == 7 and n1 == 5, f'seven rows, «×» on «Спрятать» leaves five: {n0} → {n1}')
    R.ctrl('z')
    n2 = len(ed.call(cmd='io', op='get', ent=btn)['outputs'])
    check(n2 == 7, f'Ctrl+Z: seven again: {n2}')
    ed.key('Escape')

    # 4. save: the recipe in the file
    R.save()
    R.kept_as_written()
    ents = vmf_ents(open(R.path, encoding='utf-8').read())
    bt = by_class(ents, 'func_button')
    pd = by_class(ents, 'prop_dynamic')
    fires = by_class(ents, 'env_fire')
    li = by_class(ents, 'light')
    check(len(bt) == 1 and len(pd) == 1 and len(fires) == 2 and len(li) == 1, 'one button, the crate as prop_dynamic, two fires, a lamp')
    if bt and pd and fires and li:
        m, f, l = pd[0]['kv'].get('targetname'), fires[0]['kv'].get('targetname'), li[0]['kv'].get('targetname')
        check(m and f and l and fires[1]['kv'].get('targetname') == f and pd[0]['kv'].get('model') == CRATE, f'names: {m} {f} {l}')
        want = [('OnIn', m, 'Enable', '', '0', '-1'), ('OnIn', m, 'EnableCollision', '', '0', '-1'), ('OnIn', f, 'StartFire', '', '0', '-1'), ('OnIn', l, 'TurnOn', '', '0', '-1'),
                ('OnOut', m, 'Disable', '', '0', '-1'), ('OnOut', m, 'DisableCollision', '', '0', '-1'), ('OnOut', f, 'Extinguish', '1', '0', '-1')]
        check(bt[0]['out'] == want, f'button rows exactly: {bt[0]["out"]}')
        check(int(li[0]['kv'].get('spawnflags', '0')) & 1 == 1, 'the lamp: Initially dark')
        check(all(int(x['kv'].get('spawnflags', '0')) & 4 == 4 for x in fires), 'the fires start lit as placed (they are put out by the switch)')
    names, dangling = names_ok(ents)
    check(not dangling, f'every target resolves: {dangling}')
    fname = fires[0]['kv'].get('targetname', '').lower() if fires else ''
    check(len(names.get(fname, [])) == 2 and all(len(v) == 1 for n, v in names.items() if n != fname), f'names unique except the fires sharing one on purpose: {names}')

    # 5. reopen
    R.reopen()
    R.cam([8, -200, g + 60], [6, 90])
    R.click3((8, 0, g + 10))
    o = R.owner(R.picked()[0]) if R.picked() else {}
    if o.get('id'):
        j = R.links(o['id'])
        got2 = [(l['moment'], l['act']) for l in j['links']]
        check(got2 == [x[:2] for x in got], f'reopened: the same actions: {got2}')
    print(ed.shot('5_reopened'))

    # 6. the BSP
    bents = R.draft()
    if bents:
        bt = by_class(bents, 'func_button')
        check(len(bt) == 1 and len(bt[0]['out']) == 7, f'BSP: the button with its seven rows: {bt and bt[0]["out"]}')
        if bt and pd and fires and li:
            check(sorted(bt[0]['out']) == sorted(want), f'BSP: the same rows: {bt[0]["out"]}')
        pd2 = [e for e in by_class(bents, 'prop_dynamic') if e['kv'].get('targetname')]
        check(len(pd2) == 1 and pd2[0]['kv'].get('model') == CRATE, f'BSP: the crate as a named prop_dynamic: {[e["kv"] for e in pd2]}')
        fb = [e for e in by_class(bents, 'env_fire') if e['kv'].get('targetname')]
        check(len(fb) == 2, f'BSP: both named fires: {len(fb)}')
        lb = [e for e in by_class(bents, 'light') if e['kv'].get('targetname')]
        check(lb and lb[0]['kv'].get('style', '0') not in ('', '0') and int(lb[0]['kv'].get('spawnflags', '0')) & 1, f'BSP: the dark lamp has a switchable style: {lb and lb[0]["kv"]}')
finally:
    R.done()
