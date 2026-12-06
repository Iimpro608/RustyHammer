"""«Под модель», through real input: a door from the catalogue pointed at a wall of a room goes into the wall,
its opening is drawn before the click with its width and height, and the click puts the door in with the hole
under it, one undo step for both.

- The hole is worked out here on its own from the door's box: across the wall the door's width and 2 units
  each side, up to the door's top and 2 more, down to the bottom of the wall; the wall pieces leave exactly
  that open, all through, and stay whole round it.
- Ctrl+Z takes back door and hole together, Ctrl+Y puts both back.
- The door dragged along the wall by its arrow takes its hole along in the same step; the old place is
  closed.
- A copy put in the very place of a door and moved alone: the door keeps the hole, the copy gets its own in
  the same step; deleting the copy from the shared hole offers no filling.
- Shift held while placing: the door goes in with no hole. «Под модель» on the card, a click on that door:
  the hole is cut then.
- A door pointed at a pillar narrower than itself: the reason is said before the click, and the click cuts
  nothing.
- Delete on a door with its hole: the editor offers to fill the hole; «Заделать» makes the wall whole.
- A window put in at chest height: its own box and 1 unit round it, wall left under and over it.
- Saved and opened again the hole is still the door's own; a draft build goes through the game's compilers
  with no leak and the door is in the BSP.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> [WF_CUT_SCALE=1.25] python model_cut.py
"""
import glob, math, os
import fixlib as F
import freegeo as G
from fixlib import check

SCALE = os.environ.get('WF_CUT_SCALE', '1.0')
FULL = os.environ.get('WF_CUT_MODE') == 'full'
TAG = 'model_cut' + ('' if SCALE == '1.0' else '_' + SCALE.replace('.', '')) + ('_full' if FULL else '')
DOOR = 'models/props_c17/door01_left.mdl'
CRATE = 'models/props_junk/wood_crate001a.mdl'
WINDOW = 'models/props/de_dust/du_window_6x8_shutters.mdl'
GAP = 2


# the view left of the card is narrower at the larger scales: the camera stands back so the same things fit
BACK = {'1.0': 0.0, '1.25': 0.6, '1.5': 1.0}.get(SCALE, 0.0)


LAST = {}


def cam(e, pos, ang, frac=0.4):
    """The camera at `pos` looking along `ang`, stood back at the larger scales and slid sideways so what it
    looks at is in the middle of the view the side panel and the open tool column leave, not under them."""
    LAST.update(pos=pos, ang=ang, frac=frac)
    p, y = math.radians(ang[0]), math.radians(ang[1])
    fwd = [math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), -math.sin(p)]
    right = [math.sin(y), -math.cos(y), 0.0]
    at = [pos[k] - fwd[k] * 800 * BACK for k in range(3)]
    e.call(cmd='camera', pos=at, ang=ang)
    view = e.rect('view')
    if not view or BACK == 0.0:
        return
    # the open tool column stands over the left of the view while a tool is in hand: aim right of it
    rs = (e.call(cmd='ui') or {}).get('rects') or {}
    col = [r for k, r in rs.items() if k.startswith('group:row:')]
    edge = max(r[2] for r in col) + 8 if col else view[0] + 180
    view = [max(view[0], edge), view[1], view[2], view[3]]
    look = [pos[k] + fwd[k] * 700 for k in range(3)]
    a, b, c = e.call(cmd='house', op='screen', pts=[look, [look[k] + right[k] * 100 for k in range(3)], [look[0], look[1], look[2] + 100]])['px']
    if not a or not b or not c or abs(b[0] - a[0]) < 1 or abs(c[1] - a[1]) < 1:
        return
    slide = ((view[0] + view[2]) / 2 - a[0]) / ((b[0] - a[0]) / 100)
    # a little above the middle: the bars over the bottom of a short view stand high at these scales
    lift = (view[1] + (view[3] - view[1]) * frac - a[1]) / ((c[1] - a[1]) / 100)
    e.call(cmd='camera', pos=[at[0] - right[0] * slide, at[1] - right[1] * slide, at[2] - lift], ang=ang)


def recam(e):
    """The last camera again, once a tool is in hand and its column stands over the left of the view."""
    e.settle(6)
    cam(e, **LAST)
    e.settle(4)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def ui(e):
    return e.call(cmd='ui')


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def doors(e):
    return sorted(x['id'] for x in e.call(cmd='list', model=DOOR)['entities'])


def hole_of(e, d):
    return e.call(cmd='brush', op='model_hole', ids=[d])


def expected(corners, bottom):
    """The hole a door with these corners needs in a wall along x: (u0, z0, u1, z1)."""
    xs, zs = [p[0] for p in corners], [p[2] for p in corners]
    z0 = math.floor(min(zs))
    if z0 - bottom <= 4:
        z0 = bottom
    return (math.floor(min(xs) - GAP), z0, math.ceil(max(xs) + GAP), math.ceil(max(zs) + GAP))


def solids(e):
    """Every block of the map as saved: {id: text}."""
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    return G.solids_of(open(path, encoding='utf-8', errors='replace').read())


def wall_texts(e, ids):
    return [t for t in (text(e, i) for i in ids) if t]


def bottom_of(texts):
    return min(p[2] for t in texts for p in G.corners(t)[0])


def open_through(texts, u0, z0, u1, z1, y0, y1):
    """Nothing solid inside the hole across the whole thickness, and solid just round it."""
    inside = [(u0 + 1, z0 + 1), (u1 - 1, z0 + 1), ((u0 + u1) / 2, (z0 + z1) / 2), (u0 + 1, z1 - 1), (u1 - 1, z1 - 1)]
    empty = not any(G.inside(t, [u, y, z]) for t in texts for (u, z) in inside for y in (y0 + 0.5, (y0 + y1) / 2, y1 - 0.5))
    ring = [(u0 - 2, (z0 + z1) / 2), (u1 + 2, (z0 + z1) / 2), ((u0 + u1) / 2, z1 + 2)]
    solid = all(any(G.inside(t, [u, (y0 + y1) / 2, z]) for t in texts) for (u, z) in ring)
    return empty, solid


def swing_blocked(texts, corners, hinge):
    """Points of the leaf's outline in plan, turned about the hinge by up to 90° each way at a few heights,
    that land inside the wall: what would stop the door opening in the game."""
    foot = sorted({(round(p[0], 3), round(p[1], 3)) for p in corners})
    zs = sorted(p[2] for p in corners)
    heights = [zs[0] + 4, (zs[0] + zs[-1]) / 2, zs[-1] - 4]
    ring = []
    for i, a in enumerate(foot):
        for b in foot[i + 1:]:
            ring += [(a[0] + (b[0] - a[0]) * k / 8, a[1] + (b[1] - a[1]) * k / 8) for k in range(9)]
    bad = []
    for deg in range(-90, 91, 10):
        c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
        for (x, y) in ring:
            dx, dy = x - hinge[0], y - hinge[1]
            q = (hinge[0] + dx * c - dy * s, hinge[1] + dx * s + dy * c)
            for z in heights:
                if any(G.inside(t, [q[0], q[1], z]) for t in texts):
                    bad.append((deg, round(q[0], 1), round(q[1], 1), round(z)))
    return bad


# «Простой» as a fresh install has it is the main pass; WF_CUT_MODE=full runs the same in «Полный»
# the scale comes from WF_SCALE alone (the two multiply); the one-time offer of the game light is taken as read:
# it stands over the middle of a small view, where these checks aim
exe = F.setup({'ui_scale': 1.0, 'simple': not FULL, 'game_view_hint_seen': True, 'daylight_hint_seen': True})
e = F.Ed(exe, TAG, extra_env={'WF_SCALE': SCALE})
try:
    e.new_map('mcut', size='small')
    e.call(cmd='house', op='room', a=[-256, -256], b=[256, 256])
    pillar = e.call(cmd='brush', op='box', lo=[400, -280, 0], hi=[432, -248, 192])['created']
    e.key('Escape')
    CAM = dict(pos=[60, -900, 140], ang=[4, 90])
    cam(e, **CAM)
    e.settle(10)
    if e.rect('daylight:offer_no') is not None:
        e.click('daylight:offer_no', frames=6)
    before = solids(e)
    u0 = e.status()['undo']

    # ---------------------------------------------------------------- the door pointed at the south wall
    e.call(cmd='tool', name='place', model=DOOR)
    recam(e)
    # the wall's outside face is the first thing the ray meets at y < -256
    aim = px(e, (-40, -300, 60))[0]
    e.inp({'move': [aim[0] + 8, aim[1] + 4]}, {'wait': 4}, {'move': aim}, {'wait': 8}, frames=6)
    F.until(lambda: (ui(e).get('model_cut') or {}).get('labels'), 8)
    g = ui(e).get('model_cut') or {}
    check(g and g.get('why') is None and not g.get('off') and len(g.get('labels') or []) == 2, f'before the click the opening is drawn with its width and height: {g}')
    w, h = (g.get('size') or [0, 0])
    check(w > 40 and h > 90, f'it is a door-sized opening: {w} x {h}')
    print(e.shot('a0_ghost'))
    e.inp({'click': 'left'}, {'wait': 8}, frames=10)
    F.until(lambda: len(doors(e)) == 1, 8)
    ds = doors(e)
    check(len(ds) == 1, f'the click put the door in: {ds}')
    D = ds[0]
    F.until(lambda: hole_of(e, D).get('owned'), 8)
    r = hole_of(e, D)
    own = r.get('owned') or {}
    check(own, f'the wall has the door\'s own hole: {r}')
    check(e.status()['undo'] == u0 + 1, f'door and hole are one step: {u0} -> {e.status()["undo"]}')
    walls = wall_texts(e, own.get('wall') or [])
    bottom = bottom_of(walls)
    want = expected(r['corners'], bottom)
    got = (own['lo'][0], own['lo'][1], own['hi'][0], own['hi'][1])
    check(all(abs(a - b) < 1.01 for a, b in zip(want, got)), f'the hole is exactly the door\'s box with room round it, down to the floor: {got} vs {want}')
    ys = [p[1] for t in walls for p in G.corners(t)[0]]
    empty, solid = open_through(walls, *want, min(ys), max(ys))
    check(empty, 'the hole is open right through the wall')
    check(solid, 'and the wall round it is whole')
    cy = sum(p[1] for p in r['corners']) / 8
    check(min(ys) - 0.5 < cy < max(ys) + 0.5, f'the door stands in the wall\'s thickness: {cy:.1f} in {min(ys):.1f}..{max(ys):.1f}')
    ent = next(x for x in e.call(cmd='list', model=DOOR)['entities'] if x['id'] == D)
    check((ent.get('classname') or ent.get('class')) == 'prop_door_rotating', f'the door put into its doorway opens in the game: {ent}')
    blocked = swing_blocked(walls, r['corners'], ent['origin'])
    check(not blocked, f'its leaf swings 90° either way without touching the wall: {blocked[:4]}')
    e.settle(10)
    flags = [p.get('kind') for p in (e.call(cmd='problems').get('items') or []) if p.get('id') == D]
    check(not flags, f'the door in its doorway is not taken for a thing sunk in the ground: {flags}')
    e.key('Escape', frames=6)
    print(e.shot('a1_cut'))

    # ---------------------------------------------------------------- one undo for both
    e.call(cmd='tool', name='select')
    e.settle(4)
    e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=10)
    e.settle(8)
    check(doors(e) == [] and solids(e) == before, 'Ctrl+Z takes back the door and its hole together')
    e.inp({'key_down': 'Control'}, {'key': 'Y'}, {'key_up': 'Control'}, frames=10)
    e.settle(8)
    check(doors(e) == [D] and hole_of(e, D).get('owned'), 'Ctrl+Y puts both back')

    # ---------------------------------------------------------------- the door moved along the wall by its arrow
    # the arrows clear of the rows of tools over the top of a small view
    cam(e, **CAM, frac=0.62 if SCALE == '1.5' else 0.4)
    e.call(cmd='select', ids=[D])
    e.call(cmd='tool', name='move')
    recam(e)
    e.settle(8)
    hd = ui(e).get('handles') or {}
    c, tx = hd.get('centre'), (hd.get('tips') or [None])[0]
    u1 = e.status()['undo']
    if check(c and tx, f'the move arrows are up: {hd}'):
        # press the arrow where nothing lies over it: the first place along it that the pointer lights it up
        def lit(a):
            p = [c[0] + (tx[0] - c[0]) * a, c[1] + (tx[1] - c[1]) * a]
            e.inp({'move': [p[0] + 3, p[1] + 3]}, {'wait': 2}, {'move': p}, {'wait': 4}, frames=4)
            return (ui(e).get('handles') or {}).get('hover') is not None
        at = next((a for a in (0.85, 0.7, 0.95, 0.6, 0.5, 0.4, 0.3) if lit(a)), 0.85)
        p0 = [c[0] + (tx[0] - c[0]) * at, c[1] + (tx[1] - c[1]) * at]
        # 64 units along the wall, whatever the view's size on screen
        a, b = px(e, hd['pivot'], [hd['pivot'][0] + 64, hd['pivot'][1], hd['pivot'][2]])
        p1 = [p0[0] + b[0] - a[0], p0[1] + b[1] - a[1]]
        e.inp({'move': p0}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': p1, 'ms': 300}}, {'wait': 4}, {'release': 'left'}, frames=10)
        F.until(lambda: e.status()['undo'] > u1 and (hole_of(e, D).get('owned') or {}).get('lo') != own['lo'], 8)
        e.settle(6)
    r2 = hole_of(e, D)
    own2 = r2.get('owned') or {}
    moved = sum(p[0] for p in r2['corners']) / 8 - sum(p[0] for p in r['corners']) / 8
    check(abs(moved) > 8, f'the door went along the wall: {moved:.1f}')
    walls2 = wall_texts(e, own2.get('wall') or [])
    want2 = expected(r2['corners'], bottom)
    got2 = (own2.get('lo', [0, 0])[0], own2.get('lo', [0, 0])[1], own2.get('hi', [0, 0])[0], own2.get('hi', [0, 0])[1])
    check(own2 and all(abs(a - b) < 1.01 for a, b in zip(want2, got2)), f'its hole went with it: {got2} vs {want2}')
    if walls2:
        e2, s2 = open_through(walls2, *want2, min(ys), max(ys))
        old_only = [want[0] + 1, want[1] + 1, want[2] - 1, want[3] - 1]
        # the part of the old hole the door left is wall again
        left = [x for x in (old_only[0], old_only[2]) if x < want2[0] or x > want2[2]]
        closed = all(any(G.inside(t, [x, (min(ys) + max(ys)) / 2, (want[1] + want[3]) / 2]) for t in walls2) for x in left)
        check(e2 and s2 and closed, f'open where the door is now, wall again where it was: {e2} {s2} {closed}')
    check(e.status()['undo'] == u1 + 1, f'moving the door with its hole is one step: {u1} -> {e.status()["undo"]}')
    print(e.shot('b0_moved'))
    # undo only the move: with no move made it would take the door away
    if e.status()['undo'] == u1 + 1:
        e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=10)
        e.settle(8)
        back = hole_of(e, D).get('owned') or {}
        check(back.get('lo') == own['lo'] and back.get('hi') == own['hi'], f'one Ctrl+Z puts door and hole back where they were: {back}')
        e.inp({'key_down': 'Control'}, {'key': 'Y'}, {'key_up': 'Control'}, frames=10)
        e.settle(8)
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- Shift: no hole; then «Под модель» on it
    cam(e, **CAM)
    e.call(cmd='tool', name='place', model=DOOR)
    recam(e)
    aim = px(e, (150, -300, 60))[0]
    n0 = len(solids(e))
    e.inp({'move': aim}, {'wait': 4}, {'key_down': 'Shift'}, {'wait': 8}, frames=6)
    g = ui(e).get('model_cut') or {}
    check(g.get('off') is True, f'with Shift held the opening is shown as not this time: {g.get("off")}')
    e.inp({'click': 'left'}, {'wait': 6}, {'key_up': 'Shift'}, frames=8)
    F.until(lambda: len(doors(e)) == 2, 8)
    D2 = [d for d in doors(e) if d != D]
    check(len(D2) == 1 and not hole_of(e, D2[0]).get('owned') and len(solids(e)) == n0, 'Shift + click: the door goes in, the wall is not cut')
    e.key('Escape', frames=4)
    e.call(cmd='tool', name='cutout')
    recam(e)
    e.click('cutkind:tool.modelcut', frames=8)
    print(e.shot('c0_card'))
    if D2:
        c2 = sum(p[0] for p in hole_of(e, D2[0])['corners']) / 8
        q = px(e, (c2, -262, 60))[0]
        u2 = e.status()['undo']
        e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 4}, {'move': q}, {'wait': 8}, {'click': 'left'}, frames=10)
        F.until(lambda: hole_of(e, D2[0]).get('owned'), 8)
        check(hole_of(e, D2[0]).get('owned') and e.status()['undo'] == u2 + 1, f'«Под модель», a click on that door: its hole is cut, one step ({u2} -> {e.status()["undo"]})')
        r3 = hole_of(e, D2[0])
        cy3 = sum(p[1] for p in r3['corners']) / 8
        check(min(ys) - 0.5 < cy3 < max(ys) + 0.5, f'the door that stood against the wall went into it: {cy3:.1f} in {min(ys):.1f}..{max(ys):.1f}')
        print(e.shot('c1_tool_cut'))

    # ---------------------------------------------------------------- two doors moved together
    # the second door goes into the place the first is leaving: both holes follow, in the one step
    if D2 and hole_of(e, D2[0]).get('owned'):
        e.call(cmd='tool', name='select')
        e.call(cmd='select', ids=[D, D2[0]])
        e.settle(4)
        u4 = e.status()['undo']
        e.call(cmd='move', ids=[D, D2[0]], delta=[-128, 0, 0])
        F.until(lambda: e.status()['undo'] > u4 and all((hole_of(e, d).get('owned') or {}) for d in (D, D2[0])), 8)
        e.settle(6)
        for d in (D, D2[0]):
            rd = hole_of(e, d)
            od = rd.get('owned') or {}
            wd = expected(rd['corners'], bottom)
            gd = (od.get('lo', [0, 0])[0], od.get('lo', [0, 0])[1], od.get('hi', [0, 0])[0], od.get('hi', [0, 0])[1])
            check(od and all(abs(a - b) < 1.01 for a, b in zip(wd, gd)), f'moved together, door {d} took its hole along: {gd} vs {wd}')
        check(e.status()['undo'] == u4 + 1, f'two doors and their holes moved in one step: {u4} -> {e.status()["undo"]}')
        print(e.shot('c2_two_moved'))
        e.key('Escape', frames=4)

    # ---------------------------------------------------------------- two models in one hole, one moved
    # a copy put in the very place of a door shares its hole; moved alone along the wall it leaves the hole to
    # the door still standing in it and gets one of its own in the same step
    own_d = hole_of(e, D).get('owned') or {}
    src = next(x for x in e.call(cmd='list', model=DOOR)['entities'] if x['id'] == D)
    had = set(doors(e))
    e.call(cmd='place', model=DOOR, pos=src['origin'], angles=src.get('angles') or [0, 0, 0], ground=False)
    e.settle(4)
    C = [d for d in doors(e) if d not in had]
    if check(len(C) == 1 and own_d, f'a copy stands in the door\'s place: {C}'):
        C = C[0]
        oc = hole_of(e, C).get('owned') or {}
        check(oc.get('lo') == own_d.get('lo') and oc.get('hi') == own_d.get('hi'), f'it shares the door\'s hole: {oc} vs {own_d}')
        # the place on the wall farthest from the other doors (the copy is gone again before the window goes in)
        xs = [x['origin'][0] for x in e.call(cmd='list', model=DOOR)['entities'] if x['id'] != C]
        to = max(range(-184, 185, 8), key=lambda t: min(abs(t - x) for x in xs))
        to = to if min(abs(to - x) for x in xs) >= 80 else None
        if check(to is not None, f'room on the wall for the copy: doors at {xs}'):
            u5 = e.status()['undo']
            walls_before = solids(e)
            e.call(cmd='select', ids=[C])
            e.settle(4)
            e.call(cmd='move', ids=[C], delta=[to - src['origin'][0], 0, 0])
            F.until(lambda: e.status()['undo'] > u5 and (hole_of(e, C).get('owned') or {}).get('lo') not in (None, own_d.get('lo')), 8)
            e.settle(6)
            where = {x['id']: x['origin'] for x in e.call(cmd='list', model=DOOR)['entities']}
            check(abs(where[C][0] - to) < 0.5 and abs(where[C][1] - src['origin'][1]) < 0.5, f'the copy is where it was moved to: {where[C]} vs x {to}')
            check(all(abs(a - b) < 0.5 for a, b in zip(where[D], src['origin'])), f'the door has not moved: {where[D]} vs {src["origin"]}')
            od = hole_of(e, D).get('owned') or {}
            check(od.get('lo') == own_d.get('lo') and od.get('hi') == own_d.get('hi'), f'the door left standing keeps its hole: {od} vs {own_d}')
            rc = hole_of(e, C)
            oc = rc.get('owned') or {}
            wc = expected(rc['corners'], bottom)
            gc = (oc.get('lo', [0, 0])[0], oc.get('lo', [0, 0])[1], oc.get('hi', [0, 0])[0], oc.get('hi', [0, 0])[1])
            check(oc and all(abs(a - b) < 1.01 for a, b in zip(wc, gc)), f'the copy moved alone got its own hole where it is now: {gc} vs {wc}')
            # the same door, so its hole sits the same way to its origin (the hinge) as the door's own hole does
            off = own_d['lo'][0] - src['origin'][0]
            check(oc and abs(gc[0] - (to + off)) < 1.01 and abs((gc[2] - gc[0]) - (own_d['hi'][0] - own_d['lo'][0])) < 1.01, f'that hole is at the place the copy was moved to, as wide as the door\'s: {gc}, want from x {to + off}')
            check(e.status()['undo'] == u5 + 1, f'the move and the new hole are one step: {u5} -> {e.status()["undo"]}')
            check(solids(e) != walls_before, 'the wall was cut again for the new hole')
            print(e.shot('c3_copy_moved'))
            e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=10)
            e.settle(6)
            back = hole_of(e, C).get('owned') or {}
            check(back.get('lo') == own_d.get('lo') and solids(e) == walls_before, f'one Ctrl+Z puts the copy back in the shared hole and the wall as it was: {back}')
        # the copy deleted from the shared hole with the Delete key: nothing to fill, the door still stands in it
        e.call(cmd='tool', name='select')
        e.call(cmd='select', ids=[C])
        e.settle(6)
        walls_kept = solids(e)
        e.key('Delete', frames=8)
        e.settle(8)
        left = doors(e)
        check(C not in left and D in left, f'Delete took the copy and only it: {left}')
        check(not ui(e).get('model_cut_offer'), f'deleting the copy offers no filling of the hole the door keeps: {ui(e).get("model_cut_offer")}')
        od = hole_of(e, D).get('owned') or {}
        check(od.get('lo') == own_d.get('lo') and solids(e) == walls_kept, 'the door keeps its hole, the wall untouched')
        e.key('Escape', frames=4)

    # ---------------------------------------------------------------- a pillar narrower than the door
    cam(e, pos=[416, -900, 140], ang=[4, 90])
    e.call(cmd='tool', name='place', model=DOOR)
    recam(e)
    aim = px(e, (416, -280, 60))[0]
    e.inp({'move': [aim[0] + 6, aim[1]]}, {'wait': 4}, {'move': aim}, {'wait': 8}, frames=6)
    F.until(lambda: (ui(e).get('model_cut') or {}).get('why'), 6)
    g = ui(e).get('model_cut') or {}
    check(g.get('why') and 'шире' in g['why'], f'pointed at a pillar narrower than itself the reason is said before the click: {g.get("why")}')
    print(e.shot('d0_refused'))
    pt = text(e, pillar)
    nd = len(doors(e))
    e.inp({'click': 'left'}, {'wait': 6}, frames=8)
    e.settle(6)
    check(text(e, pillar) == pt, 'and the click cuts nothing')
    # the door the click put against the pillar goes again; nothing else is taken back
    if len(doors(e)) > nd:
        e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=10)
    cam(e, **CAM)
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- a crate against a wall cuts nothing
    # each thing aimed at gets the camera on itself: at 1.5 the open column leaves little of the view
    cam(e, pos=[-160, -900, 140], ang=[4, 90])
    e.call(cmd='tool', name='place', model=CRATE)
    recam(e)
    aim = px(e, (-160, -300, 40))[0]
    n1 = solids(e)
    e.inp({'move': [aim[0] + 6, aim[1]]}, {'wait': 4}, {'move': aim}, {'wait': 8}, frames=6)
    check(not ui(e).get('model_cut'), f'a crate pointed at a wall shows no opening: {ui(e).get("model_cut")}')
    e.inp({'click': 'left'}, {'wait': 6}, frames=8)
    e.settle(6)
    check(e.call(cmd='list', model=CRATE)['entities'] and solids(e) == n1, 'and put down there leaves the wall as it was')
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- turned to a slant: no crooked hole
    e.call(cmd='tool', name='select')
    e.call(cmd='select', ids=[D])
    e.settle(4)
    h0 = hole_of(e, D).get('owned')
    e.call(cmd='rotate', ids=[D], delta=[0, 15, 0])
    F.until(lambda: ui(e).get('model_cut_offer'), 6)
    off = ui(e).get('model_cut_offer') or {}
    check('наискось' in (off.get('text') or ''), f'a door turned to a slant keeps the hole as it was and says why: {off.get("text")}')
    e.inp({'key_down': 'Control'}, {'key': 'Z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    check(hole_of(e, D).get('owned') == h0, 'Ctrl+Z turns it back into its hole')

    # ---------------------------------------------------------------- Delete: the hole is offered to be filled
    e.call(cmd='tool', name='select')
    e.call(cmd='select', ids=D2[:1])
    e.settle(6)
    hole2 = hole_of(e, D2[0]).get('owned') if D2 else None
    e.key('Delete', frames=8)
    F.until(lambda: ui(e).get('model_cut_offer'), 6)
    off = ui(e).get('model_cut_offer') or {}
    check(off.get('text') and 'Заделать' in off['text'], f'deleting the door offers to fill its hole: {off}')
    print(e.shot('e0_offer'))
    if off:
        e.click('modelcut:fill', frames=10)
        e.settle(8)
    if hole2 and off:
        t3 = [t for t in solids(e).values() if t]
        u_mid = (hole2['lo'][0] + hole2['hi'][0]) / 2
        check(any(G.inside(t, [u_mid, (min(ys) + max(ys)) / 2, 50]) for t in t3), '«Заделать»: the wall is whole where that door was')
    check(hole_of(e, D).get('owned'), 'the other door keeps its hole')

    # ---------------------------------------------------------------- a window at chest height keeps its sill
    cam(e, pos=[190, -900, 140], ang=[4, 90])
    e.call(cmd='tool', name='place', model=WINDOW)
    recam(e)
    # on the wall's face, clear of the doors: a point in front of it would hit the wall elsewhere from a
    # camera off to one side
    aim = px(e, (190, -262, 48))[0]
    e.inp({'move': [aim[0] + 6, aim[1]]}, {'wait': 4}, {'move': aim}, {'wait': 8}, frames=6)
    F.until(lambda: (ui(e).get('model_cut') or {}).get('labels'), 8)
    e.inp({'click': 'left'}, {'wait': 8}, frames=10)
    F.until(lambda: e.call(cmd='list', model=WINDOW)['entities'], 8)
    wins = e.call(cmd='list', model=WINDOW)['entities']
    if check(wins, 'the window is put in'):
        W = wins[0]['id']
        F.until(lambda: hole_of(e, W).get('owned'), 8)
        rw = hole_of(e, W)
        ow = rw.get('owned') or {}
        xs, zs = [p[0] for p in rw['corners']], [p[2] for p in rw['corners']]
        want_w = (math.floor(min(xs) - 1), math.floor(min(zs) - 1), math.ceil(max(xs) + 1), math.ceil(max(zs) + 1))
        got_w = (ow.get('lo', [0, 0])[0], ow.get('lo', [0, 0])[1], ow.get('hi', [0, 0])[0], ow.get('hi', [0, 0])[1])
        check(ow and all(abs(a - b) < 1.01 for a, b in zip(want_w, got_w)), f'the window\'s hole is its own box and 1 unit round it: {got_w} vs {want_w}')
        tw = wall_texts(e, ow.get('wall') or [])
        mid_y = (min(ys) + max(ys)) / 2
        check(got_w[1] - bottom > 20 and abs((got_w[1] - bottom) - (min(zs) - 1 - bottom)) < 1.01, f'the sill is where the window\'s bottom is: {got_w[1] - bottom:.0f} above the floor')
        check(any(G.inside(t, [(got_w[0] + got_w[2]) / 2, mid_y, (bottom + got_w[1]) / 2]) for t in tw), 'there is wall under the window')
        check(any(G.inside(t, [(got_w[0] + got_w[2]) / 2, mid_y, got_w[3] + 4]) for t in tw), 'and wall over it')
        print(e.shot('g0_window'))
    e.key('Escape', frames=4)

    # ---------------------------------------------------------------- saved, opened again, built
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    F.until(lambda: hole_of(e, D).get('owned') if D in doors(e) else None, 15)
    check(D in doors(e) and hole_of(e, D).get('owned'), 'opened again, the door still has its own hole')
    cam(e, **CAM)
    e.settle(8)
    print(e.shot('f0_reopened'))
    bsp = G.draft_build(e, F, check)
    if bsp:
        data = open(bsp, 'rb').read().lower()
        check(DOOR.encode() in data and b'prop_door_rotating' in data, 'the door is in the BSP as a door that opens')
finally:
    e.stop()
F.finish()
