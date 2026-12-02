"""Numbers typed in a card and a click elsewhere, ropes on a house and on a door made plain again, through input.

1. A number typed and not taken with Enter, then a click on another block: the number goes to the thing it was
   typed for (a block's height, a house wall's height, a door's speed), the click picks the other block as
   always, that one is unchanged, and one undo takes the number back.
2. A rope with both ends on a house: a copy of the house has a rope of its own, on the copy's walls. A rope from
   the house to a pole outside is not copied with the house; nothing in the BSP is parented to a name that is
   not there.
3. A door with a rope end made plain blocks again: the end hangs on the new block thing, without a parent, in
   the same place; after reopening too.
Usage: mech_rope_house.py [scale]."""
import os, sys

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run  # noqa: E402

M = 52.4934

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_rope_house', scale)
ed = R.ed


def ropes():
    return ed.call(cmd='mech', op='ropes')['ropes']


def rope_with(i):
    return next((r for r in ropes() if i in r['ids']), None)


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def bounds(brush_pt):
    """The picked block's box after a click on it."""
    R.click3(brush_pt)
    b = ed.call(cmd='brush', op='info')
    return b.get('bounds'), b.get('ids')


def near(a, b, d=1.5):
    return a is not None and b is not None and all(abs(x - y) <= d for x, y in zip(a, b))


def take_rope():
    if not ed.rect('tool:Игровые'):
        ed.click('group:things', frames=6)
    if not ed.rect('tool:Игровые') and ed.rect('group:more:things'):
        ed.click('group:more:things', frames=6)
    ed.click('tool:Игровые', frames=6)
    # the list of game objects is longer than the panel: found by its name, as a person would
    ed.click('thing:find', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'верёвка'}, frames=6)
    ed.click('thing:kind:rope', frames=6)


def drop_tool():
    for _ in range(3):
        if ed.ui().get('tool') != 'Thing':
            break
        ed.key('Escape', frames=6)
    ed.key('Escape', frames=4)


def hang(a, b):
    keep = {x['ids'][0] for x in ropes()}
    take_rope()
    if (ed.ui().get('rope') or {}).get('many'):
        ed.click('rope:many', frames=4)
    R.click3(a)
    R.click3(b)
    drop_tool()
    return next((x for x in ropes() if x['ids'][0] not in keep), None)


def height_of(pt):
    b, _ = bounds(pt)
    return b and round(b[1][2] - b[0][2], 1)


def start_typing(mark, text):
    R.cclick(mark, frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=4)
    check(ed.ui().get('typing'), f'{mark}: «{text}» is being typed')


def type_then_click(mark, text, at):
    R.cclick(mark, frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=4)
    check(ed.ui().get('typing'), f'{mark}: the field is being typed into')
    n = undo_len()
    R.click3(at)
    R.wait(lambda: not ed.ui().get('typing'), 5)
    return n


try:
    R.new_map('Дом с верёвкой')
    g = round(max(R.ground_z(x, y) for x in (-300, 0, 300, 500) for y in (-400, 0, 300)))
    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    ed.call(cmd='house', op='settings', plinth=False)
    ed.call(cmd='house', op='room', a=[-128, -128], b=[128, 128])
    walls = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall']
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    f, top, t = walls[0]['base'], walls[0]['top'], walls[0]['t']
    west = next(w for w in walls if w['a'][0] == w['b'][0] and w['a'][0] < 0)
    east = next(w for w in walls if w['a'][0] == w['b'][0] and w['a'][0] > 0)
    north = next(w for w in walls if w['a'][1] == w['b'][1] and w['a'][1] > 0)
    print('house', f, top, t, [(w['ent'], w['a'], w['b']) for w in walls])
    B1 = R.new_box([300, -300, g - 8], [364, -236, g + 56])
    B2 = R.new_box([420, -300, g - 8], [484, -236, g + 56])
    POLE = R.new_box([392, -8, g - 8], [408, 8, g + 192])
    DP = R.new_box([392, 300, g - 8], [408, 316, g + 192])
    POST = R.new_box([592, 300, g - 8], [608, 316, g + 192])

    # 1a. a block's height typed (the card is in metres), a click on another block
    R.cam([392, -700, g + 120], [6, 90])
    lo_hi, ids = bounds((332, -300, g + 30))
    h0 = lo_hi[1][2] - lo_hi[0][2] if lo_hi else None
    n = type_then_click('brush:height', '3', (452, -300, g + 30))
    sel = ed.call(cmd='brush', op='info')
    check(sel.get('ids') == [B2], f'the click picked the other block: {sel.get("ids")}')
    b2 = sel.get('bounds')
    check(b2 and abs((b2[1][2] - b2[0][2]) - 64) < 0.5, f'the other block is unchanged: {b2}')
    check(undo_len() == n + 1, f'one undo step: {n} → {undo_len()}')
    print(ed.shot('1a_block'))
    b1, _ = bounds((332, -300, g + 30))
    check(b1 and abs((b1[1][2] - b1[0][2]) - round(3 * M)) < 1.01, f'the first block got the typed height 3 m: {b1}')
    R.ctrl('z')
    b1, _ = bounds((332, -300, g + 30))
    check(b1 and abs((b1[1][2] - b1[0][2]) - h0) < 0.5, f'one undo: its height back: {b1}')
    ed.key('Escape')

    # 1b. a house wall's height
    R.cam([0, 600, top + 120], [12, -90])
    wn, ids = bounds((0, 128 + t / 2, (f + top) / 2))
    check(wn is not None, f'a house wall picked: {ids}')
    print(ed.shot('1b_wall_card'))
    hw = wn[1][2] - wn[0][2] if wn else 0
    want = round(hw / M + 1, 1)
    n = type_then_click('brush:height', f'{want:g}'.replace('.', ','), (452, -300, g + 30)) if ed.rect('brush:height') else None
    if n is None:
        check(False, 'the wall card has a height field')
    else:
        sel = ed.call(cmd='brush', op='info')
        check(sel.get('ids') == [B2], f'the click picked the block: {sel.get("ids")}')
        check(undo_len() == n + 1, f'one undo step: {n} → {undo_len()}')
        R.cam([0, 600, top + 120], [12, -90])
        wn2, _ = bounds((0, 128 + t / 2, (f + top) / 2))
        check(wn2 and abs(wn2[1][2] - (wn[0][2] + round(want * M))) < 1.01, f'the wall got the typed height: {wn and wn[1][2]} → {wn2 and wn2[1][2]}')
        R.ctrl('z')
        wn3, _ = bounds((0, 128 + t / 2, (f + top) / 2))
        check(wn3 and abs(wn3[1][2] - wn[1][2]) < 0.5, 'one undo: the wall back')
    ed.key('Escape')

    # 1c. a door's speed
    R.cam([500, -100, g + 120], [6, 90])
    R.click3((400, 300, g + 100))
    R.cclick('mech:make:slide', frames=10)
    door = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(door and R.head(door).get('classname') == 'func_door', f'a door: {door}')
    sp0 = R.head(door).get('speed')
    R.cam([392, -700, g + 120], [6, 90])
    # the card shows the speed in metres a second
    n = type_then_click('mech:num:speed', '3', (452, -300, g + 30))
    sel = ed.call(cmd='brush', op='info')
    check(sel.get('ids') == [B2], f'the click picked the block: {sel.get("ids")}')
    sp = float(R.head(door).get('speed') or 0)
    check(abs(sp - 3 * 52.4934) < 1 and undo_len() == n + 1, f'the door took the speed typed for it (3 m/s), one step: {sp}')
    print(ed.shot('1c_door'))
    R.ctrl('z')
    check(R.head(door).get('speed') == sp0, f'one undo: the speed back: {R.head(door).get("speed")}')
    ed.key('Escape')

    # 1d. typing, then at once: a drag of the move arrow, Shift+click, a double click, Ctrl+S and a placing, Ctrl+Z
    R.cam([392, -700, g + 120], [6, 90])
    A, Bp = (332, -300, g + 30), (452, -300, g + 30)
    R.click3(A)
    if ed.rect('tool:Двигать'):
        ed.click('tool:Двигать', frames=6)
    start_typing('brush:height', '2')
    h = ed.call(cmd='ui').get('handles') or {}
    tip, piv = (h.get('tips') or [None])[0], h.get('pivot')
    n = undo_len()
    if tip and piv:
        a, b = R.px(piv), R.px((piv[0] + 64, piv[1], piv[2]))
        st = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
        en = [st[0] + b[0] - a[0], st[1] + b[1] - a[1]]
        x0 = ed.call(cmd='brush', op='info')['bounds'][0][0]
        ed.inp({'move': st}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [(st[0] + en[0]) / 2, (st[1] + en[1]) / 2], 'frames': 6}}, {'drag': {'to': en, 'frames': 6}}, {'wait': 2}, {'release': 'left'}, frames=10)
        info = ed.call(cmd='brush', op='info')
        bb = info['bounds']
        check(abs((bb[1][2] - bb[0][2]) - round(2 * M)) < 1.01, f'typed, then the move arrow dragged in one motion: the block took the height first: {bb}')
        check(abs((bb[0][0] - x0) - 64) < 1, f'and the same press moved it by the dragged 64: {x0} → {bb[0][0]}')
        check(undo_len() == n + 2, f'two undo steps, the number and the move: {n} → {undo_len()}')
        R.ctrl('z')
        R.ctrl('z')
    else:
        check(False, f'the move arrow of the picked block: {h}')
    ed.key('Escape')

    # Shift+click: the second block is added, the number goes to the first only
    R.click3(A)
    start_typing('brush:height', '1,7')
    n = undo_len()
    R.click3(Bp, shift=True)
    picked = sorted(ed.call(cmd='brush', op='info')['ids'])
    check(picked == sorted([B1, B2]), f'Shift+click while typing adds the second block: {picked}')
    check(undo_len() == n + 1, 'one undo step')
    ed.key('Escape')
    check(height_of(A) == round(1.7 * M) and height_of(Bp) == 64, f'the number on the first only: {height_of(A)} {height_of(Bp)}')
    R.ctrl('z')
    ed.key('Escape')

    # a double click on the other block
    R.click3(A)
    start_typing('brush:height', '1,5')
    n = undo_len()
    q = R.px(Bp)
    ed.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 2}, {'click': 'left'}, frames=10)
    check(B2 in ed.call(cmd='brush', op='info')['ids'] and undo_len() == n + 1, f'a double click while typing: the other block picked, one step: {ed.call(cmd="brush", op="info")["ids"]}')
    ed.key('Escape')
    check(height_of(A) == round(1.5 * M) and height_of(Bp) == 64, f'the number on the first: {height_of(A)} {height_of(Bp)}')
    R.ctrl('z')
    ed.key('Escape')

    # Ctrl+S while typing, then a rope placed at once: the file has the number and not the rope
    R.click3(A)
    start_typing('brush:height', '2,3')
    nr = len(ropes())
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=1)
    take_rope()
    R.click3((300, -236, g + 56))
    R.click3((484, -236, g + 56))
    drop_tool()
    check(len(ropes()) == nr + 1, 'a rope was placed right after')
    R.wait(lambda: not ed.call(cmd='status').get('saving'), 5)
    saved = open(R.path, encoding='utf-8').read()
    check(saved.count('"classname" "move_rope"') == nr, 'the saved file has no new rope')
    top_z = f' {g - 8 + round(2.3 * M):g})'
    check(top_z in saved, f'the saved file has the typed height (top at{top_z[:-1]})')
    check(height_of(A) == round(2.3 * M), f'the block has it: {height_of(A)}')
    R.ctrl('z')
    R.ctrl('z')
    ed.key('Escape')

    # Ctrl+Z while typing undoes the typing in the field, not the map; Esc drops the typing
    R.click3(A)
    n = undo_len()
    start_typing('brush:height', '1,3')
    R.ctrl('z')
    check(ed.ui().get('typing') and undo_len() == n, f'Ctrl+Z while typing: still typing, the map not undone: {undo_len()} {n}')
    ed.key('Escape', frames=6)
    check(not ed.ui().get('typing') and undo_len() == n, 'Esc: the typing dropped, nothing written')
    R.click3(A)
    check(height_of(A) == 64, f'the block keeps its height: {height_of(A)}')
    ed.key('Escape')

    # 2. ropes on the house
    R.cam([0, -700, top + 160], [10, 90])
    rh = hang((-128, 0, top), (128, 0, top))
    wids = {west['ent'], east['ent']}
    check(rh and set(rh['on']) <= wids | {None} and rh['on'][0] and rh['on'][1], f'a rope from the west wall to the east wall: {rh and rh["on"]} walls {wids}')
    R.cam([200, -700, top + 160], [8, 90])
    ro = hang((128, 0, top), (400, 0, g + 192))
    check(ro and ro['on'][0] in wids and ro['on'][1] not in wids | {None}, f'a rope from the house to the pole: {ro and ro["on"]}')
    print(ed.shot('2_ropes'))
    keep = {x['ids'][0] for x in ropes()}
    R.cam([-40, -620, f + 380], [32, 90])
    q = R.px((-128, -40, (f + top) / 2))
    ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    picked = ed.call(cmd='brush', op='info')['ids']
    check(len(picked) >= 4, f'Ctrl+click takes the house: {len(picked)} blocks')
    R.ctrl('d')
    new = [x for x in ropes() if x['ids'][0] not in keep]
    owners = {R.owner(b).get('id') for b in ed.call(cmd='brush', op='info')['ids']}
    check(len(new) == 1 and new[0]['on'][0] in owners and new[0]['on'][1] in owners and not set(new[0]['on']) & wids,
          f'the copy of the house has a rope of its own on its own walls; the rope to the pole is not copied: {[x["on"] for x in new]}')
    if new:
        hs = [R.head(i) for i in new[0]['ids']]
        check(hs[0].get('NextKey') == hs[1].get('targetname') and hs[0].get('targetname') != R.head(rh['ids'][0]).get('targetname'), 'the copied rope is its own chain')
    print(ed.shot('2_house_copied'))
    R.save()
    bents = R.draft()
    if bents:
        named = {e['kv'].get('targetname') for e in bents if e['kv'].get('targetname')}
        orphans = [(e['kv'].get('classname'), e['kv'].get('parentname')) for e in bents if e['kv'].get('parentname') and e['kv']['parentname'] not in named]
        check(not orphans, f'BSP: nothing parented to a name that is not there: {orphans}')
        check(len([e for e in bents if e['kv'].get('classname') == 'move_rope']) == 3, 'BSP: three ropes (two first, one copy)')
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    R.ctrl('z')
    check(len(ropes()) == len(keep), 'one undo: the copy and its rope gone')
    ed.key('Escape')

    # 3. a door with a rope end made plain blocks again
    R.cam([500, -100, g + 120], [6, 90])
    rd = hang((400, 308, g + 192), (600, 308, g + 192))
    dn = R.head(door).get('targetname')
    check(rd and rd['on'][0] == door and R.head(rd['ids'][0]).get('parentname') == dn, f'a rope from the door to the post, parented to the door: {rd and rd["on"]}')
    p0 = rd['points'][0] if rd else None
    R.click3((400, 300, g + 100))
    R.cclick('brush:tie', frames=10)
    plain = R.owner(R.picked()[0]).get('id') if R.picked() else None
    check(plain and plain != door and R.head(plain).get('classname') == 'func_detail', f'the door is plain blocks again: {plain} {R.head(plain).get("classname") if plain else None}')
    R.wait(lambda: rope_with(rd['ids'][0])['on'][0] == plain, 5)
    r = rope_with(rd['ids'][0])
    h = R.head(rd['ids'][0])
    check(r and r['on'][0] == plain and not h.get('parentname') and near(r['points'][0], p0, 0.01), f'the end hangs on the plain blocks, no parent, in its place: {r and r["on"]} {h.get("parentname")}')
    print(ed.shot('3_plain'))
    ed.key('Escape')
    R.save()
    R.reopen()
    r = rope_with(rd['ids'][0])
    check(r and r['on'][0] == plain and not R.head(rd['ids'][0]).get('parentname'), f'reopened: still on the plain blocks: {r and r["on"]}')
    bents = R.draft()
    if bents:
        named = {e['kv'].get('targetname') for e in bents if e['kv'].get('targetname')}
        orphans = [(e['kv'].get('classname'), e['kv'].get('parentname')) for e in bents if e['kv'].get('parentname') and e['kv']['parentname'] not in named]
        check(not orphans, f'BSP: nothing parented to a name that is not there: {orphans}')

    # 3b. the thing an end is on deleted inside a door: the end hangs free, it does not go to the door
    BIG = R.new_box([500, 500, g - 8], [560, 560, g + 100])
    SMALL = R.new_box([520, 470, g - 8], [540, 540, g + 100])
    R.cam([530, 150, g + 140], [10, 90])
    R.click3((550, 500, g + 50))
    R.cclick('mech:make:slide', frames=10)
    big = R.owner(R.picked()[0]).get('id') if R.picked() else None
    ed.key('Escape')
    small = R.owner(SMALL).get('id')
    rs = hang((530, 490, g + 100), (600, 308, g + 192))
    check(rs and rs['on'][0] == small and big and R.head(big).get('classname') == 'func_door', f'a rope from a block standing in a door: on {rs and rs["on"]}, the block {small}, the door {big}')
    p_end = rs['points'][0] if rs else None
    R.click3((530, 470, g + 50))
    check(R.picked() == [SMALL], f'the block picked: {R.picked()}')
    ed.key('Delete', frames=10)
    R.wait(lambda: not R.head(rs['ids'][0]).get('rh_rope_on'), 5)
    h = R.head(rs['ids'][0])
    r = rope_with(rs['ids'][0])
    check(not h.get('rh_rope_on') and not h.get('parentname') and r and r['on'][0] is None and near(r['points'][0], p_end, 0.01),
          f'the block deleted: the end hangs free where it was, not on the door around it: {h.get("rh_rope_on")} {h.get("parentname")}')
    R.ctrl('z')
    check((R.head(rs['ids'][0]).get('rh_rope_on') or '').split()[:1] == [str(small)], 'one undo: the block and the end on it back')
    ed.key('Escape')

    # 4. a rope copied with Ctrl+C and pasted with Ctrl+V: a chain of its own, on nothing
    R.cam([500, -100, g + 120], [6, 90])
    keep = {x['ids'][0]: x for x in ropes()}
    mid = [(a + b) / 2 for a, b in zip(rd['points'][0], rd['points'][1])]
    mid[2] -= rd['sag'][0]
    R.click3(mid)
    sel = sorted(e['id'] for c in ('move_rope', 'keyframe_rope') for e in ed.call(cmd='list', **{'class': c}, limit=500)['entities'] if e.get('selected'))
    check(sel == sorted(rd['ids']), f'the rope picked: {sel}')
    R.ctrl('c')
    ed.inp({'move': R.px((500, 200, g + 100))}, {'wait': 3}, frames=4)
    R.ctrl('v')
    new = [x for x in ropes() if x['ids'][0] not in keep]
    check(len(new) == 1, f'Ctrl+V: one more rope: {len(new)}')
    if new:
        hs = [R.head(i) for i in new[0]['ids']]
        orig = [R.head(i) for i in rd['ids']]
        check(hs[0].get('targetname') != orig[0].get('targetname') and hs[0].get('NextKey') == hs[1].get('targetname'), f'the pasted rope is its own chain: {[h.get("targetname") for h in hs]} → {hs[0].get("NextKey")}')
        check(not any(h.get('rh_rope_on') or h.get('parentname') for h in hs), f'the pasted ends hang on nothing (the blocks were not copied): {[h.get("rh_rope_on") for h in hs]}')
        check(orig[0].get('NextKey') == orig[1].get('targetname') and rope_with(rd['ids'][0])['on'][0] == plain, 'the original is as it was')
    R.save()
    path1 = R.path
    # into another map
    ed.call(cmd='app', op='close', force=True)
    R.wait(lambda: ed.rect('start:new'), 20)
    R.new_map('Другая карта')
    g2 = round(R.ground_z(0, 0))
    R.cam([0, -500, g2 + 150], [6, 90])
    ed.inp({'move': R.px((0, 0, g2 + 100))}, {'wait': 3}, frames=4)
    R.ctrl('v')
    other = ropes()
    check(len(other) == 1 and not any(R.head(i).get('rh_rope_on') or R.head(i).get('parentname') for i in other[0]['ids']) if other else False, f'pasted into another map: one rope, on nothing there: {other and other[0]["on"]}')
    R.save()
except Exception:
    import traceback
    traceback.print_exc()
    check(False, 'the check ran to its end')
finally:
    R.done()
