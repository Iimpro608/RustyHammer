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
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run  # noqa: E402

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

    # 1a. a block's height typed, a click on another block
    R.cam([392, -700, g + 120], [6, 90])
    lo_hi, ids = bounds((332, -300, g + 30))
    h0 = lo_hi[1][2] - lo_hi[0][2] if lo_hi else None
    n = type_then_click('brush:height', '150', (452, -300, g + 30))
    sel = ed.call(cmd='brush', op='info')
    check(sel.get('ids') == [B2], f'the click picked the other block: {sel.get("ids")}')
    b2 = sel.get('bounds')
    check(b2 and abs((b2[1][2] - b2[0][2]) - 64) < 0.5, f'the other block is unchanged: {b2}')
    check(undo_len() == n + 1, f'one undo step: {n} → {undo_len()}')
    print(ed.shot('1a_block'))
    b1, _ = bounds((332, -300, g + 30))
    check(b1 and abs((b1[1][2] - b1[0][2]) - 150) < 0.5, f'the first block got the typed height 150: {b1}')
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
    n = type_then_click('brush:height', f'{hw + 40:g}', (452, -300, g + 30)) if ed.rect('brush:height') else None
    if n is None:
        check(False, 'the wall card has a height field')
    else:
        sel = ed.call(cmd='brush', op='info')
        check(sel.get('ids') == [B2], f'the click picked the block: {sel.get("ids")}')
        check(undo_len() == n + 1, f'one undo step: {n} → {undo_len()}')
        R.cam([0, 600, top + 120], [12, -90])
        wn2, _ = bounds((0, 128 + t / 2, (f + top) / 2))
        check(wn2 and abs(wn2[1][2] - (wn[0][2] + hw + 40)) < 0.5, f'the wall got the typed height: {wn and wn[1][2]} → {wn2 and wn2[1][2]}')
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
finally:
    R.done()
