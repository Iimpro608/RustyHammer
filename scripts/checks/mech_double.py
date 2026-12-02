"""«Двустворчатая дверь» through input, on a map from «Новая карта».

A wide block becomes a door on hinges; «Сделать двустворчатой» cuts it into two leaves that share one name and
chain to it (chainstodoor), hinged at the outer edges, one turning the other way so they open apart to one
side. One undo gives the single door back, redo the pair. A click on one leaf takes both; «разъезжаются» makes
both slide apart, «на петлях» back; «Заперта» locks both in one step. A button's «Открыть» on a leaf is one
row aimed at the shared name. A second block becomes a pair at once with «Двустворчатая дверь». Save: the file
only gains; the VMF holds the recipe. Reopen: a click takes both leaves and the card is the pair's. Two plain
doors that open each other with OnOpen → Open (the way rp_duskfall does) read as a pair after reopening. A draft
build passes without a leak and the BSP holds both leaves with their chain and the button's row.
Usage: mech_double.py [scale]."""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_double', scale)
ed = R.ed


def doors(ents):
    return [e for e in ents if e['kv'].get('classname') in ('func_door_rotating', 'func_door')]


def flags(k):
    return int(k.get('spawnflags', '0'))


try:
    R.new_map('Ворота')
    g = round(max(R.ground_z(x, y) for x in (0, 128, 300, 420, 600, 760) for y in (0, 8)))
    D = R.new_box([0, 0, g], [128, 8, g + 112])
    E = R.new_box([300, 0, g], [420, 8, g + 96])
    K = R.new_box([200, -40, g], [216, -32, g + 40])
    S1 = R.new_box([600, 0, g], [656, 8, g + 96])
    S2 = R.new_box([656, 0, g], [712, 8, g + 96])
    R.cam([64, -330, g + 70], [6, 90])

    # 1. a door on hinges, then «Сделать двустворчатой»
    R.click3((64, 0, g + 60))
    check(R.picked() == [D], 'a click picks the block')
    R.cclick('mech:make:swing', frames=10)
    door = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(door and R.head(door).get('classname') == 'func_door_rotating', f'a hinged door: {door}')
    check(ed.rect('mech:pair:make') is not None, 'the door card offers «Сделать двустворчатой»')
    print(ed.shot('1_single'))
    R.cclick('mech:pair:make', frames=12)
    picked = R.picked()
    owners = sorted({R.owner(b).get('id') for b in picked})
    check(len(picked) == 2 and len(owners) == 2 and door in owners, f'two leaves selected, the door is one of them: {picked} {owners}')
    if len(owners) == 2:
        a, b = owners
        ka, kb = R.head(a), R.head(b)
        name = ka.get('targetname')
        check(name and kb.get('targetname') == name and ka.get('chainstodoor') == name and kb.get('chainstodoor') == name, f'one name, both chain to it: {ka} {kb}')
        oa, ob = ka.get('origin'), kb.get('origin')
        check({oa, ob} == {f'0 4 {g + 56}', f'128 4 {g + 56}'}, f'hinges at the outer edges: {oa} {ob}')
        check((flags(ka) ^ flags(kb)) & 2 == 2 and flags(ka) & 288 == 288 and flags(kb) & 288 == 288, f'mirrored, both open with E and stay: {flags(ka)} {flags(kb)}')
        check(ed.rect('mech:pair:kind:swing') is not None and ed.rect('mech:preview') is not None, 'the card is the pair\'s')
        j = R.links(a)
        check(j.get('pair') == b, f'links: the pair is known: {j.get("pair")}')
    print(ed.shot('1_pair'))

    # one undo: the single door; redo: the pair
    other = next((x for x in owners if x != door), None)
    R.ctrl('z')
    gone = other is not None and not ed.try_call(cmd='io', op='get', ent=other)[0]
    check(gone and 'chainstodoor' not in R.head(door) and len(R.picked()) <= 1, f'one undo: one door again: {other} gone={gone}')
    R.ctrl('y')
    back = other is not None and ed.try_call(cmd='io', op='get', ent=other)[0]
    check(back and R.head(other).get('chainstodoor') == R.head(door).get('targetname'), f'redo: two leaves again: {back}')
    ed.key('Escape')

    # 2. a click on one leaf takes both
    R.click3((100, 0, g + 60))
    owners = sorted({R.owner(x).get('id') for x in R.picked()})
    check(len(owners) == 2, f'a click on a leaf selects both: {owners}')
    R.cclick('mech:preview', frames=2)
    time.sleep(0.5)
    print(ed.shot('2_preview_both'))
    time.sleep(2.5)

    # 3. «разъезжаются» and back; «Заперта» for both in one step
    R.cclick('mech:pair:kind:slide', frames=10)
    if len(owners) == 2:
        ka, kb = R.head(owners[0]), R.head(owners[1])
        check(ka.get('classname') == 'func_door' and kb.get('classname') == 'func_door' and {ka.get('movedir'), kb.get('movedir')} == {'0 180 0', '0 0 0'} and 'origin' not in ka,
              f'«разъезжаются»: both slide apart: {ka} {kb}')
        print(ed.shot('3_slide'))
        # speed shown and typed in metres a second, the engine units beside
        R.cclick('mech:num:speed', frames=4)
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '2,5'}, {'key': 'Enter'}, frames=8)
        sp = [R.head(x).get('speed') for x in owners]
        check(sp == ['131', '131'] or sp == ['131.2', '131.2'] or all(s and abs(float(s) - 2.5 * 52.4934) < 1 for s in sp), f'2,5 m/s typed: both leaves {sp}')
        print(ed.shot('3_speed_metres'))
        R.cclick('mech:pair:kind:swing', frames=10)
        ka, kb = R.head(owners[0]), R.head(owners[1])
        check(ka.get('classname') == 'func_door_rotating' and kb.get('classname') == 'func_door_rotating' and (flags(ka) ^ flags(kb)) & 2 == 2, f'«на петлях» again: {ka} {kb}')
        R.cclick('mech:locked', frames=8)
        check(all(flags(R.head(x)) & 2048 for x in owners), 'both locked')
        R.ctrl('z')
        check(not any(flags(R.head(x)) & 2048 for x in owners), 'one undo unlocks both')
    ed.key('Escape')

    # 4. a button opens the pair with one row
    R.cam([208, -300, g + 60], [6, 90])
    R.click3((208, -40, g + 20))
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    R.cclick('mech:add', frames=6)
    R.cam([64, -330, g + 70], [6, 90])
    R.click3((30, 0, g + 60))
    check(ed.rect('mech:act:Open') is not None, 'the leaf is taken: «Открыть» offered')
    R.cclick('mech:act:Open', frames=10)
    rows = [(l['row']['event'], l['row']['target'], l['row']['input']) for l in R.links(btn)['links']] if btn else []
    check(len(owners) == 2 and rows == [('OnPressed', R.head(owners[0]).get('targetname'), 'Open')], f'one row to the shared name: {rows}')
    ed.key('Escape')

    # 5. a block straight into a pair
    R.cam([360, -330, g + 60], [6, 90])
    R.click3((360, 0, g + 50))
    R.cclick('mech:make:double', frames=12)
    owners2 = sorted({R.owner(x).get('id') for x in R.picked()})
    check(len(owners2) == 2 and all(R.head(x).get('classname') == 'func_door_rotating' for x in owners2), f'«Двустворчатая дверь»: two leaves: {owners2}')
    if len(owners2) == 2:
        k1, k2 = R.head(owners2[0]), R.head(owners2[1])
        check(k1.get('targetname') and k1.get('targetname') == k2.get('targetname') != (R.head(owners[0]).get('targetname') if owners else None), f'a name of its own: {k1.get("targetname")}')
    print(ed.shot('5_second_pair'))
    ed.key('Escape')

    def pair_now():
        """The pair selected now: its two owners and their keys."""
        ow = sorted({R.owner(x).get('id') for x in R.picked()})
        return ow, [R.head(x) for x in ow]

    def whole(ks, name=None):
        """Two leaves under one name of their own, chained to it, one turning the other way."""
        n = ks[0].get('targetname') if len(ks) == 2 else None
        return len(ks) == 2 and n and ks[1].get('targetname') == n and all(k.get('chainstodoor') == n for k in ks) \
            and (flags(ks[0]) ^ flags(ks[1])) & 2 == 2 and (name is None or n == name)

    def hinges(ks):
        return sorted(tuple(round(float(v)) for v in k.get('origin', '0 0 0').split()) for k in ks)

    name2 = R.head(owners2[0]).get('targetname') if len(owners2) == 2 else None
    h2 = hinges([R.head(x) for x in owners2])

    # 5b. Ctrl+D of the pair: a pair of its own, chained to itself, not to the original
    R.cam([360, -330, g + 60], [6, 90])
    R.click3((330, 0, g + 50))
    R.ctrl('d')
    cow, cks = pair_now()
    check(len(cow) == 2 and not set(cow) & set(owners2) and whole(cks) and cks[0].get('targetname') != name2, f'the copy is a pair of its own: {cks}')
    check(whole([R.head(x) for x in owners2], name2), 'the original pair is as it was')
    print(ed.shot('5b_copy'))
    R.ctrl('z')
    check(not any(ed.try_call(cmd='io', op='get', ent=x)[0] for x in cow), 'one undo takes the copy away')
    ed.key('Escape')

    # 5c. mirrored along X: still one pair, the hinges at the outer edges, each leaf turns the other way now
    R.click3((330, 0, g + 50))
    f0 = {x: flags(R.head(x)) for x in owners2}
    ed.inp({'move': R.px((360, 0, g + 50))}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in 'зеркально вдоль x':
        ed.inp({'text': c}, frames=2)
    ed.key('Enter', frames=12)
    ks = [R.head(x) for x in owners2]
    check(whole(ks, name2) and hinges(ks) == h2 and all(flags(R.head(x)) == f0[x] ^ 2 for x in owners2), f'mirrored: one pair, hinges outside, turns mirrored: {ks}')
    R.ctrl('z')
    ed.key('Escape')

    # 5d. turned 90°: the hinges turn about the middle, still one pair
    R.click3((330, 0, g + 50))
    R.cclick('brush:rot_r', frames=12)
    ks = [R.head(x) for x in owners2]
    hz = h2[0][2]
    hh = hinges(ks)
    check(whole(ks, name2) and hh[0][0] == hh[1][0] and abs(hh[1][1] - hh[0][1]) == 120 and hh[0][2] == hh[1][2] == hz, f'turned: one pair, hinges across the turned doorway: {hh}')
    print(ed.shot('5d_turned'))
    R.ctrl('z')
    ed.key('Escape')

    # 5e. moved with the arrow: both leaves go, still one pair
    R.click3((330, 0, g + 50))
    ed.click('tool:Двигать', frames=6) if ed.rect('tool:Двигать') else ed.key('g')
    ed.settle(6)
    hd = ed.call(cmd='ui').get('handles') or {}
    tip = (hd.get('tips') or [None])[0]
    if tip and hd.get('pivot'):
        piv = hd['pivot']
        a_, b_ = R.px(piv), R.px((piv[0] + 64, piv[1], piv[2]))
        st = [tip[0] * 0.85 + hd['centre'][0] * 0.15, tip[1] * 0.85 + hd['centre'][1] * 0.15]
        en = [st[0] + b_[0] - a_[0], st[1] + b_[1] - a_[1]]
        ed.inp({'move': st}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(st[0] + en[0]) / 2, (st[1] + en[1]) / 2], 'frames': 8}},
               {'drag': {'to': en, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)
        ks = [R.head(x) for x in owners2]
        dx = hinges(ks)[0][0] - h2[0][0]
        check(whole(ks, name2) and dx > 16 and all(a[0] - b[0] == dx and a[1:] == b[1:] for a, b in zip(hinges(ks), h2)), f'moved: both leaves by {dx}, one pair: {hinges(ks)}')
        R.ctrl('z')
    else:
        check(False, f'the move arrow is shown: {hd}')
    ed.key('Escape')

    # 5f. a room around the second pair, copied whole: the copied pair is its own
    walls = [R.new_box(lo, hi) for lo, hi in [([236, 0, g], [300, 8, g + 120]), ([420, 0, g], [484, 8, g + 120]), ([300, 0, g + 96], [420, 8, g + 120]),
                                             ([236, 192, g], [484, 200, g + 120]), ([236, 8, g], [244, 192, g + 120]), ([476, 8, g], [484, 192, g + 120])]]
    R.cam([360, -420, g + 200], [18, 90])
    ed.inp({'move': R.px((260, 0, g + 60))}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    sel = set(R.picked())
    leaf_blocks = {b for b in sel if R.owner(b).get('id') in owners2}
    check(len(sel) >= 6 and len(leaf_blocks) == 2, f'the room is taken with its pair: {len(sel)} blocks, {len(leaf_blocks)} leaves')
    R.ctrl('d')
    new = set(R.picked())
    cow = sorted({R.owner(b).get('id') for b in new if R.owner(b).get('id') and R.head(R.owner(b)['id']).get('chainstodoor')})
    cks = [R.head(x) for x in cow]
    check(len(cow) == 2 and not set(cow) & set(owners2) and whole(cks) and cks[0].get('targetname') != name2, f'the copied room has a pair of its own: {cks}')
    print(ed.shot('5f_room_copy'))
    R.ctrl('z')
    ed.key('Escape')
    R.cam([360, -330, g + 60], [6, 90])

    # two more plain doors, for the file made elsewhere
    for x in (630, 680):
        R.cam([x, -300, g + 60], [6, 90])
        R.click3((x, 0, g + 50))
        R.cclick('mech:make:swing', frames=10)
        ed.key('Escape')

    # 6. save: the recipe
    R.save()
    R.kept_as_written()
    text = open(R.path, encoding='utf-8').read()
    ents = vmf_ents(text)
    ds = doors(ents)
    check(len(ds) == 6, f'six doors in the file: {len(ds)}')
    by_name = {}
    for d in ds:
        by_name.setdefault(d['kv'].get('targetname', ''), []).append(d)
    pairs = [v for n, v in by_name.items() if n and len(v) == 2]
    check(len(pairs) == 2, f'two named pairs: {[(n, len(v)) for n, v in by_name.items()]}')
    for p in pairs:
        n = p[0]['kv']['targetname']
        check(all(d['kv'].get('chainstodoor') == n and d['solids'] == 1 for d in p), f'pair {n}: chain and one block each')
        o = sorted(d['kv'].get('origin') for d in p)
        check(len(set(o)) == 2, f'pair {n}: two hinges: {o}')
    bt = by_class(ents, 'func_button')
    check(len(bt) == 1 and len(bt[0]['out']) == 1 and bt[0]['out'][0][1] == (pairs[0][0]['kv']['targetname'] if pairs else None), f'the button row: {bt and bt[0]["out"]}')
    names, dangling = names_ok(ents)
    check(not dangling, f'every target resolves: {dangling}')

    # 7. reopen: a click takes both leaves, the card is the pair's
    R.reopen()
    R.cam([64, -330, g + 70], [6, 90])
    R.click3((100, 0, g + 60))
    ow = sorted({R.owner(x).get('id') for x in R.picked()})
    check(len(ow) == 2 and ed.rect('mech:pair:kind:swing') is not None, f'reopened: both leaves, the pair card: {ow}')
    print(ed.shot('7_reopened'))
    ed.key('Escape')

    # 8. two doors that open each other (a map made elsewhere) read as a pair
    singles = [d for d in ds if not d['kv'].get('chainstodoor')]
    if len(singles) == 2:
        hid = [d['kv'].get('id') for d in singles]
        t = text
        for i, (me, other) in enumerate([(hid[0], hid[1]), (hid[1], hid[0])]):
            pat = re.compile(r'(entity\s*\{\s*"id" "' + me + r'"\s*"classname" "func_door_rotating")')
            t, n = pat.subn(lambda m: m.group(1) + f'\n\t"targetname" "leaf{i}"', t, count=1)
            check(n == 1, f'door {me} renamed in the file')
        for i in (0, 1):
            conn = f'\tconnections\n\t{{\n\t\t"OnOpen" "leaf{1 - i}\x1bOpen\x1b\x1b0\x1b-1"\n\t}}\n'
            t = re.sub(r'("targetname" "leaf' + str(i) + r'"[\s\S]*?)(\tsolid\n)', lambda m: m.group(1) + conn + m.group(2), t, count=1)
        open(R.path, 'w', encoding='utf-8').write(t)
        R.reopen()
        R.cam([656, -300, g + 60], [6, 90])
        R.click3((630, 0, g + 50))
        ow = sorted({R.owner(x).get('id') for x in R.picked()})
        check(len(ow) == 2 and ed.rect('mech:pair:kind:swing') is not None, f'OnOpen → Open doors: one pair in the card: {ow}')
        print(ed.shot('8_foreign_pair'))
        ed.key('Escape')
    else:
        check(False, f'two plain doors for the foreign pair: {len(singles)}')

    # 9. the BSP
    bents = R.draft()
    if bents:
        log = getattr(R, 'build_log', '').lower()
        check('leaked' not in log and 'invalid solid' not in log, 'no leak, no invalid solid in the build log')
        bd = doors(bents)
        chained = [e for e in bd if e['kv'].get('chainstodoor')]
        check(len(chained) == 4 and all(e['kv'].get('model', '').startswith('*') for e in chained), f'BSP: four chained leaves with their brush models: {[e["kv"].get("targetname") for e in chained]}')
        bb = by_class(bents, 'func_button')
        check(len(bb) == 1 and bb[0]['out'] and bb[0]['out'][0][2] == 'Open', f'BSP: the button opens the pair: {bb and bb[0]["out"]}')
finally:
    R.done()
