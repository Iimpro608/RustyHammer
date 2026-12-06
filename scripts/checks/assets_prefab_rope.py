"""A prefab with a rope inside at scale 1.0: a door and a button with a rope from one to the other are saved
as a prefab from the card; put down twice from «Мои заготовки» by clicks, each copy's rope is a chain of
its own (its own names, NextKey to its own node) with its ends tied to that copy's door and button, near them;
the original rope still ties the original pair. Saved, opened again, everything reads back the same; a draft
build goes through with three ropes in the BSP. Usage: assets_prefab_rope.py [scale]"""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'prefrope_{str(scale).replace(".", "")}'
NAME = 'rhprefrope'
install_copy()
PREF = W + '/lad/RustyHammer/prefabs'
shutil.rmtree(PREF, ignore_errors=True)
DOORM = 'CONCRETE/CONCRETEFLOOR001A'


def brush_ent(eid, cls, keys, solid, conn=''):
    k = ''.join(f'\t"{a}" "{b}"\n' for a, b in keys)
    c = f'\tconnections\n\t{{\n{conn}\t}}\n' if conn else ''
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n{k}{c}{solid}}}\n'


def point(eid, cls, keys):
    k = ''.join(f'\t"{a}" "{b}"\n' for a, b in keys)
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n{k}}}\n'


EXTRA = (brush_ent(400, 'func_door', [('targetname', 'door_a'), ('speed', '100'), ('movedir', '0 0 0'), ('wait', '4'), ('spawnflags', '0')], box(200, 200, 0, 264, 216, 64, DOORM, 40))
         + brush_ent(401, 'func_button', [('targetname', 'btn_a'), ('speed', '5'), ('wait', '3'), ('spawnflags', '256')], box(300, 200, 0, 332, 232, 32, WALL, 41),
                     '\t\t"OnPressed" "door_a,Open,,0,-1"\n')
         + point(402, 'move_rope', [('targetname', 'rope_a'), ('NextKey', 'rope_b'), ('origin', '232 208 64'), ('Slack', '25'), ('Width', '2'), ('Subdiv', '2'),
                                    ('RopeMaterial', 'cable/cable.vmt'), ('parentname', 'door_a'), ('rh_rope_on', '400 0 0 32'), ('rh_rope', 'rope')])
         + point(403, 'keyframe_rope', [('targetname', 'rope_b'), ('origin', '316 216 32'), ('Slack', '25'), ('Width', '2'), ('Subdiv', '2'),
                                        ('RopeMaterial', 'cable/cable.vmt'), ('parentname', 'btn_a'), ('rh_rope_on', '401 0 0 16'), ('rh_rope', 'rope')]))


def origin(e):
    return [float(v) for v in e['keys'].get('origin', '0 0 0').split()]


def near(p, bb, pad=48):
    return bb is not None and all(bb[0][k] - pad <= p[k] <= bb[1][k] + pad for k in range(3))


def ropes_tied(E, what):
    """Every rope's two ends tied to one door and one button of the same copy; returns the pairs."""
    by_id = {e['keys'].get('id'): e for e in E}
    by_name = {e['keys'].get('targetname', '').lower(): e for e in E if e['keys'].get('targetname')}
    starts = of(E, 'move_rope')
    pairs = []
    for s in starts:
        nk = s['keys'].get('NextKey', '').lower()
        k = by_name.get(nk)
        check(k is not None and k['class'] == 'keyframe_rope', f'{what}: rope {s["keys"].get("targetname")} goes on to its own node ({nk})')
        if not k:
            continue
        ends = []
        for n in (s, k):
            on = n['keys'].get('rh_rope_on', '').split()
            t = by_id.get(on[0]) if on else None
            par = by_name.get(n['keys'].get('parentname', '').lower())
            check(t is not None and par is t, f'{what}: the end {n["keys"].get("targetname")} is tied to one thing by id and by parent ({on[:1]} {n["keys"].get("parentname")})')
            if t:
                check(near(origin(n), t['box']), f'{what}: the end {n["keys"].get("targetname")} sits at its {t["class"]} ({origin(n)} {t["box"]})')
            ends.append(t)
        if len(ends) == 2 and all(ends):
            check([e['class'] for e in ends] == ['func_door', 'func_button'], f'{what}: the rope runs from a door to a button: {[e["class"] for e in ends]}')
            pairs.append((ends[0]['keys'].get('id'), ends[1]['keys'].get('id'), s['keys'].get('targetname')))
    return pairs


vmf = make_map(NAME, EXTRA, roof=True)
ed = Ed(tag, args=[vmf], scale=scale)
slug = None
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 240], ang=[89.9, 90])
    ed.settle(8)
    screen = floor_map(ed)
    # the door and the button chosen; the rope between them goes with them
    ed.call(cmd='brush', op='select', ids=[40, 41])
    ed.settle(6)
    info = ed.call(cmd='brush', op='info')
    check(sorted(info.get('ids', [])) == [40, 41], f'the door and the button chosen: {info.get("ids")}')
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.click('brush:prefab', frames=6)
    ed.wait_rect('prefab:name')
    ed.click('prefab:name', frames=3)
    ed.inp({'text': 'Дверь с верёвкой'}, frames=3)
    ed.click('prefab:save', frames=10)
    lst = ed.call(cmd='prefab', op='list')
    check(len(lst) == 1, f'the prefab is listed: {lst}')
    if lst:
        slug = lst[0]['slug']
        P = ents_of(open(f'{PREF}/{slug}.vmf', encoding='utf-8').read())
        check(len(of(P, 'move_rope')) == 1 and len(of(P, 'keyframe_rope')) == 1, f'the rope is in the prefab: {[e["class"] for e in P]}')

    # put down twice by clicks
    # the camera hangs under the roof, so the view shows only about x 60..375, y 140..375 of the floor, and its
    # right part is under the side panel: both spots on the left, clear of the pair and the light
    v = ed.view()
    for n, (x, y) in enumerate(((110, 350), (110, 270))):
        sx, sy = screen(x, y)
        check(v[0] + 20 < sx < v[2] - 20 and v[1] + 20 < sy < v[3] - 20, f'the spot of copy {n + 1} is in the view: {[sx, sy]} {v}')
        ed.key('Escape', frames=3)
        rep = hold_and_put(ed, screen, slug, x, y, 0)
        ed.settle(6)
        check(rep.get('held') == slug and rep.get('ghost') is not None, f'copy {n + 1} is in hand over the floor: {rep}')
    ed.shot('1_two_copies')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    text = open(vmf, encoding='utf-8', newline='').read()
    E = ents_of(text)
    check(len(of(E, 'func_door')) == 3 and len(of(E, 'func_button')) == 3, f'two more doors and buttons: {len(of(E, "func_door"))} {len(of(E, "func_button"))}')
    check(len(of(E, 'move_rope')) == 3 and len(of(E, 'keyframe_rope')) == 3, f'two more ropes: {len(of(E, "move_rope"))} {len(of(E, "keyframe_rope"))}')
    pairs = ropes_tied(E, 'saved')
    check(len(pairs) == 3 and len({p[0] for p in pairs}) == 3 and len({p[1] for p in pairs}) == 3, f'each rope ties a door and a button of its own: {pairs}')
    check(('400', '401', 'rope_a') in pairs, f'the original rope still ties the original pair: {pairs}')
    names = [e['keys'].get('targetname') for e in of(E, 'move_rope') + of(E, 'keyframe_rope')]
    check(len(set(n.lower() for n in names)) == 6, f'every rope node has a name of its own: {names}')
    # each copy's button still opens its own door
    by_id = {e['keys'].get('id'): e for e in E}
    for d, b, _ in pairs:
        dn = by_id[d]['keys'].get('targetname', '').lower()
        tg = [v.split(',')[0].lower() for k, v in by_id[b]['conn'] if k == 'OnPressed']
        check(tg == [dn], f'the button {b} opens its own door {dn}: {tg}')
    ed.stop()

    # opened again: the same
    ed = Ed(tag + 'r', args=[vmf], scale=scale)
    ed.wait_loaded()
    n = len(ed.call(cmd='list', **{'class': 'move_rope'})['entities'])
    check(n == 3, f'after reopening: three ropes ({n})')
    ed.ctrl('s', frames=10)
    check(open(vmf, encoding='utf-8', newline='').read() == text, 'saved again unchanged, byte for byte')

    # draft build
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'draft build finished: exit {s.get("exit")} {s.get("error")}')
    bsp = W + f'/out/{NAME}/{NAME}.bsp'
    if os.path.isfile(bsp):
        ent_text = bsp_lump(open(bsp, 'rb').read(), 0).decode('utf-8', 'replace')
        check(ent_text.count('"classname" "move_rope"') == 3 and ent_text.count('"classname" "keyframe_rope"') == 3, 'BSP has the three ropes')
        check(ent_text.count('"classname" "func_door"') == 3, 'BSP has the three doors')
    else:
        check(False, 'no BSP')
finally:
    ed.stop()
finish()
if not FAILS:
    shutil.rmtree(f'{MAPS}/{NAME}', ignore_errors=True)
