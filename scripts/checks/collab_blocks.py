"""«Править вместе», срез 2: blocks and built parts, face materials, groups, links, a house carried with what is in
it, and copies named at the same moment, between a headless server and two editors.

Real input in A builds a room with a ceiling, cuts a door into a wall, takes the house with the lamp inside and
drags it, groups two lamps. Each of those must reach B as one change; a wall A holds is held whole (B cannot
take one of its blocks, B's paint on it is refused); once A lets go, B paints it and A sees it; B links a
button to a door; A and B copy the two gates named «vorota» at the same moment and the copies do not end up
with one name. The server's saved file has unique ids inside every brush, the links, the materials and the
groups file, and opens to exactly what both editors have.

    python -I scripts/checks/collab_blocks.py
"""
import json, os, sys, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, Server, box, check, same, until, WALL  # noqa: E402

L.init('sbcollab2', 'blocks')
FLOOR = 'CONCRETE/CONCRETEFLOOR001A'
PAINT = 'WOOD/WOODFLOOR001A'
L.write_map(
    [box(-1024, -1024, -16, 1024, 1024, 0, FLOOR, 2)],
    'entity\n{\n\t"id" "1000"\n\t"classname" "func_button"\n\t"targetname" "knopka"\n\t"spawnflags" "1025"\n'
    + box(600, 600, 0, 616, 616, 48, WALL, 41) + '}\n'
    'entity\n{\n\t"id" "1010"\n\t"classname" "func_door"\n\t"targetname" "vorota"\n\t"movedir" "0 90 0"\n'
    + box(600, -400, 0, 608, -336, 96, WALL, 51) + '}\n'
    'entity\n{\n\t"id" "1020"\n\t"classname" "func_door"\n\t"targetname" "vorota"\n\t"movedir" "0 90 0"\n'
    + box(800, -400, 0, 808, -336, 96, WALL, 61) + '}\n'
    'entity\n{\n\t"id" "1100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-600 -600 8"\n}\n'
    'entity\n{\n\t"id" "1101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "-600 600 96"\n}\n'
    'entity\n{\n\t"id" "1102"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "-500 600 96"\n}\n')
MAP_IDS_TOP = 1102

SERVER = Server()
A = B = None


def house(ed, **kw):
    return ed.call(cmd='house', **kw)


def px(ed, *pts):
    return house(ed, op='screen', pts=[list(p) for p in pts])['px']


def parts(ed, kind=None):
    return [p for p in house(ed, op='info')['parts'] if kind is None or p['kind'] == kind]


def south(ed):
    ws = [w for w in parts(ed, 'wall') if abs(w['a'][1] - w['b'][1]) < 1 and min(w['a'][1], w['b'][1]) < -200]
    return ws[0] if ws else None


def step(ed, what, fn):
    """Runs fn (real input in ed); asserts it went out as exactly one accepted change."""
    n0 = ed.accepted()
    fn()
    ed.quiet(15)
    n = ed.accepted() - n0
    check(n == 1, f'{what}: one change to the server ({n})')
    return n


try:
    A = Ed('a')
    B = Ed('b')
    A.join('Аня', SERVER.port)
    B.join('Боря', SERVER.port)
    check(bool(same(A, B)), 'both on the same map')

    # ---------------------------------------------------------------- A builds a room with a ceiling by hand
    A.call(cmd='camera', pos=[-64, -900, 200], ang=[8, 90])
    A.settle(6)
    A.click('group:build') if A.rect('tool:Стена') is None else None
    A.click('tool:Стена')
    house(A, op='settings', plinth=False)
    A.click('seg:Комната')
    A.click('build:room_ceiling')
    a, b = px(A, (-256, -256, 0), (128, 64, 0))

    def room():
        A.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 2}, {'release': 'left'}, frames=8)
    step(A, 'a room with its ceiling', room)
    walls_a = parts(A, 'wall')
    check(len(walls_a) == 4, f'four walls in A: {len(walls_a)}')
    check(until('B has the room', lambda: len(parts(B, 'wall')) == 4 and len(parts(B)) == len(parts(A)), 10) is not None,
          f'B has the same built parts: {[p["kind"] for p in parts(B)]}')
    check(bool(same(A, B)), 'and the same map')
    A.shot('1_room')

    # ---------------------------------------------------------------- a door cut into the south wall: several blocks rebuilt, one change
    A.click('seg:Проём')
    A.click('build:op:door')
    d = px(A, (-128, -262, 40))[0]
    step(A, 'the door opening', lambda: A.inp({'move': d}, {'wait': 4}, {'click': 'left'}, frames=8))
    sa = south(A)
    check(sa and sa['openings'] == 1 and sa['brushes'] >= 3, f'A: the wall is rebuilt in blocks round a door: {sa and (sa["openings"], sa["brushes"])}')
    sb = until('B has the door', lambda: (lambda w: w and w['openings'] == 1 and w)(south(B)), 10)
    check(bool(sb) and sorted(sb['solids']) == sorted(sa['solids']), f'B has the same wall blocks: {sb and sb["solids"]} vs {sa["solids"]}')
    check(bool(same(A, B)), 'same map after the door')
    A.key('Escape')
    A.key('Escape')

    # ---------------------------------------------------------------- A holds the wall: it is held whole
    A.call(cmd='tool', name='select')
    A.settle(4)
    wall = south(A)
    click_at = px(A, (40, -262, 60))[0]
    A.inp({'move': click_at}, {'wait': 3}, {'click': 'left'}, frames=10)
    picked = A.call(cmd='brush', op='info')
    check(picked['selected'] >= 1, f'a click picks the wall in A: {picked["selected"]} blocks')
    want = set(wall['solids']) | {wall['ent']}
    held = until('B sees the whole wall held', lambda: want <= set(B.st()['held_by_others'].get('Аня', [])), 10)
    check(bool(held), f'B sees every block of the wall held by Аня, not just the one clicked: {sorted(want - set(B.st()["held_by_others"].get("Аня", [])))} missing')
    one = sorted(wall['solids'])[-1]
    B.call(cmd='brush', op='select', brush=one)
    B.settle(4)
    check(until('B loses it', lambda: B.call(cmd='brush', op='info')['selected'] == 0, 5) is not None, 'B cannot take one block of the held wall')
    check(any('занято' in n for n in B.st()['notes']), 'B is told «занято»')
    B.shot('2_held_wall')

    # B paints a face of the held wall: refused, B's copy goes back to the server's
    r0 = B.st()['rejected']
    B.call(cmd='face', op='select', brush=one, side=0)
    B.call(cmd='face', op='material', material=PAINT)
    check(until('refused', lambda: B.st()['rejected'] > r0, 10) is not None, 'paint on a held wall is refused')
    check(bool(same(A, B)), 'and B is back to the same map as A')
    check(PAINT not in B.call(cmd='brush', op='text', brush=one)['text'], 'B\'s wall shows no paint')

    # A lets go; B paints; A sees it
    A.key('Escape', frames=6)
    A.call(cmd='select', clear=True)
    A.settle(4)
    until('released', lambda: not B.st()['held_by_others'].get('Аня'), 10)
    B.call(cmd='face', op='select', brush=one, side=0)
    B.call(cmd='face', op='material', material=PAINT)
    B.call(cmd='face', op='clear')
    check(until('A sees the paint', lambda: PAINT in A.call(cmd='brush', op='text', brush=one)['text'], 10) is not None, 'once A let go, B\'s paint reaches A')

    # ---------------------------------------------------------------- B links the button to the first gate
    B.call(cmd='mech', op='link', **{'from': 1000}, event='OnPressed', to=1010, input='Open')
    check(until('A sees the link', lambda: any('Open' in str(x) for x in A.call(cmd='mech', op='links', ent=1000)['links']), 10) is not None,
          'B\'s link from the button to the gate reaches A')
    check(bool(same(A, B)), 'same map after the link')

    # ---------------------------------------------------------------- a lamp inside, then the house carried by hand
    lamp = A.call(cmd='place', **{'class': 'light'}, pos=[-60, -100, 96], ground=False)['id']
    A.key('Escape', frames=4)
    A.quiet()
    until('B has the lamp', lambda: any(e['id'] == lamp for e in B.call(cmd='list', **{'class': 'light'})['entities']), 10)
    check(lamp > MAP_IDS_TOP, f'the lamp takes an id from A\'s range: {lamp}')
    A.call(cmd='tool', name='select')
    A.key('Escape', frames=4)
    q = px(A, (40, -262, 60))[0]
    A.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=10)
    bi = A.call(cmd='brush', op='info')
    check(bi['selected'] > 4, f'a double click takes the house: {bi["selected"]} blocks')
    held = until('B sees the lamp held with the house', lambda: lamp in B.st()['held_by_others'].get('Аня', []), 10)
    check(bool(held), 'the lamp that goes along is held with the house')
    before_lamp = [e for e in B.call(cmd='list', **{'class': 'light'})['entities'] if e['id'] == lamp][0]['origin']
    h = until('handles', lambda: (A.call(cmd='ui').get('handles') or {}).get('tips'), 5)
    start = h[0]

    def carry():
        A.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [start[0] + 80, start[1]], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=10)
    step(A, 'the house moved with the lamp', carry)
    after_lamp = until('B sees the lamp moved', lambda: (lambda o: o != before_lamp and o)([e for e in B.call(cmd='list', **{'class': 'light'})['entities'] if e['id'] == lamp][0]['origin']), 10)
    check(bool(after_lamp), f'B sees the lamp carried: {before_lamp} -> {after_lamp}')
    check(bool(same(A, B)), 'B has the whole house where A put it')
    A.shot('3_carried')
    B.shot('3_carried_seen')
    A.key('Escape', frames=4)
    A.call(cmd='select', clear=True)
    A.settle(4)

    # ---------------------------------------------------------------- A groups the two lamps of the map by Ctrl+G
    A.call(cmd='select', ids=[1101, 1102])
    A.settle(3)
    A.ctrl('G')
    check(until('A has a group', lambda: A.call(cmd='status').get('groups') == 1, 5) is not None, 'Ctrl+G groups them in A')
    check(until('B has the group', lambda: B.call(cmd='status').get('groups') == 1, 10) is not None, 'B gets the group')
    A.call(cmd='select', clear=True)
    A.settle(3)

    # ---------------------------------------------------------------- both copy a gate named «vorota» at the same moment
    A.quiet()
    B.quiet()
    A.call(cmd='brush', op='select', brush=51)
    B.call(cmd='brush', op='select', brush=61)
    A.settle(3)
    B.settle(3)
    res = {}

    def dup(ed):
        res[ed.who] = ed.try_call(cmd='duplicate', offset=[0, 200, 0])
    ts = [threading.Thread(target=dup, args=(e,)) for e in (A, B)]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    check(all(ok for ok, _ in res.values()), f'both copies made in their editors: {res}')
    time.sleep(1.5)
    A.quiet()
    B.quiet()
    check(bool(same(A, B, timeout=15)), 'A and B agree after copying at once')
    notes = A.st()['refused'] + B.st()['refused']
    print('     refused:', notes, flush=True)

    # ---------------------------------------------------------------- save by Ctrl+S in B: what the file holds
    B.ctrl('S')
    sv = until('saved', lambda: (lambda s: s['saved'] and s['saved']['ok'] and s['saved'])(B.st()), 20)
    check(bool(sv), f'Ctrl+S in B has the server save: {sv}')
    solids = L.vmf_solid_ids(L.MAP)
    flat = [i for s in solids for i in s]
    dupes = sorted({i for i in flat if flat.count(i) > 1})
    check(not dupes, f'every id inside the file\'s brushes is unique ({len(flat)} ids in {len(solids)} brushes): {dupes[:10]}')
    nm = L.vmf_names(L.MAP)
    copies = [n for n in nm if n.startswith('vorota') and n != 'vorota']
    check(nm.count('vorota') == 2 and len(copies) == len(set(copies)), f'the gates keep their shared name and no two copies share one: {sorted(n for n in nm if n.startswith("vorota"))}')
    text = open(L.MAP, encoding='utf-8').read()
    check(PAINT in text, 'the file has B\'s paint')
    check('OnPressed' in text and 'vorota' in text.split('OnPressed', 1)[1][:80].lower(), 'the file has the button\'s link to the gate')
    gfile = os.path.join(os.path.dirname(L.MAP), '.blocks.wfgroups.json')
    g = json.load(open(gfile, encoding='utf-8')) if os.path.exists(gfile) else {}
    check(len(g.get('groups', [])) == 1 and sorted(m[0] for m in g['groups'][0]) == [1101, 1102], f'the groups file beside the map has the group: {g}')

    # ---------------------------------------------------------------- the saved file opens to exactly what A has
    want = A.digest()
    code = SERVER.stop()
    check(code == 0, f'the server stops and saves (exit {code})')
    B.collab('leave')
    B.call(cmd='open', path=L.MAP, force=True)
    until('B opened the file', lambda: B.call(cmd='status').get('loaded') and os.path.samefile(B.call(cmd='status')['file'], L.MAP), 120)
    check(B.digest() == want, 'the saved file opens to exactly the map A has')
    check(len(parts(B, 'wall')) == 4, 'with its four built walls still built parts')
    B.shot('4_reopened')
finally:
    for e in (A, B):
        if e:
            e.kill()
    SERVER.kill()

L.finish('collab_blocks')
