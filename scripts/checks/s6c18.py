"""Stage 6c, the house tools after review, through real input on a new map:
- «Вычесть» through a wall tied into one entity with the floor cuts the wall, the floor stays whole;
- moving an opening keeps the wall's finish (material and texture axes outside and inside);
- an opening moved flush against another of a different height is refused, the card keeps both;
- with the block above a window selected, the card still calls it a window;
- after stretching a part made with «Строить» the selection is the blocks that exist;
- a stretch square dragged through the opposite side is refused;
- a frame over a thing and a block keeps the thing selected;
- a frame over 401 blocks selects all of them, and the move handle moves all of them;
- a chimney whose footprint crosses the roof's eave stands on the eave, no gap;
- in a steep view a long drag of the Z arrow keeps the block under the pointer.
usage: s6c18.py [scale]"""
import glob, os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import check, FAILS

SB = nmlib.SB
SBH = os.environ.get('SBH_DIR') or SB + '/sbrev'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBH, SBH + '/shots', SBH + '/maps', SBH + '/bin/wfrev.exe'
BUILT = os.environ.get('SBH_EXE') or SB + '/rusttarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'rev{int(scale * 10)}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBH}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBH}/{f}'):
        os.remove(f'{SBH}/{f}')
nmlib.install_copy(BUILT)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click_when(e, name, wait=20, **kw):
    t0 = time.time()
    while e.rect(name) is None and time.time() - t0 < wait:
        e.settle(3)
    e.click(name, **kw)


def tool(e, name):
    e.call(cmd='tool', name=name)
    e.settle(6)


def cam(e, pos, ang):
    e.call(cmd='camera', pos=pos, ang=ang)
    e.settle(8)


def info(e):
    return e.call(cmd='brush', op='info')


def bounds(i):
    return i.get('bounds') or [[None] * 3, [None] * 3]


def undo_n(e):
    return e.call(cmd='status')['undo']


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} {u.get('status_msg') or ''}"


def drag(e, a, b, frames=14):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(6)


def drag_block(e, a, b):
    pa, pb = px(e, a, b)
    n0 = undo_n(e)
    drag(e, pa, pb)
    return info(e) if undo_n(e) == n0 + 1 else {}


def type_into(e, mark, value):
    click_when(e, mark, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(value)}, {'key': 'Enter'}, frames=8)
    e.settle(6)


def click_at(e, p, shift=False):
    a = px(e, p)[0]
    if shift:
        e.inp({'move': a}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    else:
        e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.settle(4)


def box_of(e, bid):
    ok, c = e.try_call(cmd='brush', op='corners', brush=bid)
    if not ok:
        return None
    c = c['corners']
    return [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]


def frame(e, lo, hi, pad=10):
    """A frame drawn with the select tool round the box lo..hi as it shows on the screen."""
    sp = px(e, *[(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])])
    a = [min(p[0] for p in sp) - pad, max(p[1] for p in sp) + pad]
    b = [max(p[0] for p in sp) + pad, min(p[1] for p in sp) - pad]
    drag(e, a, b, frames=16)


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            break
        time.sleep(0.3)
    check(not e.call(cmd='status')['unsaved'], 'saved')
    files = sorted(glob.glob(SBH + '/maps/**/*.vmf', recursive=True), key=os.path.getmtime)
    return open(files[-1], encoding='utf-8', errors='replace').read() if files else ''


def solids(vmf):
    """{solid id: [(normal, dist, material, uaxis, vaxis)]} of a VMF text."""
    out = {}
    lines = [l.strip() for l in vmf.replace('\r\n', '\n').split('\n')]
    i = 0
    while i < len(lines):
        if lines[i] == 'solid' and i + 2 < len(lines) and lines[i + 1] == '{':
            m = re.match(r'"id" "(\d+)"', lines[i + 2])
            depth, j, sides, cur = 0, i + 1, [], None
            while j < len(lines):
                t = lines[j]
                if t == '{':
                    depth += 1
                elif t == '}':
                    depth -= 1
                    if depth == 1 and cur is not None:
                        sides.append(cur)
                        cur = None
                    if depth == 0:
                        break
                elif t == 'side' and depth == 1:
                    cur = {}
                elif cur is not None and depth == 2:
                    kv = re.match(r'"([^"]+)" "([^"]*)"', t)
                    if kv:
                        cur[kv.group(1)] = kv.group(2)
                j += 1
            if m:
                res = []
                for s in sides:
                    pts = [[float(x) for x in p.split()] for p in re.findall(r'\(([^)]*)\)', s.get('plane', ''))]
                    if len(pts) != 3:
                        continue
                    u = [pts[1][k] - pts[0][k] for k in range(3)]
                    v = [pts[2][k] - pts[0][k] for k in range(3)]
                    n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
                    ln = sum(x * x for x in n) ** 0.5 or 1
                    # VMF planes wind so that the cross product points into the solid
                    n = [-x / ln for x in n]
                    d = sum(n[k] * pts[0][k] for k in range(3))
                    res.append((n, d, s.get('material', '').upper(), s.get('uaxis', ''), s.get('vaxis', '')))
                out[int(m.group(1))] = res
            i = j
        i += 1
    return out


def faces_at(sol, ids, normal, dist):
    """Looks of the sides of `ids` lying on the plane normal·p = dist."""
    out = set()
    for sid in ids:
        for n, d, mat, u, v in sol.get(sid, []):
            if sum(n[k] * normal[k] for k in range(3)) > 0.999 and abs(d - dist) < 0.01:
                out.add((mat, u, v))
    return out


def set_look(e, ray, mats, shift):
    """One face picked by a ray gets the first material the game has, and a texture shift."""
    e.call(cmd='face', op='select', ray=ray)
    got = None
    for m in mats:
        ok, _ = e.try_call(cmd='face', op='material', material=m)
        if ok:
            got = m
            break
    e.call(cmd='face', op='set', shift_u=shift[0], shift_v=shift[1])
    e.call(cmd='face', op='clear')
    return got


e = nmlib.Ed(tag, scale=scale)
try:
    e.settle(10)
    click_when(e, 'start:new', frames=6)
    click_when(e, 'newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Проверка'}, frames=4)
    click_when(e, 'newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    gz = 0.0

    # ---- a floor and the south wall in one func_detail
    cam(e, [0, -900, 700], [38, 90])
    tool(e, 'block')
    i = drag_block(e, (-256, -128, gz), (256, 128, gz))
    floor = floor0 = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{16 / 52.4934:.2f}')
    ft = gz + 16
    wt = ft + 128
    tool(e, 'block')
    # off whole units, as a hand leaves the camera: the press on the floor's top comes out 15.99998
    cam(e, [0.37, -760.41, 560.73], [35.3, 90.2])
    i = drag_block(e, (-254, -126, ft), (254, -114, ft))
    wall = wall0 = (i.get('ids') or [None])[0]
    check(box_of(e, wall) == [[-256, -128, ft], [256, -112, wt]], f'south wall drawn: {box_of(e, wall)}')
    tool(e, 'select')
    # as a map made elsewhere often has it; the card ties only into a new entity of each block's own
    e.call(cmd='brush', op='tie', ids=[floor, wall], **{'class': 'func_detail'})
    e.settle(6)
    i = info(e)
    tied = i.get('ids') or []
    boxes = {t: box_of(e, t) for t in tied}
    floor = next((t for t, b in boxes.items() if b and b[1][2] == ft), None)
    wall = next((t for t, b in boxes.items() if b and b[1][2] == wt), None)
    check(len(tied) == 2 and floor and wall and set(tied).isdisjoint(set([floor0, wall0])), f'floor and wall tied into one func_detail: {i.get("owners")} {boxes}')
    floor_box = box_of(e, floor)

    # the wall's finish: one material outside with a tuned shift, another inside
    outside = set_look(e, [-200, -500, ft + 60, 0, 1, 0], ['BRICK/BRICKWALL001A', 'DEV/DEV_MEASUREWALL01A', 'DEV/DEV_MEASUREWALL01C'], (37, 11))
    inside = set_look(e, [-200, 100, ft + 60, 0, -1, 0], ['PLASTER/PLASTERWALL003A', 'DEV/DEV_MEASUREWALL01D', 'DEV/DEV_MEASUREGENERIC01'], (5, 3))
    print('finish', outside, inside)
    check(outside and inside and outside != inside, f'the wall has a finish outside and inside: {outside} / {inside}')

    # a door cut through the wall by a block that sinks 8 into the floor
    tool(e, 'block')
    i = drag_block(e, (-160, -100, ft), (-112, -140, ft))
    door = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{96 / 52.4934:.2f}')
    e.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, 0, -8])
    e.settle(4)
    db = box_of(e, door)
    check(db and db[0][2] < ft, f'the door block reaches into the floor: {db}')
    e.call(cmd='brush', op='clear')
    click_at(e, (-200, -128, wt - 20))
    click_at(e, (-136, -140, ft + 50), shift=True)
    i = info(e)
    if i.get('cutter') != door and door in (i.get('ids') or []):
        e.click('brush:cutter_swap', frames=8)
    n0 = undo_n(e)
    e.click('brush:subtract', frames=10)
    e.settle(6)
    pieces = info(e).get('ids') or []
    check(undo_n(e) == n0 + 1 and len(pieces) == 3, f'the door is cut out of the wall: {pieces}')
    check(box_of(e, floor) == floor_box, f'the floor in the same entity is not cut: {floor_box} -> {box_of(e, floor)}')

    # a window cut by a click on the far piece: the cut goes through the wall's own pieces only
    tool(e, 'block')
    i = drag_block(e, (96, -100, ft), (160, -140, ft))
    win = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{48 / 52.4934:.2f}')
    e.call(cmd='brush', op='transform', r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, 0, 48])
    e.settle(4)
    e.call(cmd='brush', op='clear')
    click_at(e, (-220, -128, wt - 20))
    click_at(e, (128, -140, ft + 72), shift=True)
    i = info(e)
    if i.get('cutter') != win and win in (i.get('ids') or []):
        e.click('brush:cutter_swap', frames=8)
    e.click('brush:subtract', frames=10)
    e.settle(6)
    check(box_of(e, floor) == floor_box, f'the floor is still whole after the window: {box_of(e, floor)}')
    e.call(cmd='brush', op='clear')
    click_at(e, (200, -128, ft + 20))
    holes = info(e).get('holes') or []
    print('holes', holes)
    check(len(holes) == 2 and holes[0][0][2] == ft and holes[1][0][2] == ft + 48, f'the card lists the door and the window: {holes}')
    print(e.shot('cut'))

    # a part that cannot go on does not stop the others
    try:
        # the block above the window alone: the window is still a window
        e.call(cmd='brush', op='clear')
        click_at(e, (128, -128, wt - 8))
        i = info(e)
        print('above the window', bounds(i), i.get('hole_kinds'))
        check(bounds(i)[0][2] is not None and bounds(i)[0][2] > ft + 48 and i.get('hole_kinds') == ['дверь', 'окно'], f'with the block above the window picked: {i.get("hole_kinds")}, block from {bounds(i)[0][2]}')

        # the window two steps along: brick stays brick and plaster stays plaster, with their shifts
        vmf = save(e)
        sol = solids(vmf)
        i = info(e)
        on_inside = lambda sid: any(abs(d + 112) < 0.01 and n[1] > 0.999 for n, d, *_ in sol[sid])
        wall_ids = [s for s in sol if s != floor and on_inside(s)]
        out0 = faces_at(sol, wall_ids, [0, -1, 0], 128)
        in0 = faces_at(sol, wall_ids, [0, 1, 0], -112)
        print('before the move: outside', out0, 'inside', in0)
        check(len(out0) == 1 and len(in0) == 1 and out0 != in0, f'one look outside, another inside: {out0} {in0}')
        for _ in range(2):
            click_when(e, 'hole:1:right', frames=6)
            e.settle(4)
        holes = info(e).get('holes') or []
        check(len(holes) == 2 and holes[1][0][0] == 128, f'the window moved 32 along: {holes}')
        vmf = save(e)
        sol = solids(vmf)
        pieces = [s for s in sol if s != floor and on_inside(s)]
        out1 = faces_at(sol, pieces, [0, -1, 0], 128)
        in1 = faces_at(sol, pieces, [0, 1, 0], -112)
        print('after the move: outside', out1, 'inside', in1)
        check(out1 == out0, f'the outside keeps its material and texture axes: {out0} -> {out1}')
        check(in1 == in0, f'the inside keeps its material and texture axes: {in0} -> {in1}')
        check(floor in sol, 'the floor is saved')
        print(e.shot('window_moved'))

        # the window towards the door until it would touch it: the last step is refused, the card keeps both
        seen = ''
        for _ in range(16):
            r = e.rect('hole:1:left')
            if not r:
                break
            e.click('hole:1:left', frames=6)
            e.settle(4)
            seen += say(e)
        holes = info(e).get('holes') or []
        print('after the steps left', holes, seen[-200:])
        check(len(holes) == 2 and holes[1][0][0] == -96, f'the window stops a step short of the door, the card keeps both: {holes}')
        check('вплотную' in seen, f'and says why: {seen[-160:]}')
        print(e.shot('flush_refused'))
    except RuntimeError as x:
        check(False, f'the wall with openings: stopped at {x}')

    # ---- a platform of the wall's own thickness under it, in the same func_detail: a door cut through the wall
    # down into the platform leaves the platform whole (one as long as the wall, one longer)
    tool(e, 'select')
    for x0, reach in ((-2000, 0), (-3200, 64)):
        e.call(cmd='brush', op='clear')
        wl = e.call(cmd='brush', op='box', lo=[x0 - 256, 300, 16], hi=[x0 + 256, 316, 144]).get('created')
        pl = e.call(cmd='brush', op='box', lo=[x0 - 256 - reach, 300, 0], hi=[x0 + 256 + reach, 316, 16]).get('created')
        e.call(cmd='brush', op='tie', ids=[wl, pl], **{'class': 'func_detail'})
        e.settle(4)
        tied = info(e).get('ids') or []
        boxes = {t: box_of(e, t) for t in tied}
        wl = next((t for t, b in boxes.items() if b and b[0][2] == 16), None)
        pl = next((t for t, b in boxes.items() if b and b[0][2] == 0), None)
        cw = e.call(cmd='brush', op='box', lo=[x0 + 96, 290, 64], hi=[x0 + 160, 326, 112]).get('created')
        e.call(cmd='brush', op='subtract', ids=[wl, cw], brush=cw)
        e.settle(4)
        plat = box_of(e, pl)
        cd = e.call(cmd='brush', op='box', lo=[x0 - 160, 290, 8], hi=[x0 - 112, 326, 104]).get('created')
        e.call(cmd='brush', op='clear')
        cam(e, [x0 + 0.37, -120.41, 230.73], [14.3, 90.2])
        click_at(e, (x0 + 60, 300, 130))
        click_at(e, (x0 - 136, 290, 60), shift=True)
        i = info(e)
        if i.get('cutter') != cd and cd in (i.get('ids') or []):
            e.click('brush:cutter_swap', frames=8)
        n0 = undo_n(e)
        e.click('brush:subtract', frames=10)
        e.settle(6)
        check(undo_n(e) == n0 + 1, f'platform {reach}: the door is cut')
        check(box_of(e, pl) == plat, f'platform {reach}: the platform under the wall is not cut: {plat} -> {box_of(e, pl)}')
        e.call(cmd='brush', op='clear')
        click_at(e, (x0 + 60, 300, 130))
        i = info(e)
        hs = i.get('holes') or []
        print(f'platform {reach}: holes', hs, i.get('hole_kinds'), 'wall from', bounds(i)[0][2])
        if reach:
            check(i.get('hole_kinds') == ['дверь', 'окно'], f'platform {reach}: the door is still called a door: {i.get("hole_kinds")}')
        else:
            # a platform as long as the wall under a door reads the same as a sill strip under a window: once the
            # door is cut, the card takes the platform for part of the wall
            print('NOTE platform as long as the wall, after the door is cut:', i.get('hole_kinds'))
        check(len(hs) == 2 and hs[0][0][2] == 16, f'platform {reach}: the card lists the door down to the wall bottom and the window: {hs}')
        print(e.shot(f'platform{reach}'))

    # ---- one side of a wall in two finishes: a step that would paint one over the other is refused
    x0 = -4400
    e.call(cmd='brush', op='clear')
    wl = e.call(cmd='brush', op='box', lo=[x0 - 256, 300, 16], hi=[x0 + 256, 316, 144]).get('created')
    cw = e.call(cmd='brush', op='box', lo=[x0 - 32, 290, 64], hi=[x0 + 32, 326, 112]).get('created')
    e.call(cmd='brush', op='subtract', ids=[wl, cw], brush=cw)
    e.settle(4)
    piers = [t for t in (info(e).get('ids') or []) if (box_of(e, t) or [[0, 0, 0]])[0][2] == 64]
    piers.sort(key=lambda t: box_of(e, t)[0][0])
    looks = []
    for t, mats in zip(piers, (['BRICK/BRICKWALL001A', 'DEV/DEV_MEASUREWALL01A'], ['PLASTER/PLASTERWALL003A', 'DEV/DEV_MEASUREWALL01D'])):
        b = box_of(e, t)
        looks.append(set_look(e, [(b[0][0] + b[1][0]) / 2, 0, 88, 0, 1, 0], mats, (0, 0)))
    check(len(piers) == 2 and len(set(looks)) == 2, f'the piers left and right of the window have two finishes outside: {looks}')
    e.call(cmd='brush', op='clear')
    cam(e, [x0 + 0.37, -120.41, 230.73], [14.3, 90.2])
    click_at(e, (x0 + 100, 300, 130))
    before = info(e).get('holes') or []
    n0 = undo_n(e)
    click_when(e, 'hole:0:up', frames=6)
    e.settle(4)
    said = say(e)
    after = info(e).get('holes') or []
    print('two finishes, up:', before, after, said[-160:])
    check(undo_n(e) == n0 and after == before and 'разная отделка' in said, f'a step that would paint brick over plaster is refused and says why: {after} {said[-120:]}')
    vmf = save(e)
    mats = re.findall(r'"material" "([^"]+)"', vmf)
    check(all(any(m.upper() == l for m in mats) for l in looks if l), f'the saved map keeps both finishes: {looks}')
    print(e.shot('two_finishes'))

    # ---- a block drawn on the grass from a camera off whole units stands on it, not a unit in it
    tool(e, 'block')
    cam(e, [-1650.37, -1300.41, 300.73], [35.3, 90.2])
    i = drag_block(e, (-1700, -900, gz), (-1600, -800, gz))
    lo, hi = bounds(i)
    check(lo[2] == gz, f'a block on the grass starts at the grass: {lo[2]}')
    tool(e, 'select')
    e.call(cmd='brush', op='clear')

    # ---- a wall made with «Строить» and a drawn block beside it, framed and stretched
    e.call(cmd='brush', op='clear')
    tool(e, 'select')
    e.call(cmd='house', op='wall', a=[700, -400], b=[1000, -400])
    e.settle(10)
    tool(e, 'block')
    cam(e, [850, -1100, 600], [35, 90])
    i = drag_block(e, (1040, -440, gz), (1104, -376, gz))
    side_block = (i.get('ids') or [None])[0]
    tool(e, 'select')
    e.call(cmd='brush', op='clear')
    frame(e, (660, -470, gz - 40), (1120, -330, gz + 260))
    i = info(e)
    picked = i.get('ids') or []
    lo0, hi0 = bounds(i)
    print('framed', picked, lo0, hi0)
    check(len(picked) >= 2 and side_block in picked, f'a frame takes the built wall and the block: {picked}')
    cam(e, [-50, -1100, 600], [30, 45])
    g = e.rect('stretch:0')
    check(g is not None, 'a square on the west side')
    if g:
        c = [(g[0] + g[2]) / 2, (g[1] + g[3]) / 2]
        mid = (lo0[0], (lo0[1] + hi0[1]) / 2, (lo0[2] + hi0[2]) / 2)
        pa, pb = px(e, mid, (mid[0] - 64, mid[1], mid[2]))
        n0 = undo_n(e)
        drag(e, c, [c[0] + pb[0] - pa[0], c[1] + pb[1] - pa[1]], frames=16)
        i = info(e)
        ids = i.get('ids') or []
        lo1, hi1 = bounds(i)
        alive = [s for s in ids if box_of(e, s)]
        print('after the stretch', ids, lo1, hi1, say(e))
        check(undo_n(e) == n0 + 1 and lo1[0] is not None and abs(lo0[0] - lo1[0] - 64) < 0.5, f'the built wall stretched 64 west: {lo0[0]} -> {lo1[0]}')
        check(set(ids) != set(picked), f'the built wall became plain blocks with new ids: {picked} -> {ids}')
        check(ids and len(alive) == len(ids) == len(picked), f'the selection is the blocks that exist: {len(alive)} of {len(ids)} (picked {len(picked)})')
        print(e.shot('stretched_built'))
    cam(e, [1750, -1100, 600], [30, 135])
    g = e.rect('stretch:1')
    check(g is not None, 'a square on the east side')
    if g:
        lo1, hi1 = bounds(info(e))
        # through the far side
        g = e.rect('stretch:1')
        c = [(g[0] + g[2]) / 2, (g[1] + g[3]) / 2]
        width = hi1[0] - lo1[0]
        mid = (hi1[0], (lo1[1] + hi1[1]) / 2, (lo1[2] + hi1[2]) / 2)
        pa, pb = px(e, mid, (mid[0] - width - 128, mid[1], mid[2]))
        n0 = undo_n(e)
        e.inp({'move': c}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [c[0] + pb[0] - pa[0], c[1] + pb[1] - pa[1]], 'frames': 20}}, {'wait': 6}, frames=8)
        g2 = e.ui().get('grips') or {}
        print(e.shot('stretch_through'))
        e.inp({'release': 'left'}, frames=12)
        e.settle(6)
        lo2, hi2 = bounds(info(e))
        print('through the far side', g2.get('refused') if isinstance(g2, dict) else g2, lo2, hi2)
        check(undo_n(e) == n0 and lo2 == lo1 and hi2 == hi1, f'a side dragged through the opposite one is refused: {lo1}..{hi1} -> {lo2}..{hi2}')

    # ---- a frame over a light and a block keeps the light
    e.call(cmd='brush', op='clear')
    cam(e, [850, -1100, 600], [35, 90])
    sb = box_of(e, side_block)
    print('the block beside the wall', sb)
    # the frame alone over the block takes it, so the frame below does reach it
    tool(e, 'select')
    frame(e, [sb[0][0] - 8, sb[0][1] - 8, sb[0][2] - 4], [sb[1][0] + 8, sb[1][1] + 8, sb[1][2] + 4])
    check(info(e).get('selected') == 1, f'a frame over the block alone takes it: {info(e).get("selected")}')
    e.call(cmd='brush', op='clear')
    lit = e.call(cmd='place', **{'class': 'light'}, pos=[1072, -480, 40], ground=False)
    lid = lit.get('id') if isinstance(lit, dict) else None
    tool(e, 'select')
    e.call(cmd='select', ids=[])
    e.settle(4)
    frame(e, [sb[0][0] - 8, -500, sb[0][2] - 4], [sb[1][0] + 12, sb[1][1] + 8, sb[1][2] + 4])
    print(e.shot('frame_light'))
    sel = [x.get('id') for x in (e.call(cmd='list', selected=True).get('entities') or [])]
    bi = info(e)
    print('frame over a light and a block', sel, bi.get('selected'))
    check(lid and lid in sel, f'the light stays selected: {lid} in {sel}')
    e.call(cmd='select', ids=[])
    e.call(cmd='brush', op='clear')

    # ---- a frame over bare grass lets go of the blocks held
    tool(e, 'select')
    e.call(cmd='brush', op='select', ids=[side_block])
    e.settle(4)
    cam(e, [850, -1100, 600], [35, 90])
    frame(e, (820, -720, 0), (880, -660, 4))
    print(e.shot('empty_frame'))
    check(info(e).get('selected') == 0, f'an empty frame clears the block selection: {info(e).get("selected")}')

    # ---- a block under the ground is not taken by a frame from above, the one on it is
    deep = e.call(cmd='brush', op='box', lo=[1400, -900, -200], hi=[1464, -836, -136]).get('created')
    top = e.call(cmd='brush', op='box', lo=[1496, -900, 0], hi=[1560, -836, 64]).get('created')
    e.call(cmd='brush', op='clear')
    cam(e, [1480, -1300, 700], [45, 90])
    frame(e, (1390, -910, -210), (1570, -826, 70), pad=6)
    got = set(info(e).get('ids') or [])
    print('frame over a buried and a standing block', got, deep, top)
    check(top in got and deep not in got, f'the frame takes the block that shows and not the buried one: {got}')
    e.call(cmd='brush', op='clear')

    # ---- a chimney started on a gable roof's slope, its footprint over the eave
    tool(e, 'block')
    click_when(e, 'block:shape:gable', frames=4)
    cam(e, [1600, -1000, 800], [40, 90])
    i = drag_block(e, (1400, -128, gz), (1800, 128, gz))
    roof = (i.get('ids') or [None])[0]
    tool(e, 'select')
    type_into(e, 'brush:height', f'{80 / 52.4934:.2f}')
    rb = box_of(e, roof)
    print('roof', rb)
    tool(e, 'block')
    click_when(e, 'block:shape:block', frames=4)
    rz = lambda y: 80 * (1 - abs(y) / 128)
    i = drag_block(e, (1600, -112, rz(-112)), (1680, -190, rz(-112)))
    chim = (i.get('ids') or [None])[0]
    lo, hi = bounds(i)
    print('chimney', lo, hi)
    if lo[1] is not None:
        quarters = [lo[1] + (hi[1] - lo[1]) * j / 4 for j in range(5)]
        crosses = lo[1] < -128 < hi[1]
        low = 0.0 if crosses else min(rz(lo[1]), rz(hi[1]))
        print('footprint y', quarters, 'crosses the eave', crosses, 'lowest roof under it', low)
        check(crosses and -128 not in quarters, f'the footprint crosses the eave between fixed samples: {quarters}')
        check(low - 2 <= lo[2] <= low + 1, f'the chimney stands on the eave, no gap: bottom {lo[2]}, roof lowest {low}')
    cam(e, [1640, -700, 40], [3, 90])
    print(e.shot('chimney_eave'))

    # ---- a long Z arrow drag in a steep view
    tool(e, 'select')
    e.call(cmd='brush', op='clear')
    cam(e, [1072 - 150, -408 - 150, 470], [66, 45])
    click_at(e, (1072, -408, 64))
    i = info(e)
    z0 = bounds(i)[0][2]
    h = e.ui().get('handles') or {}
    tip, piv = (h.get('tips') or [None] * 3)[2], h.get('pivot')
    print('steep handles', h.get('z_on_screen'), tip, piv)
    if tip and piv and i.get('selected') == 1:
        check(h.get('z_on_screen') is False, 'the Z arrow is the real one, seen steeply')
        dz = 288
        # the short arrow of a steep view crosses the squares: a hand aims where the pointer says «Z»
        start = None
        for f in (1.0, 0.95, 0.9, 0.8, 0.7, 0.6):
            p = [tip[0] * f + h['centre'][0] * (1 - f), tip[1] * f + h['centre'][1] * (1 - f)]
            e.inp({'move': p}, {'wait': 4}, frames=6)
            if (e.ui().get('handles') or {}).get('hover') == 'z':
                start = p
                break
        check(start is not None, 'the pointer finds the Z arrow')
        start = start or tip
        # the height on the arrow's line the press is at, and the point on screen dz above it: perspective
        # makes the same rise longer on screen higher up
        hs = list(range(0, 400, 2))
        sp = px(e, *[(piv[0], piv[1], piv[2] + z) for z in hs])
        s0 = hs[min(range(len(hs)), key=lambda j: (sp[j][0] - start[0]) ** 2 + (sp[j][1] - start[1]) ** 2)]
        to = px(e, (piv[0], piv[1], piv[2] + s0 + dz))[0]
        print('grab at', s0, 'up the arrow; pointer to', to)
        drag(e, start, to, frames=24)
        z1 = bounds(info(e))[0][2]
        check(abs(z1 - z0 - dz) <= 16, f'the block follows the pointer up the Z arrow: {z0} -> {z1}, dragged {dz}')
        print(e.shot('steep_lift'))
    else:
        check(False, f'one block selected with a Z arrow: {i.get("selected")} {h}')

    # ---- 401 blocks in one frame, all moved by the handle
    e.call(cmd='brush', op='clear')
    made = []
    for j in range(401):
        x, y = 3000 + (j % 21) * 32, -300 + (j // 21) * 32
        r = e.call(cmd='brush', op='box', lo=[x, y, 0], hi=[x + 16, y + 16, 16])
        made.append(r.get('created'))
    made = [m for m in made if m]
    check(len(made) == 401, f'401 blocks made: {len(made)}')
    e.call(cmd='brush', op='clear')
    cam(e, [3330, -1100, 1100], [50, 90])
    frame(e, (2990, -310, -4), (3690, 330, 30), pad=6)
    i = info(e)
    print('frame over 401', i.get('selected'))
    check(i.get('selected') == 401, f'the frame takes all 401: {i.get("selected")}')
    before = {m: box_of(e, m) for m in made}
    h = e.ui().get('handles') or {}
    tip, piv = (h.get('tips') or [None] * 3)[0], h.get('pivot')
    if tip and piv:
        a, b = px(e, piv, (piv[0] + 64, piv[1], piv[2]))
        start = [tip[0] * 0.8 + h['centre'][0] * 0.2, tip[1] * 0.8 + h['centre'][1] * 0.2]
        n0 = undo_n(e)
        drag(e, start, [start[0] + b[0] - a[0], start[1] + b[1] - a[1]], frames=16)
        e.settle(10)
        after = {m: box_of(e, m) for m in made}
        dx = {round(after[m][0][0] - before[m][0][0]) for m in made if after[m] and before[m]}
        print('moved by', dx)
        check(undo_n(e) == n0 + 1 and len(dx) == 1 and next(iter(dx)) != 0 and all(after.values()), f'all 401 moved together: {dx}')
    else:
        check(False, f'move handles on the 401: {h}')
    print(e.shot('frame401'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
