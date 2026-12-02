"""«По счёту» through input, on a map from «Новая карта».

Gates (a sliding door) and three levers: on the gate's card «Когда нажаты все…», a click on each lever in the
view, «Готово» — one counter (math_counter, 0…3) opens the gate on OnHitMax; each lever adds when switched on and
takes back when switched off. The card says it in words; «Сбрасывать через» is not offered for levers. One undo
takes all of it away, redo brings it back. A lamp is lit «После нескольких нажатий…» of one button: N typed as 5;
«Сбрасывать через» 10 s starts the count again. Save: the file only gains and holds the recipe; reopen shows the
same counts. A counter made elsewhere (no editor keys) reads the same. «Убрать счёт» takes the counter and its
rows away in one step. A draft build passes and the BSP holds the counters and their rows.
Usage: mech_count.py [scale]."""
import json, os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok, blocks  # noqa: E402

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

    # 2b. a lever deleted: «все» counts the two left; one undo brings the lever and the three back
    gc_id = next((c['id'] for c in counters() if R.head(c['id']).get('rh_count') == 'all'), None)
    R.cam([200, -420, g + 90], [6, 90])
    R.click3((328, -80, g + 20))
    ed.key('Delete', frames=10)
    gone = not ed.try_call(cmd='io', op='get', ent=levers[2])[0]
    check(gone and gc_id and R.head(gc_id).get('max') == '2', f'a lever deleted: the gate counts two: {gone} {gc_id and R.head(gc_id).get("max")}')
    R.ctrl('z')
    check(ed.try_call(cmd='io', op='get', ent=levers[2])[0] and R.head(gc_id).get('max') == '3' and len(rows(levers[2])) == 2, 'one undo: the lever and three again')
    ed.key('Escape')

    # 2c. the gate deleted: its counter goes with it and the levers lose their rows; one undo brings all back
    R.click3((48, 0, g + 50))
    ed.key('Delete', frames=10)
    left = counters()
    check(len(left) == 1 and gc_id not in [c['id'] for c in left] and all(rows(l) == [] for l in levers), f'the gate deleted: its counter too, the lever rows go: {left}')
    R.ctrl('z')
    check(len(counters()) == 2 and all(len(rows(l)) == 2 for l in levers) and ed.try_call(cmd='io', op='get', ent=gate)[0], 'one undo: the gate, its counter and the rows again')
    ed.key('Escape')

    # 2d. a copy of the gate has no count of its own: the levers stay with the original
    R.click3((48, 0, g + 50))
    R.ctrl('d')
    cp = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(cp and cp != gate and len(counters()) == 2 and all(len(rows(l)) == 2 for l in levers), f'a copy, still two counters, the levers as they were: {cp}')
    check(ed.rect('mech:count:all') is not None and ed.rect('mech:count:text') is None, 'the copy card: no count, it can get its own')
    print(ed.shot('2d_copy'))
    R.ctrl('z')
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

    # 7. a row another editor put on a counter of ours stays as written when the count changes
    def block_of(t, eid):
        return next((x for n, x in blocks(t) if n == 'entity' and re.match(r'\s*entity\s*\{\s*"id" "' + str(eid) + '"', x)), None)

    def with_alarm(blk):
        sep = '\x1b' if '\x1b' in blk else ','
        row = f'"OnHitMax" "alarm{sep}PlaySound{sep}{sep}0{sep}-1"'
        return re.sub(r'(connections\s*\{(\r?\n))', lambda m: m.group(1) + '\t\t' + row + m.group(2), blk, count=1), row

    lamp_c = next((e for e in mc if e['kv'].get('rh_count') == 'times'), None)
    blk = block_of(text, lamp_c['kv']['id']) if lamp_c else None
    check(blk is not None and 'connections' in blk, 'the lamp counter in the file')
    if blk:
        blk2, alarm = with_alarm(blk)
        open(R.path, 'w', encoding='utf-8').write(text.replace(blk, blk2))
        R.reopen()
        R.cam([430, -260, g + 80], [8, 90])
        R.click3((430, 40, g + 100))
        check(ed.rect('mech:count:n') is not None, 'the lamp card: the number of presses')
        R.cclick('mech:count:n', frames=4)
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '7'}, {'key': 'Enter'}, frames=8)
        ed.key('Escape')
        R.save()
        blk3 = block_of(open(R.path, encoding='utf-8').read(), lamp_c['kv']['id']) or ''
        a, b = blk2.splitlines(), blk3.splitlines()
        diff = [(x, y) for x, y in zip(a, b) if x != y]
        check(alarm in blk3, f'the alarm row is still there: {blk3}')
        check(len(a) == len(b) and len(diff) == 1 and diff[0][1].strip() == '"max" "7"', f'only «max» changed in the counter: {diff}')

    # 8. a counter of another editor that does more than count is shown as it is, to look at
    gblk = block_of(text, gc[0]['kv']['id']) if gc else None
    if gblk:
        g2 = '\n'.join(l for l in gblk.split('\n') if not l.strip().startswith('"rh_count"') and not l.strip().startswith('"rh_name"'))
        g2, _ = with_alarm(g2)
        open(R.path, 'w', encoding='utf-8').write(text.replace(gblk, g2))
        R.reopen()
        check(any(c['id'] == int(gc[0]['kv']['id']) for c in counters()), 'the foreign counter is in the map')
        R.cam([200, -420, g + 90], [6, 90])
        # the counter stands in the gate's middle and is not hidden now: a click beside it
        R.click3((16, 0, g + 80))
        check(ed.rect('mech:count:foreign') is not None and ed.rect('mech:count:edit') is None and ed.rect('mech:count:all') is None, 'the gate card: the counter only to look at')
        print(ed.shot('8_foreign_alarm'))
        R.cclick('mech:count:select', frames=8)
        print(ed.shot('8_counter_selected'))
        ed.key('Escape')

    # 9. the BSP
    bents = R.draft()
    if bents:
        log = R.build_log.lower()
        check('leaked' not in log and 'invalid solid' not in log, 'no leak, no invalid solid in the build log')
        bm = by_class(bents, 'math_counter')
        check(len(bm) == 2 and sorted(e['kv'].get('max') for e in bm) == ['3', '5'], f'BSP: two counters: {[e["kv"] for e in bm]}')
        lv = by_class(bents, 'func_rot_button')
        check(len(lv) == 3 and all(sorted(r[2] for r in e['out']) == ['Add', 'Subtract'] for e in lv), f'BSP: levers add and take back: {[e["out"] for e in lv]}')

    # 10. a piece around the gate that leaves one lever out: the two inside open it in the test build
    open(R.path, 'w', encoding='utf-8').write(text)
    R.reopen()
    R.cam([200, -420, g + 90], [6, 90])
    R.click3((328, -80, g + 20))
    ed.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[1400, 0, 0])
    ed.key('Escape')
    R.click3((16, 0, g + 80))
    check(R.owner(R.picked()[0]).get('id') == gate if R.picked() else False, 'the gate picked for the piece')
    bents = R.draft(around='selection')
    if bents:
        bm = by_class(bents, 'math_counter')
        gcb = [e for e in bm if any(r[1] == gname for r in e['out'])]
        check(len(gcb) == 1 and gcb[0]['kv'].get('max') == '2', f'BSP of the piece: the gate counts the two levers in it: {[e["kv"] for e in bm]}')
        lv = by_class(bents, 'func_rot_button')
        check(len(lv) == 2, f'BSP of the piece: two levers, the far one left out: {len(lv)}')
        job = getattr(R, 'job', None) or {}
        words = json.dumps(job, ensure_ascii=False)
        check('2 из 3' in words, f'the build says so: {job.get("note")}')
        print(ed.shot('10_piece_note'))
    check(gc and R.head(int(gc[0]['kv']['id'])).get('max') == '3', 'the map itself still counts three')

    # 11. a piece with no lever in it, on a map that opens the gate at start itself: opened once, not twice
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    R.cam([200, -420, g + 90], [6, 90])
    for x in (208, 268):
        R.click3((x, -80, g + 20))
        ed.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[1400, 0, 0])
        ed.key('Escape')
    R.save()
    t11 = open(R.path, encoding='utf-8').read()
    auto = f'entity\n{{\n\t"id" "99001"\n\t"classname" "logic_auto"\n\t"spawnflags" "1"\n\t"origin" "48 -40 {g + 8}"\n\tconnections\n\t{{\n\t\t"OnMapSpawn" "{gname},Open,,0,-1"\n\t}}\n}}\n'
    cut = t11.index('\ncameras') if '\ncameras' in t11 else len(t11)
    open(R.path, 'w', encoding='utf-8').write(t11[:cut + 1] + auto + t11[cut + 1:])
    R.reopen()
    R.cam([48, -330, g + 70], [6, 90])
    R.click3((16, 0, g + 80))
    bents = R.draft(around='selection')
    if bents:
        starts = [r for e in by_class(bents, 'logic_auto') for r in e['out'] if r[0] == 'OnMapSpawn' and r[1] == gname]
        check(len(starts) == 1, f'BSP of the piece: the gate is opened at start once: {starts}')
        check(not [e for e in by_class(bents, 'math_counter') if any(r[1] == gname for r in e['out'])], 'BSP of the piece: no counter for the gate, no lever in the piece')
        check(len(by_class(bents, 'func_rot_button')) == 0, 'BSP of the piece: no lever')
        words = json.dumps(getattr(R, 'job', None) or {}, ensure_ascii=False)
        check('выполнится само' in words, 'the build says the gate opens by itself')
        print(ed.shot('11_piece_start'))
finally:
    R.done()
