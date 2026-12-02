"""«Сменяемое»: the fortress of rp_duskfall in small, through input, on a map from «Новая карта».

A whole wall with a torch (fire) and a lamp becomes a set hidden at the start («Сделать сменяемым», «Добавить в …»
for the fire and the lamp); with the view showing the set hidden, a ruined wall is built in the same place and
becomes «Прятать вместо …»; the view shows one state at a time (frames); a lever: «Когда включили» → a piece of the
set → «Показать», «Когда выключили» → «Спрятать». One undo takes the making back. «В начале игры: видно» rewrites
every start key and back. Save: the file only gains; the VMF holds exactly the recipe (func_brush pieces,
env_fire and light off at start, logic_branch with InitialValue, two logic_relay with explicit show and hide rows,
logic_auto Test, the lever rows); every target resolves, names unique; reopen shows the same card; a draft build
has the same chain in the BSP entity lump.
Usage: mech_swap.py [scale]. Sandbox scratchpad/sbmech_swap, exe from WF_EXE (default mechtarget release)."""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_swap', scale)
ed = R.ed


def sets():
    return ed.call(cmd='mech', op='sets')


try:
    R.new_map('Крепость')
    g = round(max(R.ground_z(x, y) for x in (0, 64, 128, 300) for y in (0, 16, -60)))
    W = R.new_box([0, 0, g - 8], [128, 16, g + 128])
    fire = R.place('env_fire', [40, -40, g + 2])
    lamp = R.place('light', [40, -40, g + 90])
    lev = R.new_box([300, 0, g - 8], [316, 8, g + 40])
    for f in (fire,):
        if not R.head(f).get('spawnflags'):
            ed.call(cmd='io', op='set', ent=f, kv={'spawnflags': '21', 'firesize': '64', 'health': '30'})
    VIEW = ([64, -420, g + 120], [10, 90])
    R.cam(*VIEW)

    # 1. the whole wall becomes a set, hidden at the start; one undo takes it back
    R.click3((64, 0, g + 100))
    check(R.picked() == [W], 'a click picks the whole wall')
    before = R.owner(W).get('class')
    check(ed.rect('mech:set:make') is not None, 'the card offers «Сделать сменяемым»')
    R.cclick('mech:set:make', frames=10)
    s = sets()
    check(len(s) == 1 and len(s[0]['pieces']) == 1, f'one set with the wall: {s}')
    base = s[0]['set'] if s else ''
    R.ctrl('z')
    check(sets() == [] and R.owner(W).get('class') == before, f'one undo: the block as it was, no set: {sets()} {R.owner(W)} {before}')
    R.ctrl('y')
    check(len(sets()) == 1, 'redo: the set again')
    ed.key('Escape')
    R.click3((64, 0, g + 100))
    check(ed.rect('mech:set:start:off') is not None and ed.rect('mech:set:view:1') is not None, 'the wall shows the set card')
    R.cclick('mech:set:name', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Крепость'}, {'key': 'Enter'}, frames=8)
    check(sets()[0]['name'] == 'Крепость', f'renamed: {sets()[0]["name"]}')
    print(ed.shot('1_set_card'))
    ed.key('Escape')

    # 2. the torch: fire and lamp join it
    for p in ((40, -40, g + 12), (40, -40, g + 90)):
        R.click3(p)
        R.cclick(f'mech:set:add:{base}', frames=10)
        ed.key('Escape')
    s = sets()[0]
    check(len(s['pieces']) == 3 and all(p['side'] == 1 for p in s['pieces']), f'three pieces: {s["pieces"]}')

    # 3. the ruin, built where the wall is while the view shows the set hidden
    R.click3((64, 0, g + 100))
    R.cclick('mech:set:view:0', frames=10)
    ruin = R.new_box([0, 0, g - 8], [128, 16, g + 40])
    R.cam(*VIEW)
    R.click3((64, 0, g + 20))
    check(R.picked() == [ruin], 'the ruin is picked through where the hidden wall stands')
    R.cclick(f'mech:set:alt:{base}', frames=10)
    s = sets()[0]
    check(sorted(p['side'] for p in s['pieces']) == [0, 1, 1, 1], f'the ruin is shown instead: {s["pieces"]}')
    R.click3((64, 0, g + 20))
    R.cclick('mech:set:view:0', frames=10)
    R.cam(*VIEW)
    print(ed.shot('3_view_hidden'))
    hid = ed.call(cmd='status')
    R.cclick('mech:set:view:1', frames=10)
    R.cam(*VIEW)
    print(ed.shot('3_view_shown'))
    R.cclick('mech:set:view:all', frames=10)

    # 4. «В начале игры: видно» and back
    R.cclick('mech:set:start:on', frames=8)
    s = sets()[0]
    k = R.head(s['state'])
    check(k.get('InitialValue') == '1' and int(R.head(fire).get('spawnflags')) & 4 and not int(R.head(lamp).get('spawnflags', '0')) & 1, f'«видно»: start keys follow: {k.get("InitialValue")}')
    R.cclick('mech:set:start:off', frames=8)
    ed.key('Escape')

    # 5. the lever
    R.cam([308, -260, g + 60], [6, 90])
    R.click3((308, 0, g + 20))
    R.cclick('mech:make:lever', frames=10)
    lever = R.owner(R.picked()[0]).get('id') if R.picked() else None
    for i, act in ((0, 'SetValueTest:1'), (1, 'SetValueTest:0')):
        R.cam([308, -260, g + 60], [6, 90])
        R.cclick(f'mech:moment:{i}', frames=4)
        R.cclick('mech:add', frames=6)
        R.cam(*VIEW)
        R.click3((64, 0, g + 100))
        ok = ed.rect(f'mech:act:{act}') is not None
        check(ok, f'a piece of the set offers {act}')
        if ok:
            R.cclick(f'mech:act:{act}', frames=10)
    j = R.links(lever) if lever else {'links': []}
    got = [(l['moment'], l['target'], l['act']) for l in j['links']]
    check(got == [('Когда включили', 'Крепость', 'Показать'), ('Когда выключили', 'Крепость', 'Спрятать')], f'«Рычаг включили → Крепость: показать»: {got}')
    R.cam([308, -260, g + 60], [6, 90])
    print(ed.shot('5_lever'))

    # 6. the recipe in the file
    R.save()
    R.kept_as_written()
    ents = vmf_ents(open(R.path, encoding='utf-8').read())
    b = base
    fb = {e['kv'].get('targetname'): e for e in by_class(ents, 'func_brush')}
    check(set(fb) == {f'{b}_blocks', f'{b}_alt_blocks'}, f'two func_brush pieces: {list(fb)}')
    if len(fb) == 2:
        w, r = fb[f'{b}_blocks'], fb[f'{b}_alt_blocks']
        check(w['kv'].get('StartDisabled') == '1' and w['kv'].get('Solidity') == '0' and w['solids'] == 1 and w['kv'].get('rh_side') == '1', f'the wall: hidden at start, solid when shown: {w["kv"]}')
        check(r['kv'].get('StartDisabled') == '0' and r['kv'].get('Solidity') == '0' and r['solids'] == 1 and r['kv'].get('rh_side') == '0', f'the ruin: seen at start: {r["kv"]}')
    fi = by_class(ents, 'env_fire')
    li = by_class(ents, 'light')
    check(fi and fi[0]['kv'].get('targetname') == f'{b}_fire' and fi[0]['kv'].get('spawnflags') == '17', f'the fire: off at start, burns until put out: {fi and fi[0]["kv"]}')
    check(li and li[0]['kv'].get('targetname') == f'{b}_light' and int(li[0]['kv'].get('spawnflags', '0')) & 1, f'the lamp: initially dark: {li and li[0]["kv"]}')
    br = by_class(ents, 'logic_branch')
    rel = {e['kv'].get('targetname'): e for e in by_class(ents, 'logic_relay')}
    au = by_class(ents, 'logic_auto')
    check(len(br) == 1 and br[0]['kv'].get('targetname') == f'{b}_state' and br[0]['kv'].get('InitialValue') == '0', f'the state: {br and br[0]["kv"]}')
    if br:
        check(br[0]['out'] == [('OnTrue', f'{b}_show', 'Trigger', '', '0', '-1'), ('OnFalse', f'{b}_hide', 'Trigger', '', '0', '-1')], f'state rows: {br[0]["out"]}')
    show = [('OnTrigger', f'{b}_alt_blocks', 'Disable', '', '0', '-1'), ('OnTrigger', f'{b}_blocks', 'Enable', '', '0', '-1'),
            ('OnTrigger', f'{b}_fire', 'StartFire', '', '0', '-1'), ('OnTrigger', f'{b}_light', 'TurnOn', '', '0', '-1')]
    hide = [('OnTrigger', f'{b}_alt_blocks', 'Enable', '', '0', '-1'), ('OnTrigger', f'{b}_blocks', 'Disable', '', '0', '-1'),
            ('OnTrigger', f'{b}_fire', 'Extinguish', '1', '0', '-1'), ('OnTrigger', f'{b}_light', 'TurnOff', '', '0', '-1')]
    check(f'{b}_show' in rel and rel[f'{b}_show']['out'] == show, f'show relay: {rel.get(f"{b}_show", {}).get("out")}')
    check(f'{b}_hide' in rel and rel[f'{b}_hide']['out'] == hide, f'hide relay: {rel.get(f"{b}_hide", {}).get("out")}')
    check(len(au) == 1 and au[0]['out'] == [('OnMapSpawn', f'{b}_state', 'Test', '', '0', '-1')] and au[0]['kv'].get('spawnflags') == '1', f'start: {au and au[0]}')
    lv = by_class(ents, 'func_rot_button')
    want_lever = [('OnIn', f'{b}_state', 'SetValueTest', '1', '0', '-1'), ('OnOut', f'{b}_state', 'SetValueTest', '0', '0', '-1')]
    check(lv and lv[0]['out'] == want_lever, f'lever rows: {lv and lv[0]["out"]}')
    names, dangling = names_ok(ents)
    check(not dangling and all(len(v) == 1 for v in names.values()), f'targets resolve, names unique: {dangling} {names}')

    # 7. reopen
    R.reopen()
    R.cam([308, -260, g + 60], [6, 90])
    R.click3((308, 0, g + 20))
    o = R.owner(R.picked()[0]) if R.picked() else {}
    if o.get('id'):
        j = R.links(o['id'])
        got2 = [(l['moment'], l['target'], l['act']) for l in j['links']]
        check(got2 == got, f'reopened: the lever reads the same: {got2}')
    ed.key('Escape')
    R.cam(*VIEW)
    R.click3((64, 0, g + 100))
    check(ed.rect('mech:set:start:off') is not None, 'reopened: a piece shows the set card')
    s = sets()
    check(len(s) == 1 and s[0]['name'] == 'Крепость' and len(s[0]['pieces']) == 4, f'reopened: the same set: {s}')
    print(ed.shot('7_reopened'))

    # 8. the BSP
    bents = R.draft()
    if bents:
        fb2 = {e['kv'].get('targetname'): e for e in by_class(bents, 'func_brush')}
        check(set(fb2) == {f'{b}_blocks', f'{b}_alt_blocks'} and all(e['kv'].get('model', '').startswith('*') for e in fb2.values()), f'BSP: both pieces with brush models: {list(fb2)}')
        rel2 = {e['kv'].get('targetname'): e for e in by_class(bents, 'logic_relay')}
        check(sorted(rel2.get(f'{b}_show', {}).get('out', [])) == sorted(show) and sorted(rel2.get(f'{b}_hide', {}).get('out', [])) == sorted(hide), 'BSP: the relays with their rows')
        br2 = by_class(bents, 'logic_branch')
        check(br2 and br2[0]['kv'].get('InitialValue') == '0' and sorted(br2[0]['out']) == sorted(br[0]['out']), 'BSP: the state')
        au2 = by_class(bents, 'logic_auto')
        check(au2 and au2[0]['out'] == au[0]['out'], 'BSP: the start test')
        lv2 = by_class(bents, 'func_rot_button')
        check(lv2 and sorted(lv2[0]['out']) == sorted(want_lever), f'BSP: the lever rows: {lv2 and lv2[0]["out"]}')
        li2 = [e for e in by_class(bents, 'light') if e['kv'].get('targetname')]
        check(li2 and li2[0]['kv'].get('style', '0') not in ('', '0'), f'BSP: the lamp has a switchable style: {li2 and li2[0]["kv"].get("style")}')
        tn = {e['kv'].get('targetname', '').lower() for e in bents if e['kv'].get('targetname')}
        miss = [(e['kv'].get('classname'), r[1]) for e in bents for r in e['out'] if r[1].lower() not in tn and not r[1].startswith('!')]
        check(not miss, f'BSP: every row resolves: {miss}')
finally:
    R.done()
