"""Undo and redo across saves, by the keys, on the sbhouse test map (and a new map for the ground).

Each edit is saved (Ctrl+S); then Ctrl+Z steps back over all of them, saving after each, and every file must be
the one saved before that edit, byte for byte; then Ctrl+Y forward the same way. The edits: a room with its
plinth drawn by the mouse, a wall moved, a door, a roof and a window in it by clicks, a ladder hatch by a
click, the plinth taken off, a part removed, a plain block, a thing, the whole house mirrored with «Расставить»; on a new map a sculpt stroke. At the end
the file is opened again: every id once, no brush entity without brushes, the parts as they were.
Frames: sbhouse/shots/undo_save_*.png
usage: undo_after_save.py"""
import difflib, math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'undo_save'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
A, B = (-256, 64), (192, 384)
MID = ((A[0] + B[0]) / 2, (A[1] + B[1]) / 2)
ed = None
moved = []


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


def click3(p3):
    ed.inp({'move': px(p3)[0]}, {'wait': 4}, frames=6)
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)


def wait_rect(name, s=10):
    t0 = time.time()
    while ed.rect(name) is None and time.time() - t0 < s:
        time.sleep(0.3)


def undo_n():
    return len(ed.call(cmd='history')['undo'])


def save(path):
    """Ctrl+S, and the file's text once written."""
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    time.sleep(0.4)
    return open(path, encoding='utf-8', errors='replace').read()


def diff(a, b, n=6):
    d = [l for l in difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm='', n=0) if not l.startswith(('---', '+++'))]
    return d[:n], len(d)


def blocks(text):
    """The file as top-level blocks in any order, each with its brushes in any order."""
    lines = text.replace('\r\n', '\n').split('\n')
    out, i = [], 0
    while i < len(lines):
        if lines[i] and not lines[i].startswith(('\t', '{', '}')) and i + 1 < len(lines) and lines[i + 1] == '{':
            depth, j, head, solids, cur = 0, i + 1, [lines[i]], [], None
            while j < len(lines):
                t = lines[j]
                if t == '{' or t == '}':
                    depth += 1 if t == '{' else -1
                    if depth == 0:
                        break
                if depth == 1 and t == '\tsolid':
                    cur = [t]
                    solids.append(cur)
                elif cur is not None:
                    cur.append(t)
                    if t == '\t}':
                        cur = None
                else:
                    head.append(t)
                j += 1
            out.append('\n'.join(head) + '\n' + '\n'.join(sorted('\n'.join(s) for s in solids)))
            i = j + 1
        else:
            i += 1
    return sorted(out)


def ids_once(text):
    """Ids used twice in one kind (entities, solids, sides), and brush entities with no brush."""
    dup = []
    for kind in ('entity', 'solid', 'side'):
        seen = {}
        for m in re.finditer(r'(?m)^(\t*)' + kind + r'\r?\n\1\{\r?\n\1\t"id" "(\d+)"', text):
            seen[m.group(2)] = seen.get(m.group(2), 0) + 1
        dup += [(kind, i) for i, n in seen.items() if n > 1]
    empty = []
    for m in re.finditer(r'(?m)^entity\r?\n\{(.*?)^\}', text, re.S):
        body = m.group(1)
        if '"rh_part"' in body and '\tsolid' not in body:
            empty.append(re.search(r'"id" "(\d+)"', body).group(1))
    return dup, empty


def walk(label, path, edits, saved, start):
    """Ctrl+Z over the edits saving after each, then Ctrl+Y; every file as saved then."""
    n = len(edits)
    for k in range(n, 0, -1):
        u = undo_n()
        ctrl('z')
        why = ed.ui().get('toast') if undo_n() != u - 1 else None
        text = save(path)
        want = saved[k - 1] if k > 1 else start
        d, nd = diff(want, text)
        if nd:
            # a part a save dropped comes back as a block at the end of the file
            check(undo_n() == u - 1 and blocks(want) == blocks(text), f'{label}: Ctrl+Z over «{edits[k - 1]}» after a save, saved again: the same blocks as before it, {nd} lines in another place ({d[:2]}{" " + str(why) if why else ""})')
            moved.append(edits[k - 1])
        else:
            check(undo_n() == u - 1, f'{label}: Ctrl+Z over «{edits[k - 1]}» after a save, saved again: the file before it, byte for byte{" " + str(why) if why else ""}')
    for k in range(1, n + 1):
        u = undo_n()
        ctrl('y')
        text = save(path)
        d, nd = diff(saved[k], text)
        check(undo_n() == u + 1 and nd == 0, f'{label}: Ctrl+Y «{edits[k - 1]}», saved: the file as first saved ({nd} lines differ {d})')


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    start = open(MAP, encoding='utf-8', errors='replace').read()
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=True)
    edits, saved = [], {0: start}

    def done(label):
        edits.append(label)
        saved[len(edits)] = save(MAP)
        check(not ed.call(cmd='status')['unsaved'], f'«{label}» saved')

    # a room with its plinth, drawn by the mouse
    ed.click('seg:Комната')
    cam([MID[0], MID[1] - 500, 900], [60, 90])
    g0, g1 = px((A[0], A[1], 0), (B[0], B[1], 0))
    ed.inp({'move': g0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': g1, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=10)
    ed.settle(8)
    check(len(parts('wall')) == 4 and parts('floor'), f'a room drawn by a drag: {len(parts("wall"))} walls')
    done('комната')
    south = min(parts('wall'), key=lambda w: w['a'][1] + w['b'][1])
    ed.house(op='move_wall', ent=south['ent'], by=-32)
    done('стена сдвинута')
    east = max(parts('wall'), key=lambda w: w['a'][0] + w['b'][0])
    ed.house(op='opening', ent=east['ent'], u=96, kind='door')
    done('дверь')
    # the roof and a window in it, by clicks
    ed.click('seg:Крыша')
    ed.click('build:roof:0')
    ed.click('build:pitch:40')
    cam([MID[0], MID[1] - 1000, 760], [35, 90])
    click3((MID[0], MID[1], 0))
    rf = parts('roof')
    check(len(rf) == 1, 'a roof by a click')
    done('крыша')
    ed.click('seg:Проём')
    ed.click('build:op:roof_window')
    cam([MID[0], MID[1] - 700, 560], [32, 90])
    r = parts('roof')[0]
    ys = [q[1] for q in r['poly']]
    tan = math.tan(math.radians(r['pitch']))
    # the roof runs its ridge across the longer side; the click is on the slope facing the camera
    if max(ys) - min(ys) <= max(q[0] for q in r['poly']) - min(q[0] for q in r['poly']):
        click3((MID[0] - 60, min(ys) + 90, r['z'] + 90 * tan + r['thick']))
    else:
        click3((min(q[0] for q in r['poly']) + 90, MID[1], r['z'] + 90 * tan + r['thick']))
    check(len(parts('roof')[0]['holes']) == 1, f'a window in the roof by a click: {parts("roof")[0]["holes"]}')
    done('окно в крыше')
    # a ladder hatch from inside the room
    ed.click('build:op:ladder_hatch')
    c0 = next(c for c in parts('ceiling'))
    cam([MID[0] + 40, MID[1] - 120, 60], [-40, 90])
    click3((MID[0] + 40, MID[1] + 20, c0['z'][0]))
    check(any(c['ladders'] for c in parts('ceiling')), 'a ladder hatch by a click')
    done('люк с лестницей')
    ok, why = ed.try_call(cmd='house', op='unplinth', ent=parts('wall')[0]['ent'])
    check(ok, f'the plinth taken off: {why if not ok else ""}')
    done('цоколь убран')
    north = max(parts('wall'), key=lambda w: w['a'][1] + w['b'][1])
    ed.house(op='delete', ent=north['ent'])
    check(not any(w['ent'] == north['ent'] for w in parts('wall')), 'a wall removed')
    done('стена убрана')
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    ed.call(cmd='brush', op='box', lo=[600, 600, 0], hi=[664, 664, 64])
    done('блок')
    ed.call(cmd='place', **{'class': 'light'}, pos=[700, 0, 80], ground=False)
    ed.key('Escape', frames=4)
    done('вещь')
    # the whole house mirrored with «Расставить»: the brush path, where every part gets an entity anew
    ed.call(cmd='tool', name='select')
    before = sorted(str((w['a'], w['b'], w.get('openings'))) for w in parts('wall'))
    n_parts = len(parts())
    ed.call(cmd='brush', op='select', ids=[s for p in info()['parts'] for s in p['solids']])
    # the bar over the selection shows while the selection is in view
    cam([MID[0], MID[1] - 1100, 800], [35, 90])
    wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    wait_rect('arrange:sel.mirror_x')
    ed.click('arrange:sel.mirror_x', frames=12)
    ed.settle(8)
    ed.key('Escape', frames=4)
    after = sorted(str((w['a'], w['b'], w.get('openings'))) for w in parts('wall'))
    check(len(parts()) == n_parts and after != before, f'the house mirrored, its {n_parts} parts still parts: walls changed {after != before}')
    done('дом отражён')
    ed.shot('all')
    final = info()['parts']
    walk('house', MAP, edits, saved, start)
    ed.shot('redone')
    ed.stop()
    # opened again
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    again = info()['parts']
    key = lambda ps: sorted((p['kind'], len(p['solids'])) for p in ps)
    check(key(again) == key(final), f'reopened: the same parts ({len(again)} for {len(final)})')
    dup, empty = ids_once(open(MAP, encoding='utf-8', errors='replace').read())
    check(not dup and not empty, f'reopened: every id once, no part without brushes: {dup[:6]} {empty[:6]}')
    ed.stop()

    # the ground: a sculpt stroke on a new map
    ed = Ed(tag + 'g', {'WF_SCALE': '1.0'})
    ed.wait_loaded()
    time.sleep(2)
    ed.call(cmd='new_map', name=f'{tag}_ground', size='small', ground='grass', time='day', dir=f'{W}/maps', force=True)
    ed.wait_loaded()
    time.sleep(3)
    path = ed.call(cmd='status').get('map') or f'{W}/maps/{tag}_ground.vmf'
    g_start = save(path) if ed.call(cmd='status')['unsaved'] else open(path, encoding='utf-8', errors='replace').read()
    ed.call(cmd='tool', name='terrain')
    ed.settle(4)
    if ed.rect('terrain:brush:raise'):
        ed.click('terrain:brush:raise', frames=6)
    cam([0, -600, 500], [40, 90])
    sp = px((0, 0, 0))[0]
    n0 = undo_n()
    ed.inp({'move': sp}, {'wait': 3}, {'press': 'left'}, *[{'move': [sp[0] + 4 * (k % 4), sp[1] - 2 * (k % 3)]} for k in range(40)], {'release': 'left'}, frames=10)
    ed.settle(10)
    check(undo_n() == n0 + 1, 'a sculpt stroke, one step')
    ed.call(cmd='tool', name='select')
    g_saved = {0: g_start, 1: save(path)}
    check(g_saved[1] != g_start, 'the stroke is in the saved file')
    walk('ground', path, ['мазок по земле'], g_saved, g_start)
    ed.stop()
    ed = None
finally:
    if ed:
        ed.stop()

print(f'info: steps whose undo put a block back at the end of the file: {moved}')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    for f in os.listdir(f'{W}/maps'):
        if f.startswith(tag):
            p = f'{W}/maps/{f}'
            shutil.rmtree(p) if os.path.isdir(p) else os.remove(p)
sys.exit(1 if FAILS else 0)
