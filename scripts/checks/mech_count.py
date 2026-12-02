"""«По счёту» through input, on a map from «Новая карта».

Gates (a sliding door) and three levers: on the gate's card «Когда нажаты все…», a click on each lever in the
view, «Готово» — one counter (math_counter, 0…3) opens the gate on OnHitMax; each lever adds when switched on and
takes back when switched off. The card says it in words; «Сбрасывать через» is not offered for levers. One undo
takes all of it away, redo brings it back. A lamp is lit «После нескольких нажатий…» of one button: N typed as 5;
«Сбрасывать через» 10 s starts the count again. Save: the file only gains and holds the recipe; reopen shows the
same counts. A counter made elsewhere (no editor keys) reads the same. «Убрать счёт» takes the counter and its
rows away in one step. A draft build passes and the BSP holds the counters and their rows.
Usage: mech_count.py [scale]."""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_count', scale)
ed = R.ed


def counters():
    return ed.call(cmd='list', **{'class': 'math_counter'}, limit=20)['entities']


def rows(i):
    return [(l['row']['event'], l['row']['target'], l['row']['input'], l['row']['param'], l['row']['delay']) for l in R.links(i)['links']]


try:
    R.new_map('Счёт')
    g = round(max(R.ground_z(x, y) for x in (0, 96, 200, 330, 420) for y in (-80, 0, 8)))
    G = R.new_box([0, 0, g], [96, 8, g + 96])
    Ls = [R.new_box([x, -80, g], [x + 16, -72, g + 40]) for x in (200, 260, 320)]
    K = R.new_box([420, -80, g], [436, -72, g + 40])
    lamp = R.place('light', [430, 40, g + 100])
    R.cam([48, -330, g + 70], [6, 90])

    R.click3((48, 0, g + 50))
    R.cclick('mech:make:slide', frames=10)
    gate = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(gate and R.head(gate).get('classname') == 'func_door', f'the gate: {gate}')
    ed.key('Escape')
    R.cam([280, -330, g + 50], [4, 90])
    levers = []
    for x in (208, 268, 328):
        R.click3((x, -80, g + 20))
        R.cclick('mech:make:lever', frames=10)
        levers.append(R.owner(R.picked()[0]).get('id') if R.picked() else None)
        ed.key('Escape')
    check(all(levers) and all(R.head(l).get('classname') == 'func_rot_button' for l in levers), f'three levers: {levers}')
    R.cam([428, -300, g + 50], [4, 90])
    R.click3((428, -80, g + 20))
    check(R.picked() == [K], f'a click picks the button block: {R.picked()} {K}')
    print(ed.shot('0_button_pick'))
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    ed.key('Escape')

    # 1. «Когда нажаты все…» on the gate: the levers picked in the view
    R.cam([200, -420, g + 90], [6, 90])
    R.click3((48, 0, g + 50))
    check(ed.rect('mech:count:all') is not None and ed.rect('mech:count:times') is not None, 'the gate card offers «По счёту»')
    R.cclick('mech:count:all', frames=6)
    check(ed.rect('mech:count:hint') is not None, 'the hint to click the levers')
    for x in (208, 268, 328):
        R.click3((x, -80, g + 20))
    R.click3((268, -80, g + 20))
    R.click3((268, -80, g + 20))
    print(ed.shot('1_picking'))
    R.cclick('mech:count:done', frames=10)
    cs = counters()
    check(len(cs) == 1, f'one counter: {cs}')
    gname = R.head(gate).get('targetname')
    if cs and gname:
        c = cs[0]['id']
        k = R.head(c)
        cname = k.get('targetname')
        check(k.get('min') == '0' and k.get('max') == '3' and k.get('startvalue') == '0', f'counts 0…3: {k}')
        check([r[:4] for r in rows(c)] == [('OnHitMax', gname, 'Open', '')], f'at three it opens the gate: {rows(c)}')
        for l in levers:
            check([r[:4] for r in rows(l)] == [('OnIn', cname, 'Add', '1'), ('OnOut', cname, 'Subtract', '1')], f'lever {l}: on adds, off takes back: {rows(l)}')
        check(ed.rect('mech:count:text') is not None and ed.rect('mech:count:reset') is None, 'the card says it; no reset for levers')
    print(ed.shot('1_counted'))

    R.ctrl('z')
    check(counters() == [] and all(rows(l) == [] for l in levers), f'one undo: no counter, no rows: {counters()}')
    R.ctrl('y')
    check(len(counters()) == 1 and all(len(rows(l)) == 2 for l in levers), 'redo: back')
    ed.key('Escape')

    # 2. the lamp after five presses of the button, reset after 10 s
    R.cam([430, -260, g + 80], [8, 90])
    R.click3((430, 40, g + 100))
    R.cclick('mech:count:times', frames=6)
    R.click3((428, -80, g + 20))
    cs = counters()
    check(len(cs) == 2, f'a second counter: {len(cs)}')
    lc = next((c['id'] for c in cs if R.head(c['id']).get('rh_count') == 'times'), None)
    check(lc and R.head(lc).get('max') == '3', f'three presses at first: {lc and R.head(lc).get("max")}')
    R.cclick('mech:count:n', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '5'}, {'key': 'Enter'}, frames=8)
    check(lc and R.head(lc).get('max') == '5', f'five typed: {lc and R.head(lc).get("max")}')
    R.cclick('mech:count:reset', frames=8)
    lname = R.head(lamp).get('targetname')
    if lc:
        cn = R.head(lc).get('targetname')
        got = sorted(r[:5] for r in rows(lc))
        check(got == sorted([('OnHitMax', lname, 'TurnOn', '', '0'), ('OnChangedFromMin', cn, 'SetValue', '0', '10')]), f'lit at five, starts again after 10 s: {got}')
        check([r[:4] for r in rows(btn)] == [('OnPressed', cn, 'Add', '1')], f'the button adds and is not locked: {rows(btn)}')
    print(ed.shot('2_lamp_times'))
    ed.key('Escape')

    # 3. save: the recipe
    R.save()
    R.kept_as_written()
    text = open(R.path, encoding='utf-8').read()
    ents = vmf_ents(text)
    mc = by_class(ents, 'math_counter')
    check(len(mc) == 2, f'two counters in the file: {len(mc)}')
    names, dangling = names_ok(ents)
    check(not dangling, f'every target resolves: {dangling}')
    gc = [e for e in mc if e['kv'].get('max') == '3']
    check(gc and gc[0]['out'] and gc[0]['out'][0][:3] == ('OnHitMax', gname, 'Open'), f'the file: gate counter row: {gc and gc[0]["out"]}')

    # 4. reopen: the same counts on the cards
    R.reopen()
    R.cam([200, -420, g + 90], [6, 90])
    R.click3((48, 0, g + 50))
    check(ed.rect('mech:count:text') is not None, 'reopened: the gate card shows the count')
    print(ed.shot('4_reopened'))
    ed.key('Escape')

    # 5. a counter made elsewhere, without the editor's own keys
    t2 = text.replace('\t"rh_count" "all"\n', '').replace('\t"rh_count" "times"\n', '')
    t2 = '\n'.join(l for l in t2.split('\n') if not l.strip().startswith('"rh_name" "Счёт:'))
    check(t2.count('rh_count') == 0, 'the editor keys are gone from the copy')
    open(R.path, 'w', encoding='utf-8').write(t2)
    R.reopen()
    R.cam([200, -420, g + 90], [6, 90])
    R.click3((48, 0, g + 50))
    check(ed.rect('mech:count:text') is not None and ed.rect('mech:count:edit') is not None, 'a plain math_counter reads as «По счёту»')
    print(ed.shot('5_foreign'))

    # 6. «Убрать счёт» on the gate, undone
    R.cclick('mech:count:remove', frames=10)
    check(len(counters()) == 1 and all(rows(l) == [] for l in levers), f'«Убрать счёт»: the gate counter and the lever rows go: {len(counters())}')
    R.ctrl('z')
    check(len(counters()) == 2 and all(len(rows(l)) == 2 for l in levers), 'undo: back')
    ed.key('Escape')

    # 7. the BSP
    bents = R.draft()
    if bents:
        log = R.build_log.lower()
        check('leaked' not in log and 'invalid solid' not in log, 'no leak, no invalid solid in the build log')
        bm = by_class(bents, 'math_counter')
        check(len(bm) == 2 and sorted(e['kv'].get('max') for e in bm) == ['3', '5'], f'BSP: two counters: {[e["kv"] for e in bm]}')
        lv = by_class(bents, 'func_rot_button')
        check(len(lv) == 3 and all(sorted(r[2] for r in e['out']) == ['Add', 'Subtract'] for e in lv), f'BSP: levers add and take back: {[e["out"] for e in lv]}')
finally:
    R.done()
