"""A prefab of a built room is a room of its own each time it is put down: the room is chosen by a double click,
saved by «Сохранить как заготовку», put down twice from «Мои заготовки» by clicks; every copy's walls carry a
room group of their own; moving a wall of one copy moves that copy's walls only; removing a copy as a room
leaves the original and the other copy. Usage: assets_prefab_room.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'prefroom_{str(scale).replace(".", "")}'


def parts(ed):
    return ed.call(cmd='house', op='info')['parts']


def walls_by_group(ed):
    g = {}
    for p in parts(ed):
        if p['kind'] == 'wall':
            g.setdefault(p['group'], []).append(p)
    return g


def shape(ws):
    return sorted((tuple(w['a']), tuple(w['b']), w['top']) for w in ws)


install_copy()
PREF = W + '/lad/RustyHammer/prefabs'
shutil.rmtree(PREF, ignore_errors=True)
vmf = make_map('rhproom', roof=False)
ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(8)
    ed.click('group:build', frames=6) if not ed.rect('tool:Стена') else None
    ed.click('tool:Стена', frames=6)
    ed.call(cmd='house', op='settings', plinth=False)
    ed.call(cmd='house', op='room', a=[48, 48], b=[176, 176])
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=3)
    g0 = walls_by_group(ed)
    check(len(g0) == 1 and len(list(g0.values())[0]) == 4, f'one room of four walls: {[(k, len(v)) for k, v in g0.items()]}')
    orig_group, orig_walls = list(g0.items())[0]
    screen = floor_map(ed)
    room = parts(ed)
    print('parts', [(p['kind'], p.get('z') or p.get('top'), p['solids']) for p in room], flush=True)

    def px(p):
        return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]

    def pick(p, shift):
        ev = [{'move': px(p)}, {'wait': 4}] + ([{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}] if shift else [{'click': 'left'}])
        ed.inp(*ev, frames=8)
    # from above: the wall tops and the ceiling; then from inside the room: the floor
    first = True
    for p in room:
        if p['kind'] == 'wall':
            pick([(p['a'][0] + p['b'][0]) / 2, (p['a'][1] + p['b'][1]) / 2, p['top'] - 1], not first)
            first = False
    for p in room:
        if p['kind'] == 'wall':
            continue
        # from inside the room, facing the slab's inner side
        up = p['kind'] == 'ceiling'
        ed.call(cmd='camera', pos=[112, 112, 70], ang=[-89.9 if up else 89.9, 90])
        ed.settle(6)
        pick([100, 100, p['z'][0] if up else p['z'][1]], True)
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(6)
    sel = ed.call(cmd='brush', op='info').get('ids', [])
    all_solids = sorted(s for w in room for s in w['solids'])
    check(sorted(sel) == all_solids, f'a click and Shift+clicks take the whole room: {sorted(sel)} of {all_solids}')
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.click('brush:prefab', frames=6)
    ed.click('prefab:name', frames=3)
    ed.inp({'text': 'Комнатка'}, frames=3)
    ed.click('prefab:save', frames=10)
    lst = ed.call(cmd='prefab', op='list')
    check(len(lst) == 1, f'the room is a prefab: {lst}')
    slug = lst[0]['slug'] if lst else ''
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    hold_and_put(ed, screen, slug, 360, 112, 0)
    ed.key('Escape', frames=3)
    hold_and_put(ed, screen, slug, 112, 380, 0)
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    g = walls_by_group(ed)
    check(len(g) == 3 and all(len(v) == 4 for v in g.values()), f'three rooms of four walls, each its own group: {[(k, len(v)) for k, v in g.items()]}')
    check(shape(g.get(orig_group, [])) == shape(orig_walls), 'the original keeps its group and walls')
    copies = [k for k in g if k != orig_group]
    ed.shot('1_three_rooms')
    if len(copies) == 2:
        c1, c2 = copies
        before = {k: shape(v) for k, v in g.items()}
        east = max(g[c1], key=lambda w: w['a'][0] + w['b'][0])
        ed.call(cmd='house', op='move_wall', ent=east['ent'], by=32)
        g2 = walls_by_group(ed)
        check(shape(g2.get(c1, [])) != before[c1], 'the moved wall changed its own copy')
        check(shape(g2.get(c2, [])) == before[c2], 'the other copy is untouched')
        check(shape(g2.get(orig_group, [])) == before[orig_group], 'the original is untouched')
        ed.shot('2_wall_moved')
        some = g2[c2][0]['ent']
        ed.call(cmd='house', op='delete', ent=some, room=True)
        g3 = walls_by_group(ed)
        check(c2 not in g3, 'the removed copy is gone as a room')
        check(shape(g3.get(orig_group, [])) == before[orig_group] and len(g3.get(c1, [])) == 4, f'the original and the other copy stay: {[(k, len(v)) for k, v in g3.items()]}')
        ed.ctrl('s', frames=10)
        t0 = time.time()
        while ed.unsaved() and time.time() - t0 < 30:
            time.sleep(0.2)
finally:
    ed.stop()
finish()
if not FAILS:
    shutil.rmtree(f'{MAPS}/rhproom', ignore_errors=True)
