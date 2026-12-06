"""Copy between maps by real keys, on sandbox copies of the build-tool test map. Map A holds a house from
«Дом целиком», a door that slides, and a lamp with a button that switches it and opens the door. In one
editor: the lot is picked in A, Ctrl+C, map B opened (A is gone from the window), the cursor put on open
ground, Ctrl+V. From B as saved: everything came over standing on the ground under the cursor, ids are
new and do not collide, the names that were free in B stayed and the taken one got a new name, the
button still drives its lamp and door, the house is still a house (its rooms group and its recipe). One
Ctrl+Z takes the whole paste, Ctrl+Y brings it back. A second Ctrl+V gives every name anew. B saved and
opened again reads back byte for byte; A is never written. Then a second editor started afresh on another
copy of B pastes the same piece from the clipboard the first one left — two editors through the system
clipboard. The system clipboard is the file in WF_CLIPBOARD_TEXT_FILE here, and the picture one (WF_CLIPBOARD_FILE)
a file that is not there: the owner's clipboard is never read or touched.
usage: tabs_clip.py [scale]   (a scale other than 1.0 only takes the frames of the menus)"""
import hashlib, os, re, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'tabs_' + scale.replace('.', '')
A = f'{W}/maps/{tag}_a.vmf'
B = f'{W}/maps/{tag}_b.vmf'
B2 = f'{W}/maps/{tag}_b2.vmf'
CLIP = f'{W}/{tag}_clipboard.txt'
for f in (CLIP,):
    if os.path.exists(f):
        os.remove(f)
install_copy()

ids = [100000]


def nid():
    ids[0] += 1
    return ids[0]


def side(p, mat):
    return (f'\t\tside\n\t\t{{\n\t\t\t"id" "{nid()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat}"\n'
            f'\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"rotation" "0"\n'
            f'\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')


def box(x0, y0, z0, x1, y1, z1, mat='DEV/DEV_MEASUREGENERIC01B'):
    s = f'\tsolid\n\t{{\n\t\t"id" "{nid()}"\n'
    s += side(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mat)
    s += side(f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', mat)
    s += side(f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', mat)
    s += side(f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})', mat)
    s += side(f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', mat)
    s += side(f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})', mat)
    return s + '\t}\n'


def ent(kv, solids='', conn=None):
    s = f'entity\n{{\n\t"id" "{nid()}"\n' + ''.join(f'\t"{k}" "{v}"\n' for k, v in kv.items())
    if conn:
        s += '\tconnections\n\t{\n' + ''.join(f'\t\t"{k}" "{v}"\n' for k, v in conn) + '\t}\n'
    return s + solids + '}\n'


# A: the mechanism a few steps east of where the house goes; B: a lamp of its own with the same name
mech = (ent({'classname': 'light', 'targetname': 'lampa', 'origin': '-1000 -900 40', '_light': '255 220 150 200', 'spawnflags': '1'})
        + ent({'classname': 'func_door', 'targetname': 'dver', 'movedir': '0 90 0', 'speed': '100', 'wait': '-1', 'lip': '4'}, box(-640, -1240, 0, -576, -1232, 112))
        + ent({'classname': 'func_button', 'targetname': 'knopka', 'spawnflags': '1025', 'wait': '1', 'speed': '5', 'movedir': '0 0 0'},
              box(-520, -1240, 48, -512, -1232, 56), conn=[('OnPressed', 'lampa,Toggle,,0,-1'), ('OnPressed', 'dver,Open,,0,-1')]))
other = ent({'classname': 'light', 'targetname': 'lampa', 'origin': '1000 1000 96', '_light': '200 200 255 100'})
base = open(TESTMAP, encoding='utf-8').read().replace('\r\n', '\n')
open(A, 'w', newline='\r\n', encoding='utf-8').write(base.replace('cameras\n{', mech + 'cameras\n{'))
open(B, 'w', newline='\r\n', encoding='utf-8').write(base.replace('cameras\n{', other + 'cameras\n{'))
shutil.copy2(B, B2)


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


# ---- reading a saved map back
def blocks(text, name):
    """Top-level blocks `name { … }` with their text."""
    out, i = [], 0
    pat = re.compile(r'^' + name + r'\s*\{', re.M)
    while True:
        m = pat.search(text, i)
        if not m:
            return out
        depth, j = 0, m.end() - 1
        while True:
            c = text[j]
            depth += (c == '{') - (c == '}')
            j += 1
            if depth == 0:
                break
        out.append(text[m.start():j])
        i = j


def kvs(block):
    """Keys of the block's own level (not of its solids or connections)."""
    out, depth = {}, 0
    for line in block.split('\n')[1:]:
        s = line.strip()
        if s == '{':
            depth += 1
        elif s == '}':
            depth -= 1
        elif depth == 1:
            m = re.match(r'"([^"]*)" "([^"]*)"', s)
            if m:
                out.setdefault(m.group(1).lower(), m.group(2))
    return out


def outputs(block):
    m = re.search(r'connections\s*\{([^}]*)\}', block)
    return re.findall(r'"([^"]*)" "([^"]*)"', m.group(1)) if m else []


def points(block):
    return [tuple(float(x) for x in t) for t in re.findall(r'\(([-\d.e]+) ([-\d.e]+) ([-\d.e]+)\)', block)]


def all_ids(text):
    """Ids of entities, solids and sides: none may repeat."""
    return [int(x) for x in re.findall(r'^\s*"id" "(\d+)"', text, re.M)]


def read(p):
    t = open(p, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    return t, [(kvs(b), b) for b in blocks(t, 'entity')]


ed = None
fails0 = len(FAILS)


def start(map_path):
    e = Ed(tag + '_' + os.path.basename(map_path).split('.')[0], {'WF_SCALE': scale, 'WF_CLIPBOARD_TEXT_FILE': CLIP, 'WF_CLIPBOARD_FILE': W + '/no_picture.png', 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(map_path,))
    e.wait_loaded()
    time.sleep(2)
    return e


def ctrl(k, frames=10):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=frames)


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def ground_at(x, y):
    r = ed.call(cmd='raycast', **{'from': [x, y, 900], 'dir': [0, 0, -1]})
    return r['point'][2] if r.get('hit') else None


try:
    ed = start(A)
    # the house: «Дом целиком» put down as the build tool does it and saved into A; from here on A must not change
    ed.call(cmd='camera', pos=[-800, -2300, 900], ang=[35, 90])
    ed.settle(8)
    ok, h = ed.try_call(cmd='house', op='house', a=[-1000, -900], size='m', rooms=2, turn=0, leaf=True)
    if not ok:
        # no door models in this sandbox: the house without leaves, the slide door stands for the door
        print('   leaves:', h)
        h = ed.house(op='house', a=[-1000, -900], size='m', rooms=2, turn=0, leaf=False)
    check(len(h.get('ents') or []) > 4, f'map A has a house: {h}')
    ed.settle(8)
    ed.call(cmd='save')
    a_hash = sha(A)
    # the picking as in «Блоки»: the house, the door and the button; the lamp inside the house and the leaves go along
    ta, ea = read(A)
    solids = []
    for k, b in ea:
        if 'rh_part' in k or k.get('classname') in ('func_door', 'func_button'):
            solids += [int(x) for x in re.findall(r'\tsolid\n\t\{\n\t\t"id" "(\d+)"', b)]
    # «Всё» (Alt+1): blocks and things picked together; a narrower mode would drop one kind
    ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
    ed.call(cmd='brush', op='select', ids=solids)
    print('   after brush select', {k: (len(v) if isinstance(v, list) else v) for k, v in ed.call(cmd='brush', op='info').items() if 'sel' in k or k == 'ids'})
    bi = ed.call(cmd='brush', op='info')
    print('   brush sel', {k: (len(v) if isinstance(v, list) else v) for k, v in bi.items() if 'sel' in k or k == 'ids'})
    st = ed.call(cmd='status')
    print('   picked things', st.get('selected'), 'blocks', len(solids))
    ed.shot('a_picked')
    if scale != '1.0':
        # only the frames: the menu of a picked thing with «Копировать» and «Вырезать»
        # the «Сохранено» note goes in a few seconds; the roof stays clear of the weather offer at any scale
        time.sleep(5)
        roof = px((-1000, -900, 150))[0]
        ed.inp({'move': roof}, {'wait': 3}, {'click': 'right'}, frames=10)
        ed.shot('menu_things')
        ed.key('Escape')
        ed.stop()
        ed = None
        sys.exit(1 if FAILS else 0)

    # Ctrl+C by real keys; the clipboard now holds our piece
    ctrl('c')
    txt = open(CLIP, encoding='utf-8').read() if os.path.exists(CLIP) else ''
    check(txt.startswith('RUSTYHAMMER-CLIP 1'), f'Ctrl+C put the piece on the clipboard ({len(txt)} chars)')
    clip_n = ed.call(cmd='status').get('clipboard')
    check(bool(clip_n), f'the window knows what it holds: {clip_n}')
    a_names = {k.get('targetname') for k, _ in read(A)[1]}

    # map B in the same window: A is closed, the clipboard stays
    # the house was never saved into A: opening B leaves it behind
    ed.call(cmd='open', path=B, force=True)
    ed.wait_loaded()
    time.sleep(2)
    ed.call(cmd='camera', pos=[-800, 0, 1100], ang=[50, 90])
    ed.settle(8)
    target = (-800, 900, 0)
    gz = ground_at(target[0], target[1])
    print('   ground under the target', gz)
    t0, e0 = read(B)
    n0 = len(e0)
    p = px(target)[0]
    ed.inp({'move': p}, {'wait': 6}, frames=6)
    ctrl('v', frames=16)
    time.sleep(1)
    ed.shot('b_pasted')
    ed.call(cmd='save')
    t1, e1 = read(B)
    new = [(k, b) for k, b in e1 if int(k['id']) not in {int(x['id']) for x, _ in e0}]
    classes = sorted(k.get('classname') for k, _ in new)
    print('   pasted classes', classes)
    check(any(c == 'func_door' for c in classes) and any(c == 'func_button' for c in classes) and any(c == 'light' for c in classes),
          'the door, the button and the lamp came over')
    parts = [(k, b) for k, b in new if 'rh_part' in k]
    check(len(parts) >= 6, f'the house came over as built parts: {len(parts)}')
    idl = all_ids(t1)
    check(len(idl) == len(set(idl)), f'no id is used twice in B ({len(idl)} ids)')
    names = [k.get('targetname') for k, _ in e1 if k.get('targetname')]
    check(len(names) == len(set(n.lower() for n in names)), f'names in B are unique: {sorted(names)}')
    by_class = {k.get('classname'): k for k, _ in new}
    lamp_name = by_class['light'].get('targetname')
    check(lamp_name and lamp_name != 'lampa', f'the lamp got a new name, «lampa» is B\'s own: {lamp_name}')
    check(by_class['func_door'].get('targetname') == 'dver' and by_class['func_button'].get('targetname') == 'knopka',
          'names free in B stayed as they were')
    btn = next(b for k, b in new if k.get('classname') == 'func_button')
    outs = outputs(btn)
    check(any(v.startswith(lamp_name + ',') for _, v in outs) and any(v.startswith('dver,') for _, v in outs),
          f'the button drives the pasted lamp and door: {outs}')
    groups = {re.search(r'g=(r\d+)', k['rh_part']).group(1) for k, _ in parts if re.search(r'g=(r\d+)', k['rh_part'])}
    check(len(groups) == 2, f'the house keeps its two rooms: {groups}')
    zs = [pt[2] for _, b in new for pt in points(b)]
    xs = [pt[0] for _, b in new for pt in points(b)]
    ys = [pt[1] for _, b in new for pt in points(b)]
    lo = min(zs) if zs else None
    mid = ((min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2) if xs else None
    print('   pasted bottom', lo, 'middle', mid)
    check(lo is not None and gz is not None and abs(lo - gz) <= 1.0, f'the piece stands on the ground under the cursor: bottom {lo}, ground {gz}')
    check(mid is not None and abs(mid[0] - target[0]) <= 96 and abs(mid[1] - target[1]) <= 96, f'its middle is where the cursor was: {mid} vs {target[:2]}')
    check(sha(A) == a_hash, 'map A is unchanged byte for byte')

    # one undo takes the whole paste, redo brings it back
    ctrl('z')
    ed.call(cmd='save')
    check(read(B)[0] == t0, f'one Ctrl+Z takes the whole paste: B is as it was before, blocks and wires too ({len(read(B)[1])} entities, {n0} before)')
    ctrl('y')
    ed.call(cmd='save')
    check(read(B)[0] == t1, 'Ctrl+Y brings back exactly what was pasted')

    # a second paste a little further: all names new again
    p2 = px((-800, 1500, 0))[0]
    ed.inp({'move': p2}, {'wait': 6}, frames=6)
    ctrl('v', frames=16)
    ed.call(cmd='save')
    t2, e2 = read(B)
    names2 = [k.get('targetname') for k, _ in e2 if k.get('targetname')]
    check(len(names2) == len(set(n.lower() for n in names2)) and len(names2) == len(names) + 3, f'a second paste gives new names again: {sorted(names2)}')
    idl2 = all_ids(t2)
    check(len(idl2) == len(set(idl2)), 'no id is used twice after the second paste')
    b_hash = sha(B)

    # opened again it reads back the same
    ed.call(cmd='open', path=B, force=True)
    ed.wait_loaded()
    time.sleep(1)
    back = f'{W}/maps/{tag}_b_again.vmf'
    if os.path.exists(back):
        os.remove(back)
    ed.call(cmd='save', path=back)
    check(sha(back) == b_hash, 'B opened again and written out is byte for byte the same')
    check(sha(A) == a_hash, 'map A is still unchanged')
    ed.stop()
    ed = None

    # a second editor, started afresh on another copy of B: the clipboard the first one left
    ed = start(B2)
    ed.call(cmd='camera', pos=[-800, 0, 1100], ang=[50, 90])
    ed.settle(8)
    n_b2 = len(read(B2)[1])
    p = px((-800, 900, 0))[0]
    ed.inp({'move': p}, {'wait': 6}, frames=6)
    ctrl('v', frames=16)
    ed.call(cmd='save')
    e3 = read(B2)[1]
    check(len(e3) == len(e1) - n0 + n_b2, f'another editor pastes the same piece from the clipboard ({len(e3) - n_b2} things)')
    ed.shot('b2_pasted')
    ed.stop()
    ed = None
    print('saved', B)
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        try:
            ed.shot('end')
        except Exception:
            pass
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
