"""A house part keeps what the user gave its entity when the builder draws it again, by the keys and the mouse.

1. Two similar walls of one room, each named and wired to its own lamp: the north wall is dragged out by its
   arrow, which draws both again longer; each keeps its own name and output, after Ctrl+Z too, and in the file.
2. A wall whose entity has an `editor` block (visgroup, colour, as Hammer writes it) is removed with Delete,
   the map saved, Ctrl+Z, saved again: the wall is back with its id, name, output and the whole `editor` block.
3. A value typed into the card's «Высота» while the wall's recipe changes under it (a neighbour moved): the
   typed text is not lost, Enter sets it on the changed wall.
4. A map with no entities at all, `cameras` and `cordons` at its end: a room made in it is written before them.
5. A house whose east and west walls each have a window, a name and an output to their own lamp: taken by a
   double click and moved about 50 m by the arrow, mirrored from «Расставить», turned 90° from the card. Each
   wall keeps its name, window and lamp every time; saved, Ctrl+Z puts them back with the same, in the file
   too; reopened.
Frames: sbhouse/shots/part_id_*.png
usage: part_identity.py"""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'part_id'
MAP = f'{W}/maps/{tag}.vmf'
BARE = f'{W}/maps/{tag}_bare.vmf'
MOVED = f'{W}/maps/{tag}_moved.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
A, B = (-256, 64), (192, 384)
MID = ((A[0] + B[0]) / 2, (A[1] + B[1]) / 2)
ed = None


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def head(i):
    h = ed.call(cmd='io', op='get', ent=i)
    h['k'] = {k: v for k, v in h['kv']}
    return h


def side(name):
    k, at = {'east': (0, B[0]), 'west': (0, A[0]), 'north': (1, B[1]), 'south': (1, A[1])}[name]
    return next((w for w in parts('wall') if w['a'][k] == at and w['b'][k] == at), None)


def save(path):
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    time.sleep(0.4)
    return open(path, encoding='utf-8', errors='replace').read()


def entity_block(text, eid):
    m = re.search(r'(?ms)^entity\r?\n\{\r?\n\t"id" "' + str(eid) + r'"\r?\n.*?^\}', text)
    return m.group(0) if m else ''


def wait_rect(name, t=10):
    t0 = time.time()
    while time.time() - t0 < t and ed.rect(name) is None:
        ed.settle(2)
    return ed.rect(name)


def lamps(i):
    h = head(i)
    return sorted({o['target'] for o in h.get('outputs', []) if isinstance(o, dict) and 'target' in o})


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    e, w = side('east'), side('west')
    check(e and w and e['ent'] != w['ent'], f'a room: east {e and e["ent"]}, west {w and w["ent"]}')
    ed.call(cmd='io', op='set', ent=e['ent'], kv={'targetname': 'wall_e'})
    ed.call(cmd='io', op='add', ent=e['ent'], event='OnUser1', target='lamp_e', input='TurnOn')
    ed.call(cmd='io', op='set', ent=w['ent'], kv={'targetname': 'wall_w'})
    ed.call(cmd='io', op='add', ent=w['ent'], event='OnUser1', target='lamp_w', input='TurnOn')
    check(lamps(e['ent']) == ['lamp_e'] and lamps(w['ent']) == ['lamp_w'], f'each wall wired to its lamp: {lamps(e["ent"])} {lamps(w["ent"])}')

    # 1. the north wall dragged out by its arrow: east and west drawn again, longer
    ed.click('seg:Комната')
    cam([MID[0], MID[1] - 420, 900], [62, 90])
    ed.inp({'move': px((MID[0], MID[1], 0))[0]}, {'wait': 4}, frames=4)
    n = side('north')
    hp = next((h['px'] for h in info()['handles'] if n and h['ent'] == n['ent']), None)
    check(hp is not None, f'the north wall\'s arrow on screen: {hp}')
    if hp:
        ed.inp({'move': hp}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px((MID[0], B[1] + 64, n['top'] + 10))[0], 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=12)
        ed.settle(8)
    e2 = next((x for x in parts('wall') if x['a'][0] == x['b'][0] == B[0]), None)
    w2 = next((x for x in parts('wall') if x['a'][0] == x['b'][0] == A[0]), None)
    longer = e2 and w2 and max(e2['a'][1], e2['b'][1]) == B[1] + 64 and max(w2['a'][1], w2['b'][1]) == B[1] + 64
    check(longer, f'the north wall went 64 out, east and west longer: {e2 and (e2["a"], e2["b"])} {w2 and (w2["a"], w2["b"])}')
    for nm, x, want in (('east', e2, ('wall_e', ['lamp_e'])), ('west', w2, ('wall_w', ['lamp_w']))):
        got = x and (head(x['ent'])['k'].get('targetname'), lamps(x['ent']))
        check(got == want, f'the {nm} wall drawn again keeps its own name and lamp: {got}')
    ed.shot('1_dragged')
    ctrl('z')
    for nm, at, want in (('east', B[0], ('wall_e', ['lamp_e'])), ('west', A[0], ('wall_w', ['lamp_w']))):
        x = next((y for y in parts('wall') if y['a'][0] == y['b'][0] == at), None)
        got = x and (head(x['ent'])['k'].get('targetname'), lamps(x['ent']))
        check(got == want and max(x['a'][1], x['b'][1]) == B[1], f'Ctrl+Z: the {nm} wall back, with its own name and lamp: {got}')
    ctrl('y')
    text = save(MAP)
    for nm, want in (('wall_e', 'lamp_e'), ('wall_w', 'lamp_w')):
        blocks = [b for b in re.findall(r'(?ms)^entity\r?\n\{.*?^\}', text) if f'"targetname" "{nm}"' in b]
        check(len(blocks) == 1 and f'{want},TurnOn' in blocks[0] and blocks[0].count('"OnUser1"') == 1, f'in the file: one {nm}, wired to {want} only ({len(blocks)} blocks)')
    ed.stop()
    ed = None

    # 2. the east wall's entity gets an editor block, as Hammer writes one; removed, saved, Ctrl+Z, saved
    text = open(MAP, encoding='utf-8', errors='replace').read()
    nl = '\r\n' if '\r\n' in text else '\n'
    eb = next(b for b in re.findall(r'(?ms)^entity\r?\n\{.*?^\}', text) if '"targetname" "wall_e"' in b)
    eid = re.search(r'"id" "(\d+)"', eb).group(1)
    edblock = nl.join(['\teditor', '\t{', '\t\t"color" "0 180 80"', '\t\t"visgroupid" "7"', '\t\t"visgroupshown" "1"', '\t\t"logicalpos" "[0 1500]"', '\t}', ''])
    text = text.replace(eb, eb[:eb.rindex('}')] + edblock + '}')
    open(MAP, 'w', encoding='utf-8', newline='').write(text)
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Править')
    cam([MID[0] + 700, MID[1] - 200, 300], [14, 160])
    x = next((y for y in parts('wall') if y['a'][0] == y['b'][0] == B[0]), None)
    ed.inp({'move': px((B[0] + 7, MID[1] + 32, 80))[0]}, {'wait': 2}, {'click': 'left'}, frames=8)
    s = info()['sel']
    check(s and x and s['ent'] == x['ent'] == int(eid), f'the click picked the east wall {eid}: {s and s["ent"]}')
    ed.key('Delete', frames=10)
    ed.settle(8)
    check(not any(y['ent'] == int(eid) for y in parts('wall')), 'Delete removed it')
    toast = ed.ui().get('toast') or ''
    check('сначала выберите' not in toast, f'and no «Удалить: сначала выберите вещь» besides: {toast!r}')
    saved = save(MAP)
    check(not entity_block(saved, eid), f'saved: the entity {eid} is gone from the file with its last brush')
    ctrl('z')
    check(any(y['ent'] == int(eid) for y in parts('wall')), f'Ctrl+Z after the save: the wall is back as {eid} ({ed.ui().get("toast")})')
    saved = save(MAP)
    blk = entity_block(saved, eid)
    check('"targetname" "wall_e"' in blk and 'lamp_e,TurnOn' in blk, f'saved again: {eid} with its name and output')
    check('"visgroupid" "7"' in blk and '"color" "0 180 80"' in blk and '"logicalpos" "[0 1500]"' in blk and blk.count('\teditor') == 1, f'and its whole editor block: {blk[-260:]!r}')
    ed.shot('2_back')

    # 3. a value typed into «Высота» while the west wall changes under the card
    cam([MID[0] - 700, MID[1] - 200, 300], [14, 20])
    wx = next((y for y in parts('wall') if y['a'][0] == y['b'][0] == A[0]), None)
    ed.inp({'move': px((A[0] - 7, MID[1] + 32, 80))[0]}, {'wait': 2}, {'click': 'left'}, frames=8)
    s = info()['sel']
    check(s and wx and s['ent'] == wx['ent'], f'the click picked the west wall: {s and s["ent"]}')
    f = ed.rect('build:height')
    check(f is not None, 'the card shows «Высота»')
    if f and wx:
        c = [(f[0] + f[2]) / 2, (f[1] + f[3]) / 2]
        ed.inp({'move': c}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=4)
        ed.inp({'key': 'End'}, *[{'key': 'Backspace'} for _ in range(10)], {'text': '3'}, frames=6)
        n = max((y for y in parts('wall') if y['a'][1] == y['b'][1]), key=lambda y: y['a'][1])
        ed.house(op='move_wall', ent=n['ent'], by=32)
        ed.settle(12)
        ny = next(y for y in parts('wall') if y['ent'] == n['ent'])['a'][1]
        w3 = next((y for y in parts('wall') if y['ent'] == wx['ent']), None)
        check(w3 and ny != n['a'][1] and max(w3['a'][1], w3['b'][1]) == ny, f'the west wall changed while typing: {w3 and (w3["a"], w3["b"])}')
        ed.shot('3_typing')
        ed.key('Enter', frames=10)
        ed.settle(10)
        w3 = next((y for y in parts('wall') if y['ent'] == wx['ent']), None)
        h = w3 and w3['top'] - w3['base']
        check(w3 and abs(h - 3 * 52.49) < 1.0 and max(w3['a'][1], w3['b'][1]) == ny, f'Enter sets the typed 3 m on the changed wall: height {h}, {w3 and (w3["a"], w3["b"])}')
    ed.stop()
    ed = None

    # 4. a map without entities
    bare = '\n'.join(['versioninfo', '{', '\t"editorversion" "400"', '\t"mapversion" "1"', '}', 'world', '{', '\t"id" "1"', '\t"mapversion" "1"', '\t"classname" "worldspawn"', '\t"skyname" "sky_day01_01"', '}',
                      'cameras', '{', '\t"activecamera" "-1"', '}', 'cordons', '{', '\t"active" "0"', '}', ''])
    open(BARE, 'w', encoding='utf-8', newline='').write(bare)
    ed = Ed(tag + 'c', {'WF_SCALE': '1.0'}, args=(BARE,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    # a floor to stand on (a world brush, still no entity), the room by the port: the file is what is checked
    ed.call(cmd='brush', op='box', lo=[-512, -256, -32], hi=[512, 640, 0])
    ed.settle(6)
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    check(len(parts('wall')) == 4, f'a room in the empty map: {len(parts("wall"))} walls')
    out = save(BARE)
    first, cams = out.find('\nentity'), out.find('\ncameras')
    check(0 < first < cams and out.rstrip().endswith('}') and out.find('\ncordons') > cams, f'its entities are written before cameras and cordons: entity at {first}, cameras at {cams}')
    ed.stop()
    ed = Ed(tag + 'd', {'WF_SCALE': '1.0'}, args=(BARE,))
    ed.wait_loaded()
    time.sleep(2)
    check(len(parts('wall')) == 4, f'opened again: the room is there ({len(parts("wall"))} walls)')
    ed.stop()
    ed = None

    # 5. a house whose two windowed walls are named and wired, moved 50 m, mirrored, turned 90°
    shutil.copy2(TESTMAP, MOVED)
    ed = Ed(tag + 'e', {'WF_SCALE': '1.0'}, args=(MOVED,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    for nm, at in (('wall_e', 'east'), ('wall_w', 'west')):
        x = side(at)
        ed.house(op='opening', ent=x['ent'], u=120, kind='window')
        x = side(at)
        ed.call(cmd='io', op='set', ent=x['ent'], kv={'targetname': nm})
        ed.call(cmd='io', op='add', ent=x['ent'], event='OnUser1', target='lamp_' + nm[-1], input='TurnOn')
    ed.key('Escape')
    ed.call(cmd='tool', name='select')

    def named():
        """Name → (the wall's plan ends, its windows, its lamps) for every named wall part."""
        out = {}
        for w in parts('wall'):
            n = head(w['ent'])['k'].get('targetname')
            if n:
                out.setdefault(n, []).append((w['a'], w['b'], len(w['ops']), lamps(w['ent'])))
        return out

    def ok_names(tag_, xform):
        got = named()
        for nm in ('wall_e', 'wall_w'):
            want = [(xform(home[nm][0][0]), xform(home[nm][0][1]))]
            have = got.get(nm, [])
            ends_ok = len(have) == 1 and sorted(map(tuple, have[0][:2])) == sorted(map(tuple, want[0]))
            check(ends_ok and have[0][2] == 1 and have[0][3] == ['lamp_' + nm[-1]], f'{tag_}: {nm} keeps its name, window and lamp at {want}: {have}')

    def pick_house():
        ed.call(cmd='tool', name='select')
        ed.key('Escape', frames=4)
        cam([MID[0] - 200, A[1] - 700, 400], [20, 75])
        q = px((A[0] + 64, A[1] - 7, 80))[0]
        ed.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=10)
        if len(ed.call(cmd='brush', op='info').get('ids') or []) < 4:
            ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
        return ed.call(cmd='brush', op='info')

    def drag_x(d):
        ed.click('tool:Двигать', frames=6) if ed.rect('tool:Двигать') else ed.key('w')
        ed.settle(6)
        h = ed.call(cmd='ui').get('handles') or {}
        tip = (h.get('tips') or [None])[0]
        if not (tip and h.get('pivot')):
            return False
        piv = h['pivot']
        a, b = px(piv, (piv[0] + d, piv[1], piv[2]))
        start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
        end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
        ed.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(start[0] + end[0]) / 2, (start[1] + end[1]) / 2], 'frames': 10}},
               {'drag': {'to': end, 'frames': 10}}, {'wait': 3}, {'release': 'left'}, frames=12)
        ed.settle(10)
        return True

    home = named()
    check(set(home) == {'wall_e', 'wall_w'} and all(len(v) == 1 and v[0][2] == 1 for v in home.values()), f'two named walls with a window each: {home}')
    same = lambda p: p

    # a) moved about 50 m along X by the arrow, from far enough to see both places
    sel = pick_house()
    check(len(sel.get('ids') or []) >= 4, f'a double click takes the house: {len(sel.get("ids") or [])} brushes')
    cam([MID[0] + 1300, MID[1], 3600], [89, 90])
    moved_ok = drag_x(2624)
    walls_now = parts('wall')
    dx = (min(w['a'][0] for w in walls_now) - A[0]) if walls_now else 0
    check(moved_ok and dx > 2400, f'the house went {dx} units (about {dx / 52.49:.0f} m) along X')
    ok_names('moved', lambda p: [p[0] + dx, p[1]])
    ed.shot('5a_moved')
    save(MOVED)
    ctrl('z')
    ok_names('moved, saved, Ctrl+Z', same)
    text = save(MOVED)
    for nm in ('wall_e', 'wall_w'):
        blocks = [b for b in re.findall(r'(?ms)^entity\r?\n\{.*?^\}', text) if f'"targetname" "{nm}"' in b]
        check(len(blocks) == 1 and f'lamp_{nm[-1]},TurnOn' in blocks[0], f'in the file after the undo: one {nm}, wired ({len(blocks)})')

    # b) mirrored along X from «Расставить»
    pick_house()
    wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    wait_rect('arrange:sel.mirror_x')
    ed.click('arrange:sel.mirror_x', frames=12)
    ed.settle(10)
    walls_now = parts('wall')
    xs = sorted({w['a'][0] for w in walls_now if w['a'][0] == w['b'][0]})
    c2 = (xs[0] + xs[-1]) if xs else 0
    check(xs and abs(xs[-1] - xs[0] - (B[0] - A[0])) < 1, f'mirrored in place: x {xs}')
    ok_names('mirrored', lambda p: [c2 - p[0], p[1]])
    ed.shot('5b_mirrored')
    save(MOVED)
    ctrl('z')
    ok_names('mirrored, saved, Ctrl+Z', same)

    # c) turned 90° from the card
    sel = pick_house()
    wait_rect('brush:rot_r')
    ed.click('brush:rot_r', frames=12)
    ed.settle(10)
    walls_now = parts('wall')
    turned = walls_now and {round(w['a'][0] - w['b'][0]) == 0 for w in walls_now} == {True, False}
    e_now = next((v for k, v in named().items() if k == 'wall_e'), [])
    horiz = e_now and abs(e_now[0][0][1] - e_now[0][1][1]) < 1
    check(turned and horiz, f'turned 90°: the east wall now runs along X: {e_now}')
    got = named()
    for nm in ('wall_e', 'wall_w'):
        have = got.get(nm, [])
        check(len(have) == 1 and have[0][2] == 1 and have[0][3] == ['lamp_' + nm[-1]], f'turned: {nm} keeps its name, window and lamp: {have}')
    ed.shot('5c_turned')
    save(MOVED)
    ctrl('z')
    ok_names('turned, saved, Ctrl+Z', same)
    text = save(MOVED)
    ed.stop()
    ed = Ed(tag + 'f', {'WF_SCALE': '1.0'}, args=(MOVED,))
    ed.wait_loaded()
    time.sleep(2)
    ok_names('reopened', same)
    ed.stop()
    ed = None
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for f in os.listdir(f'{W}/maps'):
        if f.startswith(tag):
            p = f'{W}/maps/{f}'
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
sys.exit(1 if FAILS else 0)
