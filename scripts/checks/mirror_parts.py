"""A house made with «Строить» mirrored with «Расставить», through input, on a map from «Новая карта».
The house: a room with floor and ceiling, a door with its leaf and a window, a gable roof, a stair rising
through the ceiling (a stairwell in it), and inside a loft block with a ladder, a lift with its two
buttons and a drawbridge.
- a double click takes the house, «Расставить» → «Зеркально вдоль X» mirrors it in one undo step;
- every part is still a part: its brushes stand where the mirror puts the old ones, its recipe says the
  same (a wall walked the other way, its openings counted from the other end, the leaf turned round), and
  what the next build edit would write from the recipe is exactly what stands;
- the door leaf hangs on the mirrored side, the ladder and its step-offs, the lift with its buttons and
  the bridge are mirrored, the lift still goes up, the bridge's free end still rises, mirrored;
- a real edit afterwards (the south wall's top grip dragged up) rebuilds the walls from the recipes: the
  door gap stays where the mirror put it, the outside material stays outside, the leaf stays put;
- one brush of a wall mirrored alone: the wall becomes plain blocks and the card and the answer say so;
- save → reopen keeps all of it; a draft build has the mirrored door leaf, ladder and lift.
Usage: mirror_parts.py [scale]
Own sandbox scratchpad/sbmirror, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import glob, json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbmirror'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfmirror.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'mirror{int(scale * 100)}'
for d in ('maps', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

SF_REV, SF_X, SF_Y = 2, 64, 128


def wait(cond, limit=20, step=0.3):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def px(p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=12)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def binfo():
    return ed.call(cmd='brush', op='info')


def hinfo():
    return ed.call(cmd='house', op='info')


def parts():
    return hinfo()['parts']


def head(i):
    return {k: v for k, v in ed.call(cmd='io', op='get', ent=i)['kv']}


def owner(brush):
    return ed.call(cmd='mech', op='owner', brush=brush)


def links(i):
    return ed.call(cmd='mech', op='links', ent=i)


def ents(cls):
    return [x['id'] for x in ed.call(cmd='list', **{'class': cls}, limit=200)['entities']]


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def vec(s):
    return [float(x) for x in s.split()]


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    i = binfo()['ids'][0]
    ed.key('Escape', frames=4)
    return i


def corners(solids):
    out = []
    for s in solids:
        out += [tuple(round(c, 1) for c in p) for p in ed.call(cmd='brush', op='corners', brush=s)['corners']]
    return sorted(set(out))


def box(b):
    c = ed.call(cmd='brush', op='corners', brush=b)['corners']
    return [[min(p[k] for p in c) for k in range(3)], [max(p[k] for p in c) for k in range(3)]]


def close(a, b, tol=0.6):
    return len(a) == len(b) and all(abs(x - y) <= tol for x, y in zip(a, b))


def same_pts(a, b, tol=0.15):
    """Two corner lists as the same set of points."""
    a, b = sorted(set(a)), sorted(set(b))
    if len(a) != len(b):
        return False
    left = list(b)
    for p in a:
        m = next((q for q in left if all(abs(p[k] - q[k]) <= tol for k in range(3))), None)
        if m is None:
            return False
        left.remove(m)
    return True


def turn(p, o, axis, deg):
    """mech::turn: Source point p about o on axis (1 X, 2 Y) by deg."""
    s, c = math.sin(math.radians(deg)), math.cos(math.radians(deg))
    d = [p[k] - o[k] for k in range(3)]
    if axis == 1:
        r = [d[0], d[1] * c - d[2] * s, d[1] * s + d[2] * c]
    else:
        r = [d[0] * c + d[2] * s, d[1], -d[0] * s + d[2] * c]
    return [o[k] + r[k] for k in range(3)]


def bridge_end(k, p):
    deg = float(k.get('distance', 90)) * (-1 if int(k.get('spawnflags', 0)) & SF_REV else 1)
    axis = 1 if int(k.get('spawnflags', 0)) & SF_X else 2
    return turn(p, vec(k['origin']), axis, deg)


# double clicks split by a slow frame; at least one must take the house by itself
SPLIT, PICKS = [], [0]


def pick_house():
    """A double click on the west wall takes the whole house."""
    ed.call(cmd='tool', name='select')
    ed.key('Escape', frames=4)
    cam([-40, -620, F + 380], [32, 90])
    q = px((-128, -40, F + 70))
    # the gap by the clock: three frames on an editor drawing a few frames a second are past a double click
    ed.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'sleep': 120}, {'click': 'left'}, frames=10)
    PICKS[0] += 1
    if len(binfo()['ids']) < 4:
        # a busy machine can stretch the two clicks past a double click: Ctrl+click takes the house too
        SPLIT.append(len(SPLIT))
        print('   the double click took', binfo()['ids'], '- Ctrl+click')
        ed.inp({'move': q}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    return binfo()


def mirror_x():
    ed.wait_rect('bar:arrange')
    ed.click('bar:arrange', frames=6)
    ed.wait_rect('arrange:sel.mirror_x')
    print(ed.shot('menu_mirror'))
    ed.click('arrange:sel.mirror_x', frames=12)


def planes(solid):
    """A brush as its sides' three plane points."""
    text = ed.call(cmd='brush', op='text', brush=solid)['text']
    return [[[float(x) for x in q.split()] for q in re.findall(r'\(([^)]+)\)', pl)] for pl in re.findall(r'"plane"\s*"([^"]+)"', text)]


def column(brushes, x, y):
    """Where the vertical line through (x, y) is inside the brushes: merged (bottom, top) spans. The side
    points wind so that (p2 - p0) × (p1 - p0) points out."""
    spans = []
    for b in brushes:
        lo, hi, out = -1e9, 1e9, False
        for p0, p1, p2 in b:
            a = [p2[k] - p0[k] for k in range(3)]
            c = [p1[k] - p0[k] for k in range(3)]
            n = [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]]
            rhs = n[0] * (p0[0] - x) + n[1] * (p0[1] - y) + n[2] * p0[2]
            if abs(n[2]) < 1e-9:
                if rhs < -1e-6:
                    out = True
                    break
            elif n[2] > 0:
                hi = min(hi, rhs / n[2])
            else:
                lo = max(lo, rhs / n[2])
        if not out and hi - lo > 1e-3:
            spans.append((lo, hi))
    spans.sort()
    merged = []
    for s in spans:
        if merged and s[0] <= merged[-1][1] + 0.01:
            merged[-1] = (merged[-1][0], max(merged[-1][1], s[1]))
        else:
            merged.append(s)
    return merged


def rebuilt_matches(label):
    """What the next build edit would write fills exactly what stands, for every part (sampled every 4 units
    in plan; a slab with a hole may be cut into other pieces)."""
    pre = {x['ent']: x['brushes'] for x in ed.call(cmd='house', op='rebuild_preview')['parts']}
    bad, n = [], 0
    for p in parts():
        now = [planes(s) for s in p['solids']]
        cs = corners(p['solids'])
        x0, x1 = min(q[0] for q in cs), max(q[0] for q in cs)
        y0, y1 = min(q[1] for q in cs), max(q[1] for q in cs)
        x = x0 - 2.63
        while x < x1 + 3 and (p['kind'], p['ent']) not in bad:
            y = y0 - 2.71
            while y < y1 + 3:
                a, b = column(now, x, y), column(pre.get(p['ent'], []), x, y)
                n += 1
                if len(a) != len(b) or any(abs(u[0] - v[0]) > 0.05 or abs(u[1] - v[1]) > 0.05 for u, v in zip(a, b)):
                    bad.append((p['kind'], p['ent'], round(x, 1), round(y, 1), a, b))
                    break
                y += 4
            x += 4
    check(not bad and pre, f'{label}: every part rebuilt from its recipe fills exactly what stands now: {len(pre)} parts, {n} columns, differ {bad[:3]}')


def gap_at(wall, p):
    """No brush of the wall holds point p."""
    for s in wall['solids']:
        lo, hi = box(s)
        if all(lo[k] + 0.5 < p[k] < hi[k] - 0.5 for k in range(3)):
            return False
    return True


def outer_material(wall, y_out):
    """Materials of the faces of the wall lying on the plane y = y_out."""
    mats = set()
    for s in wall['solids']:
        text = ed.call(cmd='brush', op='text', brush=s)['text']
        for plane, mat in re.findall(r'"plane"\s*"([^"]+)"[^}]*?"material"\s*"([^"]+)"', text, re.S):
            pts = [[float(x) for x in q.split()] for q in re.findall(r'\(([^)]+)\)', plane)]
            if all(abs(q[1] - y_out) < 0.01 for q in pts):
                mats.add(mat.upper())
    return mats


def bsp_ents(text):
    return [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Зеркало'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        ed.call(cmd='move', ids=[s['id']], to=[-700, -700, ground_z(-700, -700) + 8])
    ed.key('Escape')

    # the house
    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    ed.call(cmd='house', op='settings', plinth=False)
    ed.call(cmd='house', op='room', a=[-128, -128], b=[128, 128])
    ws = [p for p in parts() if p['kind'] == 'wall']
    south = next(w for w in ws if w['a'][1] == w['b'][1] == -128)
    east = next(w for w in ws if w['a'][0] == w['b'][0] == 128)
    ed.call(cmd='house', op='opening', ent=south['ent'], u=64, kind='door', leaf=True)
    # walls are written again with their neighbours: ids change
    east = next(w for w in parts() if w['kind'] == 'wall' and w['a'][0] == w['b'][0] == 128)
    ed.call(cmd='house', op='opening', ent=east['ent'], u=80, kind='window')
    ws = [p for p in parts() if p['kind'] == 'wall']
    F = ws[0]['base']
    T = ws[0]['t']
    fl = [p for p in parts() if p['kind'] == 'floor']
    if fl:
        F = max(F, fl[0]['z'][1])
    ed.call(cmd='house', op='stair', a=[-100, -20], b=[20, -20], w=40)
    ed.call(cmd='house', op='roof', at=[0, 0], kind='gable', idx=0)
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    loft = new_box([40, 40, F], [104, 104, F + 96])
    plat = new_box([-100, 40, F], [-52, 88, F + 8])
    ed.call(cmd='mech', op='make', kind='lift', ids=[plat])
    plat = binfo()['ids'][0]
    lift = owner(plat)['id']
    ed.key('Escape')
    bb = new_box([10, -110, F], [106, -94, F + 8])
    ed.call(cmd='mech', op='make', kind='bridge', ids=[bb])
    bb = binfo()['ids'][0]
    bridge = owner(bb)['id']
    ed.key('Escape')
    # the ladder up the loft's south face, dragged in its tool
    ed.call(cmd='tool', name='ladder')
    time.sleep(1.0)
    # from inside the room, facing the loft
    cam([72, -100, F + 56], [8, 90])
    pa, pb = px((72, 40, F + 4)), px((72, 40, F + 92))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, {'release': 'left'}, frames=12)
    ed.call(cmd='tool', name='select')
    ed.key('Escape')
    lad = ents('func_useableladder')
    kinds = sorted(p['kind'] for p in parts())
    check(len(lad) == 1 and kinds.count('wall') == 4 and 'roof' in kinds and 'stair' in kinds and 'ceiling' in kinds and lift and bridge,
          f'the house is built: {kinds}, ladder {lad}, lift {lift}, bridge {bridge}')
    ceil = next((p for p in parts() if p['kind'] == 'ceiling'), {})
    check(bool(ceil.get('holes')), f'the stair rises through a stairwell in the ceiling: {ceil.get("holes")}')
    lad = lad[0] if lad else None
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'saved before the mirror')
    cam([0, -700, F + 420], [30, 90])
    print(ed.shot('0_house'))

    # before
    P0 = parts()
    C0 = {p['ent']: corners(p['solids']) for p in P0}
    leaves0 = hinfo()['leaves']
    lk0 = head(lad)
    dis0 = sorted(vec(head(d)['origin']) for d in ents('info_ladder_dismount'))
    lift0, bridge0 = head(lift), head(bridge)
    btn0 = sorted(r['from'] for r in links(lift)['incoming'])
    bmid0 = [(bb_lo + bb_hi) / 2 for bb_lo, bb_hi in zip(*box(bb))]
    bend0 = bridge_end(bridge0, bmid0)
    check(bend0[2] > bmid0[2] + 30, f'the bridge\'s free end rises: {bmid0} -> {bend0}')

    # 1. the house picked and mirrored along X
    i = pick_house()
    part_solids = {s for p in P0 for s in p['solids']}
    check(part_solids <= set(i['ids']), f'the double click takes every part of the house: {len(part_solids & set(i["ids"]))} of {len(part_solids)}')
    carried, cs = set(i['carried_ids']), set(i['carried_solid_ids'])
    check(lad in carried and all(l['id'] in carried for l in leaves0) and {plat, bb, loft} <= cs | set(i['ids']),
          f'the ladder, the door leaf, the loft, the lift and the bridge go along: {sorted(carried)} {sorted(cs)}')
    lo, hi = i['bounds']
    c = round((lo[0] + hi[0]) / 2 * 2) / 2
    M = lambda p: (round(2 * c - p[0], 1), p[1], p[2])  # noqa: E731
    n0 = undo_len()
    mirror_x()
    r = binfo()
    check(undo_len() == n0 + 1, f'one undo step: {undo_len() - n0}')
    check(r.get('released', 0) == 0 and not ed.rect('brush:released'), f'nothing became plain blocks: {r.get("released")}')
    P1 = parts()
    check(sorted(p['kind'] for p in P1) == sorted(p['kind'] for p in P0), f'every part is still a part: {sorted(p["kind"] for p in P1)}')
    C1 = {p['ent']: corners(p['solids']) for p in P1}
    unmatched = []
    for p in P0:
        want = sorted(tuple(round(v, 1) for v in M(q)) for q in C0[p['ent']])
        if not any(q['kind'] == p['kind'] and same_pts(C1[q['ent']], want) for q in P1):
            unmatched.append(p['kind'])
    check(not unmatched, f'every part stands where the mirror puts it: off {unmatched}')
    # the recipes
    S1 = next((w for w in P1 if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128), None)
    L = 256
    check(S1 is not None and close(S1['a'], M(south['b'] + [0])[:2]) and close(S1['b'], M(south['a'] + [0])[:2]),
          f'the south wall is walked the other way, inside still on its left: {south["a"]}->{south["b"]} became {S1 and (S1["a"], S1["b"])}')
    door1 = next((o for o in (S1 or {}).get('ops', []) if o['kind'] == 'door'), {})
    check(abs(door1.get('at', 0) - (L - 64)) < 0.01 and door1.get('leaf') and door1.get('flip'), f'its door counted from the other end, the leaf turned round: {door1}')
    E1 = next((w for w in P1 if w['kind'] == 'wall' and w['a'][0] == w['b'][0] == 2 * c - 128), None)
    win1 = next((o for o in (E1 or {}).get('ops', []) if o['kind'] == 'window'), {})
    check(E1 is not None and abs(win1.get('at', 0) - (L - 80)) < 0.01 and not win1.get('flip'), f'the window on the mirrored east wall: {win1}')
    st0 = next(p for p in P0 if p['kind'] == 'stair')
    st1 = next((p for p in P1 if p['kind'] == 'stair'), {})
    check(close(st1.get('a', []), M(st0['a'] + [0])[:2]) and close(st1.get('b', []), M(st0['b'] + [0])[:2]), f'the stair runs the mirrored way: {st0["a"]}->{st0["b"]} became {st1.get("a")}->{st1.get("b")}')
    rf0 = next(p for p in P0 if p['kind'] == 'roof')
    rf1 = next((p for p in P1 if p['kind'] == 'roof'), {})
    check(sorted(tuple(M(q + [0])[:2]) for q in rf0['poly']) == sorted(tuple(q) for q in rf1.get('poly', [])) and rf1.get('shape') == 'gable',
          f'the roof over the mirrored walls: {rf1.get("poly")} side {rf1.get("side")}')
    rebuilt_matches('after the mirror')

    # the things in it
    leaves1 = hinfo()['leaves']
    h0, h1 = vec(leaves0[0]['origin']), vec(leaves1[0]['origin']) if leaves1 else [0, 0, 0]
    check(len(leaves1) == 1 and abs(h1[0] - (2 * c - h0[0])) < 0.6 and abs(h1[1] - h0[1]) < 4 and abs(h1[2] - h0[2]) < 0.01,
          f'the door leaf hangs on the mirrored side: hinge {h0} -> {h1}, want x {2 * c - h0[0]}')
    y0, y1 = vec(leaves0[0]['angles'])[1], vec(leaves1[0]['angles'])[1] if leaves1 else 0
    check(abs(((y1 - y0) % 360) - 180) < 0.01, f'turned round: yaw {y0} -> {y1}')
    lk1 = head(lad)
    check(close(vec(lk1['point0']), M(vec(lk0['point0']))) and close(vec(lk1['point1']), M(vec(lk0['point1']))), f'the ladder climbs the mirrored side: {lk0["point0"]} -> {lk1["point0"]}')
    dis1 = sorted(vec(head(d)['origin']) for d in ents('info_ladder_dismount'))
    check(all(close(a, b) for a, b in zip(sorted(list(M(p)) for p in dis0), dis1)), f'its step-offs too: {dis1}')
    lift1 = head(lift)
    check(lift1.get('movedir') == lift0.get('movedir') == '-90 0 0' and lift1.get('lip') == lift0.get('lip'), f'the lift still goes up the same way: {lift1.get("movedir")} lip {lift1.get("lip")}')
    check(sorted(r['from'] for r in links(lift)['incoming']) == btn0, 'both buttons still send it')
    plat_box = box(plat)
    check(close(plat_box[0], [2 * c - (-52), 40, F]) and close(plat_box[1], [2 * c - (-100), 88, F + 8]), f'the lift platform stands mirrored: {plat_box}')
    bridge1 = head(bridge)
    bmid1 = [(a + b) / 2 for a, b in zip(*box(bb))]
    bend1 = bridge_end(bridge1, bmid1)
    check(close(bmid1, list(M(bmid0))) and close(bend1, list(M(bend0)), 1.0), f'the bridge rises its free end, mirrored: {bend0} -> {bend1}, want {M(bend0)}')
    cam([2 * c, -700, F + 420], [30, 90])
    print(ed.shot('1_mirrored'))
    cam([2 * c - 60, -40, F + 60], [10, 60])
    print(ed.shot('1b_inside'))
    ctrl('z')
    check(same_pts(corners(next(p for p in parts() if p['kind'] == 'roof')['solids']), C0[rf0['ent']]) and close(vec(head(lad)['point0']), vec(lk0['point0'])), 'Ctrl+Z puts the house back')
    ctrl('y')
    check(undo_len() == n0 + 1 and len(parts()) == len(P1), 'Ctrl+Y mirrors it again')

    # 2. the next edit by hand rebuilds from the mirrored recipes: the south wall's top grip
    S1 = next(w for w in parts() if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128)
    door_x = 2 * c - (-64)
    # a pier away from the door
    pier = max(S1['solids'], key=lambda s: abs((box(s)[0][0] + box(s)[1][0]) / 2 - door_x))
    ed.key('Escape')
    ed.call(cmd='brush', op='select', brush=pier)
    cam([2 * c + 60, -620, F + 200], [14, 95])
    v = ed.ui().get('view_rect')
    ed.inp({'move': [v[0] + 40, v[3] - 40]}, {'wait': 3}, frames=6)
    gr = {k: r for k, r in (ed.ui().get('rects') or {}).items() if k.startswith('grip:')}
    pb = box(pier)
    top_px = px(((pb[0][0] + pb[1][0]) / 2, -128, S1['top']))
    ctr = lambda r: [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]  # noqa: E731
    top = min(gr, key=lambda k: (ctr(gr[k])[0] - top_px[0]) ** 2 + (ctr(gr[k])[1] - top_px[1]) ** 2) if gr else None
    n1 = undo_len()
    if top:
        t = ctr(gr[top])
        ed.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] - 50], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=12)
        ed.settle(8)
    S2 = next((w for w in parts() if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128), {})
    check(top and S2.get('top', 0) > S1['top'] + 1 and undo_len() == n1 + 1, f'the top grip makes the south wall taller through its recipe: {S1["top"]} -> {S2.get("top")}')
    zd = F + 40
    check(S2 and gap_at(S2, (door_x, -128, zd)) and not gap_at(S2, (-64, -128, zd)) if abs(2 * c) > 1 else S2 and gap_at(S2, (door_x, -128, zd)),
          f'rebuilt, the door gap is where the mirror put it: x {door_x}')
    mats = S2.get('mats', ['?'])
    om = outer_material(S2, -128 - T / 2)
    check(om == {mats[0].upper()}, f'and the outside material is still outside: {om} want {mats[0]}')
    leaves2 = hinfo()['leaves']
    check(len(leaves2) == 1 and close(vec(leaves2[0]['origin'])[:2], h1[:2], 0.01), f'the leaf stays where the mirror hung it: {leaves2}')
    rebuilt_matches('after the edit')
    print(ed.shot('2_wall_taller'))
    ctrl('z')

    # 3. one brush of a wall mirrored alone: the wall becomes plain blocks, said plainly
    ed.key('Escape')
    cam([2 * c + 60, -620, F + 200], [14, 95])
    S1 = next(w for w in parts() if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128)
    pier = max(S1['solids'], key=lambda s: abs((box(s)[0][0] + box(s)[1][0]) / 2 - door_x))
    pb = box(pier)
    # near the pier's outer end and top, away from the icons of the things inside
    outer_x = pb[0][0] + 12 if abs(pb[0][0] - (2 * c - 128)) < abs(pb[1][0] - (2 * c - 128)) else pb[1][0] - 12
    q = px((outer_x, pb[0][1], pb[1][2] - 16))
    ed.inp({'move': q}, {'wait': 3}, {'click': 'left'}, frames=10)
    r = binfo()
    check(r['ids'] == [pier], f'a click picks one brush of the wall: {r["ids"]}')
    nw = len([p for p in parts() if p['kind'] == 'wall'])
    n2 = undo_len()
    mirror_x()
    check(undo_len() == n2 + 1, 'one undo step')
    r = binfo()
    check(len([p for p in parts() if p['kind'] == 'wall']) == nw - 1 and r.get('released') == 1, f'that wall became plain blocks: {r.get("released")}')
    check(wait(lambda: ed.rect('brush:released'), 5), 'the card says so')
    print(ed.shot('3_released'))
    if undo_len() == n2 + 1:
        ctrl('z')
    check(len([p for p in parts() if p['kind'] == 'wall']) == nw and undo_len() == n2, 'Ctrl+Z gives the wall back')

    # 4. save, reopen, build
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    text = open(path, encoding='utf-8').read()
    check(re.search(r'o=door,192,[^ "|]*,2', text) is not None, 'the file keeps the turned-round leaf in the wall\'s recipe')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    P3 = parts()
    check(sorted(p['kind'] for p in P3) == sorted(p['kind'] for p in P0), f'reopened: every part is a part: {len(P3)}')
    S3 = next((w for w in P3 if w['kind'] == 'wall' and w['a'][1] == w['b'][1] == -128), {})
    d3 = next((o for o in S3.get('ops', []) if o['kind'] == 'door'), {})
    check(d3.get('flip') and abs(d3.get('at', 0) - (L - 64)) < 0.01, f'reopened: the door\'s leaf still turned round: {d3}')
    rebuilt_matches('reopened')
    check(close(vec(head(lad)['point0']), vec(lk1['point0'])) and close(vec(hinfo()['leaves'][0]['origin'])[:2], h1[:2], 0.01), 'reopened: the ladder and the leaf where the mirror put them')
    ed.click('tool:Собрать', frames=10)
    wait(lambda: ed.rect('build:go'), 20)
    ed.click('build:mode:draft')
    ed.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 300:
        job = ed.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job.get("exit"), job.get("error"))}')
    bsps = sorted(glob.glob(W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bool(bsps), 'a BSP came out')
    if bsps:
        bt = B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace').replace('\x1b', ',')
        es = bsp_ents(bt)
        dr = [e for e in es if e.get('classname') == 'prop_door_rotating']
        check(dr and close(vec(dr[0]['origin'])[:2], h1[:2], 0.6), f'BSP: the door leaf hangs mirrored: {[e.get("origin") for e in dr]}')
        ld = [e for e in es if e.get('classname') == 'func_useableladder']
        check(ld and close(vec(ld[0]['point0']), vec(lk1['point0'])), f'BSP: the ladder: {[e.get("point0") for e in ld]}')
        lf = [e for e in es if e.get('classname') == 'func_door' and e.get('model', '').startswith('*')]
        check(lf and lf[0].get('movedir') == '-90 0 0', f'BSP: the lift goes up: {[e.get("movedir") for e in lf]}')
    check(PICKS[0] > len(SPLIT), f'the double click alone took the house in {PICKS[0] - len(SPLIT)} of {PICKS[0]} picks')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
