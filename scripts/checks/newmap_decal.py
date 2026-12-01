"""«Наклейка» through real input on a new map:
- a click on a wall picks it, the bar over it has «Наклейка…», which switches to the tool; the card lists the game's
  decal pictures with previews, the search narrows them, a click on one chooses it;
- a drag on the wall's face lays the picture there in one undo step, sized by the drag, bound to that face;
- the knob above the chosen picture turns it (15° steps), one undo step; the card's width field resizes it;
- an opening cut through the wall under it: the picture is bound to the pieces round the hole in the same undo
  step; Ctrl+Z gives back the whole wall and the old face, Ctrl+Y the pieces again;
- the wall pushed forward: the picture goes with its face; a copy of the wall elsewhere leaves it alone;
- the wall deleted: its picture goes with it, Ctrl+Z brings both back; deleted while the picture is hidden, the
  picture stays: «Проблемы» lists it (lost_decal), the card says so; a new wall a little behind and
  «Прикрепить заново» on the card lay it on the new face;
- a drag on the ground (terrain) lays a picture bound to the terrain face; a sculpt stroke under it lays it on the new
  ground in the stroke's step, a cut in the wall after that still binds the wall picture, Ctrl+Z undoes both in turn;
- save → close → reopen keeps both; the draft build has both overlays in the BSP with their materials and faces.
Usage: newmap_decal.py [scale]. Exits nonzero on any failure."""
import os, re, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmd{int(scale * 10)}'
for d in (MAPS, W + '/lad', W + '/out'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()

WALL = ([0, 0, 0], [256, 16, 192])
LIKE = ['decals/lambdaspray_1a', 'decals/decal_signroute004a', 'decals/rollermine_crater', 'decals/scorchfade']


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def cam(e, pos, ang):
    e.call(cmd='camera', pos=pos, ang=ang)
    e.settle(8)


def drag(e, a, b, frames=14):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=10)
    e.settle(6)


def keys(e, *ks):
    steps = [{'key_down': k} for k in ks[:-1]] + [{'key': ks[-1]}] + [{'key_up': k} for k in reversed(ks[:-1])]
    e.inp(*steps, frames=8)
    e.settle(6)


def undo_n(e):
    return e.call(cmd='status')['undo']


def info(e, id):
    got = e.call(cmd='decal', op='info', overlay=id)['overlays']
    return got[0] if got else {}


def tool(e):
    return e.ui().get('decal') or {}


def save(e):
    keys(e, 'Control', 's')
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def close_map(e):
    e.click('menu:Файл', frames=6)
    e.click('file:file.close', frames=10)
    t0 = time.time()
    while not e.app().get('start_screen') and time.time() - t0 < 30:
        e.settle(3)


def build(e):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(0.5)
    e.settle(6)
    return job


def side_map(vmf):
    """{side id: (solid id, has dispinfo)} of a VMF text."""
    out = {}
    solids = [(m.start(), int(m.group(1))) for m in re.finditer(r'\bsolid\s*\{\s*"id" "(\d+)"', vmf)]
    sides = list(re.finditer(r'\bside\s*\{\s*"id" "(\d+)"', vmf))
    for k, m in enumerate(sides):
        end = sides[k + 1].start() if k + 1 < len(sides) else len(vmf)
        nxt = next((p for p, _ in solids if p > m.start()), len(vmf))
        owner = max((s for s in solids if s[0] < m.start()), default=(0, 0))[1]
        out[int(m.group(1))] = (owner, 'dispinfo' in vmf[m.start():min(end, nxt)])
    return out


def overlays_in_bsp(path):
    b = open(path, 'rb').read()
    lump = lambda i: struct.unpack_from('<ii', b, 8 + i * 16)
    o, n = lump(45)
    tio, _ = lump(6)
    tdo, _ = lump(2)
    sto, _ = lump(44)
    sdo, _ = lump(43)
    out = []
    for k in range(n // 352):
        base = o + k * 352
        _id, ti, fc = struct.unpack_from('<ihH', b, base)
        td = struct.unpack_from('<i', b, tio + ti * 72 + 68)[0]
        sid = struct.unpack_from('<i', b, tdo + td * 32 + 12)[0]
        so = struct.unpack_from('<i', b, sto + sid * 4)[0]
        name = b[sdo + so:b.index(b'\0', sdo + so)].decode('ascii', 'replace')
        out.append((name.lower(), fc & 0x3FFF))
    return out


e = Ed(tag, scale=scale)
try:
    e.settle(10)
    e.call(cmd='new_map', name='наклейки', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    path = e.app()['map']
    no_tour(e)
    wall = e.call(cmd='brush', op='box', lo=WALL[0], hi=WALL[1], material='BRICK/BRICKWALL001A').get('created')
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    cam(e, [128.37, -430.41, 136.73], [6.3, 90.2])

    # the wall picked by a click, «Наклейка…» on the bar over it
    e.inp({'move': px(e, (40, -0.5, 150))[0]}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(4)
    check(e.rect('bar:decal') is not None, 'the bar over a picked block has «Наклейка…»')
    e.click('bar:decal', frames=10)
    t0 = time.time()
    while not tool(e).get('shown') and time.time() - t0 < 10:
        e.settle(3)
    t = tool(e)
    check(t.get('shown', 0) > 50, f'the tool is on and the card lists the game\'s pictures: {t.get("shown")}')
    found = e.call(cmd='decal', op='materials')
    mat = next((m for m in LIKE if m in found['found'] or e.call(cmd='decal', op='materials', query=m)['found'][:1] == [m]), None)
    mat = mat or found['found'][0]
    print('picture', mat, 'of', found['total'])
    e.click('decal:search', frames=4)
    e.inp({'text': mat.split('/')[-1]}, frames=6)
    e.settle(8)
    check(e.rect(f'decal:mat:{mat}') is not None, f'the search shows it: {mat}')
    print(e.shot('picker'))
    e.click(f'decal:mat:{mat}', frames=6)
    check(tool(e).get('material') == mat, f'a click on the preview chooses it: {tool(e).get("material")}')

    # laid by a drag on the wall's face
    n0 = undo_n(e)
    a, b = px(e, (128, -0.5, 96), (168, -0.5, 100))
    drag(e, a, b)
    sel = e.call(cmd='status').get('selected') or []
    lst = e.call(cmd='decal', op='info')['overlays']
    check(len(lst) == 1 and undo_n(e) == n0 + 1, f'one picture laid, one undo step: {len(lst)} undo {n0}->{undo_n(e)}')
    d = lst[0] if lst else {}
    did = d.get('id')
    print('laid', d)
    check(d.get('normal') == [0, -1, 0] and abs(d['origin'][1]) < 0.01 and abs(d['origin'][0] - 128) < 3 and abs(d['origin'][2] - 96) < 3, f'on the wall\'s front face where pressed: {d.get("origin")} {d.get("normal")}')
    check(abs(max(d.get('half', [0, 0])) - 40) <= 1, f'sized by the drag (40 units out): {d.get("half")}')
    check(len(d.get('sides', [])) == 1 and not d.get('lost'), f'bound to one face: {d.get("sides")}')
    first_side = (d.get('sides') or [None])[0]
    e.settle(6)
    print(e.shot('laid'))

    # the knob turns it
    n0 = undo_n(e)
    h = d['half']
    o = d['origin']
    gap = max(6, 0.3 * max(h))
    knob = (o[0], -0.5, o[2] + h[1] + gap)
    to = (o[0] + 60, -0.5, o[2] + 60)
    ka, kb = px(e, knob, to)
    drag(e, ka, kb, frames=12)
    d = info(e, did)
    check(abs(d.get('angle', 0) + 45) < 0.5 and undo_n(e) == n0 + 1, f'the knob turns it to -45° in one undo step: {d.get("angle")} undo {n0}->{undo_n(e)}')
    print(e.shot('turned'))

    # the width on the card
    e.click('decal:width', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '2'}, {'key': 'Enter'}, frames=8)
    e.settle(6)
    d = info(e, did)
    check(abs(2 * d['half'][0] - 2 * 52.4934) < 1.5, f'width 2 m on the card: {d.get("half")}')

    # an opening under it: bound to the pieces in the same step; undo and redo
    n0 = undo_n(e)
    walls = e.call(cmd='brush', op='cut_add', brush=wall, normal=[0, -1, 0], lo=[108, 0, 70], hi=[148, 0, 130], shape='rect').get('pieces') or []
    e.call(cmd='brush', op='clear')
    e.settle(6)
    print('wall pieces', walls)
    d = info(e, did)
    cut_sides = d.get('sides', [])
    check(undo_n(e) == n0 + 1 and len(cut_sides) >= 2 and first_side not in cut_sides and not d.get('lost'), f'after the opening: bound to the pieces round it, same step: {cut_sides} undo {n0}->{undo_n(e)}')
    print(e.shot('cut'))
    keys(e, 'Control', 'z')
    d = info(e, did)
    check(d.get('sides') == [first_side] and not d.get('lost'), f'Ctrl+Z: the whole wall and its face again: {d.get("sides")}')
    keys(e, 'Control', 'y')
    d = info(e, did)
    check(d.get('sides') == cut_sides, f'Ctrl+Y: the pieces again: {d.get("sides")}')

    # pushed forward with its wall
    e.call(cmd='brush', op='select', ids=walls)
    e.call(cmd='brush', op='move', delta=[0, -8, 0])
    e.settle(6)
    d = info(e, did)
    check(abs(d['origin'][1] + 8) < 0.01 and not d.get('lost') and len(d.get('sides', [])) >= 2, f'the wall pushed 8 forward: the picture went with it: {d.get("origin")} {d.get("sides")}')
    before = d.get('sides')
    e.call(cmd='brush', op='duplicate', delta=[600, 0, 0])
    e.settle(6)
    d = info(e, did)
    check(d.get('sides') == before, f'a copy of the wall elsewhere leaves it alone: {d.get("sides")}')
    keys(e, 'Control', 'z')

    # deleted: «Проблемы» and the card say so; a new wall behind and «Прикрепить заново»
    # a picture whose faces all go goes with them; Ctrl+Z brings both back
    e.call(cmd='brush', op='select', ids=walls)
    e.call(cmd='brush', op='delete')
    e.settle(6)
    check(not info(e, did), 'the wall deleted: its picture went with it')
    keys(e, 'Control', 'z')
    e.settle(6)
    check(info(e, did).get('material') == 'decals/lambdaspray_1a' and not info(e, did).get('lost'), 'Ctrl+Z: the wall and its picture are back')
    # a hidden picture is left alone by the delete: shown again, it has lost its wall
    e.call(cmd='hide', ids=[did])
    e.call(cmd='brush', op='select', ids=walls)
    e.call(cmd='brush', op='delete')
    e.call(cmd='show', ids=[did])
    e.settle(6)
    check(info(e, did).get('material') == 'decals/lambdaspray_1a', 'the wall deleted while its picture was hidden: the picture stays')
    pr = e.call(cmd='problems')
    lostp = [p for p in pr['items'] if p['kind'] == 'lost_decal' and p['id'] == did]
    check(len(lostp) == 1 and lostp[0].get('fix') == 'прикрепить заново', f'«Проблемы» lists it with «прикрепить заново»: {lostp}')
    e.call(cmd='select', ids=[did])
    e.settle(6)
    check(info(e, did).get('lost') and e.rect('decal:reattach') is not None, 'the card says it lost its wall and offers «Прикрепить заново»')
    print(e.shot('lost'))
    wall2 = e.call(cmd='brush', op='box', lo=[0, 4, 0], hi=[256, 20, 192], material='BRICK/BRICKWALL001A').get('created')
    e.call(cmd='brush', op='clear')
    e.call(cmd='select', ids=[did])
    e.settle(6)
    check(info(e, did).get('lost'), 'a new wall 4 units behind: still lost until asked')
    n0 = undo_n(e)
    e.click('decal:reattach', frames=10)
    e.settle(6)
    d = info(e, did)
    check(not d.get('lost') and abs(d['origin'][1] - 4) < 0.01 and abs(d.get('angle', 0) + 45) < 0.5 and undo_n(e) == n0 + 1, f'«Прикрепить заново»: on the new face, turn kept, one step: {d.get("origin")} {d.get("angle")} {d.get("sides")}')
    pr = e.call(cmd='problems')
    check(not [p for p in pr['items'] if p['kind'] == 'lost_decal'], 'and «Проблемы» no longer lists it')
    print(e.shot('reattached'))

    # on the ground
    cam(e, [500, -900, 420], [32, 90])
    g0 = e.call(cmd='decal', op='info')['overlays']
    a, b = px(e, (500, -420, 0), (548, -420, 0))
    drag(e, a, b)
    g = [x for x in e.call(cmd='decal', op='info')['overlays'] if x['id'] != did]
    check(len(g) == 1 and len(g0) == 1 and g[0]['normal'][2] > 0.99 and not g[0]['lost'], f'a drag on the ground lays one there: {g}')
    gid = g[0]['id'] if g else None
    print(e.shot('ground'))

    # a sculpt stroke under the ground picture: it is laid on the new ground once the stroke ends, in the
    # stroke's step; a cut of the wall after it still binds the wall picture; Ctrl+Z takes both back in turn
    g_before = info(e, gid)
    go = g_before['origin']
    e.call(cmd='tool', name='terrain')
    e.settle(4)
    r = e.rect('terrain:brush:raise')
    if r:
        e.click('terrain:brush:raise', frames=6)
    n0 = undo_n(e)
    sp = px(e, (go[0], go[1], go[2]))[0]
    e.inp({'move': sp}, {'wait': 3}, {'press': 'left'}, *[{'move': [sp[0] + 4 * (k % 4), sp[1] - 2 * (k % 3)]} for k in range(40)], {'release': 'left'}, frames=10)
    e.settle(10)
    g1 = info(e, gid)
    top = e.call(cmd='raycast', **{'from': [g1['origin'][0], g1['origin'][1], 6000]}, dir=[0, 0, -1], ground=True)
    gz = top['point'][2] if top.get('hit') else None
    check(undo_n(e) == n0 + 1 and gz is not None and gz - go[2] > 0.5 and abs(g1['origin'][2] - gz) < 1.0 and g1.get('sides') and not g1.get('lost'),
          f'after the stroke the ground picture lies on the raised ground, one step: {go} -> {g1.get("origin")} ground {gz} sides {g1.get("sides")} undo {n0}->{undo_n(e)}')
    e.call(cmd='tool', name='select')
    e.settle(4)
    wall_before = info(e, did)
    pieces = e.call(cmd='brush', op='cut_add', brush=wall2,
                    normal=[0, -1, 0], lo=[wall_before['origin'][0] - 6, 4, wall_before['origin'][2] - 6], hi=[wall_before['origin'][0] + 6, 4, wall_before['origin'][2] + 6], shape='rect').get('pieces') or []
    e.call(cmd='brush', op='clear')
    e.settle(6)
    w1 = info(e, did)
    check(len(pieces) >= 2 and len(w1.get('sides', [])) >= 2 and not w1.get('lost'), f'a cut in the wall after the stroke: the wall picture is bound to the pieces: {pieces} {w1.get("sides")}')
    keys(e, 'Control', 'z')
    w2 = info(e, did)
    check(w2.get('sides') == wall_before.get('sides') and not w2.get('lost'), f'Ctrl+Z: the wall picture back on its whole face: {w2.get("sides")} vs {wall_before.get("sides")}')
    keys(e, 'Control', 'z')
    g2 = info(e, gid)
    check(abs(g2['origin'][2] - go[2]) < 0.01 and g2.get('sides') == g_before.get('sides') and not g2.get('lost'), f'Ctrl+Z again: the ground and its picture as before the stroke: {g2.get("origin")} {g2.get("sides")}')

    save(e)
    vmf = open(path, encoding='utf-8', errors='replace').read()
    sm = side_map(vmf)
    gd = info(e, gid)
    check(gd.get('sides') and all(sm.get(s, (0, False))[1] for s in gd['sides']), f'the ground picture is bound to terrain faces: {[(s, sm.get(s)) for s in gd.get("sides", [])]}')
    wd = info(e, did)
    check(wd.get('sides') and all(s in sm and not sm[s][1] for s in wd['sides']), f'the wall picture\'s faces are in the saved file: {wd.get("sides")}')
    check(vmf.count('"classname" "info_overlay"') == 2, 'two info_overlay in the saved file')

    close_map(e)
    e.click('recent:0', frames=6)
    e.wait_loaded()
    no_tour(e)
    back = {x['id']: x for x in e.call(cmd='decal', op='info')['overlays']}
    check(back.get(did, {}).get('sides') == wd.get('sides') and abs(back.get(did, {}).get('angle', 0) + 45) < 0.5 and back.get(gid, {}).get('sides') == gd.get('sides'), f'reopened: both as saved: {back}')
    cam(e, [128.37, -430.41, 136.73], [6.3, 90.2])
    print(e.shot('reopened'))

    job = build(e)
    check(job and job['exit'] == 0, f'the draft builds: {job and job.get("exit")} {job and job.get("error")}')
    out_bsp = ((job or {}).get('finished') or {}).get('out') or ''
    e.click('job:close', frames=6)
    ov = overlays_in_bsp(out_bsp) if out_bsp else []
    print('bsp overlays', ov)
    check(len(ov) == 2 and all(n == mat for n, _ in ov) and all(fc >= 1 for _, fc in ov), f'the BSP has both overlays with the picture and faces under them: {ov}')
finally:
    e.stop()
finish()
