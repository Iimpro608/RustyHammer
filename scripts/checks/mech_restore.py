"""«Ломается» + «Восстанавливается», through input, on a map from «Новая карта».

Three blocks become «Ломается»: A «через время» (30 s), B «по кнопке» with a button «Когда нажали → B: починить»,
C «через время» and then back to «никогда» (its controls and rows go). One undo takes a choice back. Save: the file
only gains; the VMF holds exactly the recipe (point_template keeping names, a logic_relay disabled at the start
that spawns the copy and disables itself, a logic_auto spawning the first copy, OnBreak → Enable and the delayed
Trigger); every target resolves, names unique; reopen reads the same; a draft build has the chain in the BSP
entity lump. Usage: mech_restore.py [scale]."""
import os, sys, traceback

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_restore', scale)
ed = R.ed


def breakable(x):
    R.cam([x + 32, -300, g + 70], [8, 90])
    R.click3((x + 32, 0, g + 40))
    R.cclick('mech:make:break', frames=10)
    return R.owner(R.picked()[0]).get('id') if R.picked() else None


try:
    R.new_map('Ломается')
    g = round(max(R.ground_z(x, y) for x in (0, 200, 400, 600) for y in (0, 16)))
    for x in (0, 200, 400):
        R.new_box([x, 0, g - 8], [x + 64, 16, g + 96])
    R.new_box([600, 0, g - 8], [616, 8, g + 40])
    a = breakable(0)
    check(a and R.head(a).get('classname') == 'func_breakable', f'A breaks: {a}')
    check(ed.rect('mech:fix:never') is not None, 'the card offers «Восстанавливается»')
    R.cclick('mech:fix:after', frames=10)
    if not R.head(a).get('rh_restore'):
        print('port says:', ed.call(cmd='mech', op='restore', ent=a, mode='after', secs=30))
    ka = R.head(a)
    check(ka.get('rh_restore') == '30' and ka.get('targetname'), f'A: back after 30 s, named: {ka}')
    R.ctrl('z')
    check(not R.head(a).get('rh_restore'), 'one undo: never again')
    R.ctrl('y')
    check(R.head(a).get('rh_restore') == '30', 'redo')
    ed.key('Escape')
    R.click3((32, 0, g + 40))
    check(ed.rect('mech:fix:secs') is not None, 'the seconds field is shown')
    check(ed.rect('mech:fix:warn') is not None, 'the card warns that it comes back even onto a player')
    print(ed.shot('1_after'))
    ed.key('Escape')

    b = breakable(200)
    R.cclick('mech:fix:button', frames=10)
    check(R.head(b).get('rh_restore') == 'button', 'B: back by a button')
    print(ed.shot('2_button'))
    ed.key('Escape')

    c = breakable(400)
    R.cclick('mech:fix:after', frames=10)
    cn = R.head(c).get('targetname')
    R.cclick('mech:fix:never', frames=10)
    kc = R.head(c)
    check(not kc.get('rh_restore') and 'OnBreak' not in str(kc.get('connections', '')), f'C: never again, no rows: {kc}')
    ed.key('Escape')

    # the button: «Когда нажали → B: починить»
    R.cam([608, -260, g + 60], [6, 90])
    R.click3((608, 0, g + 20))
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    # a plain button has one moment and shows no choice of it
    R.cclick('mech:add', frames=6)
    R.cam([232, -300, g + 70], [8, 90])
    R.click3((232, 0, g + 40))
    ok = ed.rect('mech:act:Trigger') is not None
    check(ok, 'B offers «Починить»')
    if ok:
        R.cclick('mech:act:Trigger', frames=10)
    j = R.links(btn) if btn else {'links': []}
    got = [(l['moment'], l['act']) for l in j['links']]
    check(got == [('Когда нажали', 'Починить')], f'«Кнопка нажали → …: починить»: {j["links"]}')
    R.cam([608, -260, g + 60], [6, 90])
    print(ed.shot('3_button_link'))

    # a rename follows into the template and the repair helpers
    ed.key('Escape')
    R.cam([232, -300, g + 70], [8, 90])
    R.click3((232, 0, g + 40))
    R.cclick('mech:name', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Стена у входа'}, {'key': 'Enter'}, frames=10)
    check(R.head(b).get('targetname') == 'stena_u_vhoda', f'B renamed: {R.head(b).get("targetname")}')
    ed.key('Escape')

    R.save()
    R.kept_as_written()
    ents = vmf_ents(open(R.path, encoding='utf-8').read())
    br = {e['kv'].get('rh_restore', ''): e for e in by_class(ents, 'func_breakable')}
    check(set(br) == {'30', 'button', ''}, f'three breakables: {list(br)}')
    tpl = {e['kv'].get('Template01'): e for e in by_class(ents, 'point_template')}
    rel = {e['kv'].get('targetname'): e for e in by_class(ents, 'logic_relay')}
    au = by_class(ents, 'logic_auto')
    for key, extra in (('30', [('Trigger', '30')]), ('button', [])):
        e = br.get(key)
        if not e:
            continue
        n = e['kv']['targetname']
        fx = next((r['kv'].get('targetname') for r in by_class(ents, 'logic_relay') if r['kv'].get('rh_fix_of') == n), None)
        tp = next((r['kv'].get('targetname') for r in by_class(ents, 'point_template') if r['kv'].get('rh_fix_of') == n), None)
        check(fx and tp, f'{key}: the helpers know their breakable {n}: {fx} {tp}')
        want = [('OnBreak', fx, 'Enable', '', '0', '-1')] + [('OnBreak', fx, i, '', d, '-1') for i, d in extra]
        check(e['out'] == want, f'{key}: breakable rows {e["out"]}')
        t = tpl.get(n)
        check(t and t['kv'].get('targetname') == tp and t['kv'].get('spawnflags') == '2', f'{key}: template keeps names: {t and t["kv"]}')
        r = rel.get(fx)
        check(r and r['kv'].get('StartDisabled') == '1' and r['out'] == [('OnTrigger', tp, 'ForceSpawn', '', '0', '-1'), ('OnTrigger', fx, 'Disable', '', '0', '-1')], f'{key}: repair relay {r}')
        s = [x for x in au if x['out'] == [('OnMapSpawn', tp, 'ForceSpawn', '', '0', '-1')]]
        check(len(s) == 1 and s[0]['kv'].get('spawnflags') == '1', f'{key}: the first copy spawns at the start')
    check(br.get('', {}).get('out') == [], f'C has no rows left: {br.get("", {}).get("out")}')
    check(len(tpl) == 2 and len(rel) == 2 and len(au) == 2, f'C left no controls: {len(tpl)} {len(rel)} {len(au)}')
    bt = by_class(ents, 'func_button')
    bn = br.get('button', {}).get('kv', {}).get('targetname')
    bfx = next((r['kv'].get('targetname') for r in by_class(ents, 'logic_relay') if r['kv'].get('rh_fix_of') == bn), None)
    check(bn == 'stena_u_vhoda' and bt and bt[0]['out'] == [('OnPressed', bfx, 'Trigger', '', '0', '-1')], f'button row: {bt and bt[0]["out"]}')
    names, dangling = names_ok(ents)
    check(not dangling and all(len(v) == 1 for v in names.values()), f'targets resolve, names unique: {dangling}')

    R.reopen()
    R.cam([608, -260, g + 60], [6, 90])
    R.click3((608, 0, g + 20))
    o = R.owner(R.picked()[0]) if R.picked() else {}
    if o.get('id'):
        got2 = [(l['moment'], l['act']) for l in R.links(o['id'])['links']]
        check(got2 == got, f'reopened: the button reads the same: {got2}')
    ed.key('Escape')
    R.cam([32, -300, g + 70], [8, 90])
    R.click3((32, 0, g + 40))
    check(ed.rect('mech:fix:secs') is not None, 'reopened: A still comes back after a time')
    print(ed.shot('4_reopened'))

    bents = R.draft()
    if bents:
        bb = by_class(bents, 'func_breakable')
        check(len(bb) == 3 and all(e['kv'].get('model', '').startswith('*') for e in bb), 'BSP: three breakables with brush models')
        t2 = by_class(bents, 'point_template')
        check(len(t2) == 2 and all(e['kv'].get('spawnflags') == '2' for e in t2), 'BSP: two templates')
        r2 = {e['kv'].get('targetname'): e for e in by_class(bents, 'logic_relay')}
        check(all(sorted(r2.get(k, {}).get('out', [])) == sorted(v['out']) for k, v in rel.items()), 'BSP: the repair relays with their rows')
        tn = {e['kv'].get('targetname', '').lower() for e in bents if e['kv'].get('targetname')}
        miss = [(e['kv'].get('classname'), r[1]) for e in bents for r in e['out'] if r[1].lower() not in tn and not r[1].startswith('!')]
        check(not miss, f'BSP: every row resolves: {miss}')
except Exception:
    traceback.print_exc()
    check(False, 'the check itself failed')
finally:
    R.done()
