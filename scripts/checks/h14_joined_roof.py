"""One roof over a house of two joined rooms, through real input on the sbhouse test map:
- a T (a narrow room against the middle of a long one), both rooms bare: one click of «Крыша» covers both;
- a T whose stem is wider than the crossbar is deep, the crossbar roofed alone first: drawing the stem on
  and clicking it grows the crossbar's roof over both, in one undo step (the stem then runs through);
- an L whose first room was roofed alone first: the same.
Each roof is judged by its brushes as they stand, column by column over the plan: no roof brush comes
down into a room, the slopes cover the whole eave outline once (no hole seen from above, no slope under
another poking through), the surface has no step, and the eave line runs on unbroken round the house.
Save and reopen keeps it all.
usage: h14_joined_roof.py [scale]; leaves maps/h14_<scale>.vmf for h_vbsp.py"""
import math, re, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *  # noqa: E402,F403
from onground import stands  # noqa: E402

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h14_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def roofs():
    return [p for p in info()['parts'] if p['kind'] == 'roof']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 4}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def walls():
    return [(p['a'], p['b']) for p in info()['parts'] if p['kind'] == 'wall']


def room(a, b):
    """A room dragged from corner a to corner b. Under a busy machine a press can come too late to start a
    drag and the tool takes it for the first click of a chain: then the chain is dropped and the drag made
    again, slower."""
    for slow in (1, 3):
        n0, u0 = len(walls()), undo_len()
        pa, pb = px((a[0], a[1], 0), (b[0], b[1], 0))
        ed.inp({'move': px((-260, 1400, 0))[0]}, {'wait': 3 * slow}, frames=3)
        ed.inp({'move': pa}, {'wait': 2 * slow}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14 * slow}}, {'wait': 2 * slow}, {'release': 'left'}, frames=8)
        ed.settle(6)
        if len(walls()) >= n0 + 3:
            return
        print(f'   the drag {a} -> {b} drew no room ({len(walls()) - n0} walls): again, slower')
        ed.key('Escape', frames=6)
        while undo_len() > u0:
            ctrl('z')


def hover(p):
    ed.inp({'move': p}, {'wait': 5}, frames=5)
    return info()


def corners(poly):
    return sorted((round(q[0]), round(q[1])) for q in poly)


def undo_len():
    return len(ed.call(cmd='history')['undo'])


def roof_tool():
    ed.click('seg:Крыша')
    ed.click('build:roof:0')


def room_tool():
    ed.click('seg:Комната')


def planes(solid):
    text = ed.call(cmd='brush', op='text', brush=solid)['text']
    return [[[float(x) for x in q.split()] for q in re.findall(r'\(([^)]+)\)', pl)] for pl in re.findall(r'"plane"\s*"([^"]+)"', text)]


def span(b, x, y):
    """Where the vertical line through (x, y) is inside brush b, and whether b has a flat underside (a gable
    fill standing on the wall tops). Side points wind so that (p2 - p0) × (p1 - p0) points out."""
    lo, hi, flat_under = -1e9, 1e9, False
    for p0, p1, p2 in b:
        a = [p2[k] - p0[k] for k in range(3)]
        c = [p1[k] - p0[k] for k in range(3)]
        n = [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]]
        rhs = n[0] * (p0[0] - x) + n[1] * (p0[1] - y) + n[2] * p0[2]
        if abs(n[2]) < 1e-9:
            if rhs < -1e-6:
                return None
        elif n[2] > 0:
            hi = min(hi, rhs / n[2])
        else:
            lo = max(lo, rhs / n[2])
            flat_under |= abs(n[0]) < 1e-9 and abs(n[1]) < 1e-9
    return (lo, hi) if hi - lo > 1e-3 else None


def inside(poly, q):
    c = False
    n = len(poly)
    for i in range(n):
        a, b = poly[i], poly[(i + 1) % n]
        if (a[1] > q[1]) != (b[1] > q[1]) and q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]):
            c = not c
    return c


def offset(poly, d):
    """A counter-clockwise outline of right angles pushed out by d: every side moves d along its outward normal."""
    n = len(poly)
    out = []
    for i in range(n):
        a, b, c = poly[i - 1], poly[i], poly[(i + 1) % n]
        e1 = [b[0] - a[0], b[1] - a[1]]
        e2 = [c[0] - b[0], c[1] - b[1]]
        l1, l2 = math.hypot(*e1), math.hypot(*e2)
        n1 = [e1[1] / l1, -e1[0] / l1]
        n2 = [e2[1] / l2, -e2[0] / l2]
        out.append((b[0] + d * (n1[0] + n2[0]), b[1] + d * (n1[1] + n2[1])))
    return out


def judge(r, label, wt, over):
    """The roof's brushes column by column over its plan."""
    bs = [planes(s) for s in r['solids']]
    zb, poly = r['z'], r['poly']
    tan = 0.0 if r['shape'] == 'flat' else math.tan(math.radians(r.get('pitch', 35)))
    xs = [q[0] for q in poly]
    ys = [q[1] for q in poly]
    reach = wt / 2 + over
    # the eave outline is the walls' centreline pushed out by half a wall and the overhang
    eave_in, eave_out = offset(poly, reach - 1.5), offset(poly, reach + 1.5)
    low, holes, twice, outside, cols = [], [], [], [], 0
    top = {}
    step = 6.0
    x = min(xs) - reach - 12 + 0.37
    while x < max(xs) + reach + 12:
        y = min(ys) - reach - 12 + 0.29
        while y < max(ys) + reach + 12:
            q = (x, y)
            sp = [s for s in (span(b, x, y) for b in bs) if s]
            ins = inside(poly, q)
            under_eave = inside(eave_in, q)
            past_eave = not inside(eave_out, q)
            if past_eave and sp:
                outside.append(q)
            if ins:
                cols += 1
                if any(s[0] < zb - 0.01 for s in sp):
                    low.append(q)
            if under_eave:
                if not sp:
                    holes.append(q)
                else:
                    # every span stacked over another one is a slope under the surface
                    ss = sorted(sp)
                    for a, b in zip(ss, ss[1:]):
                        if b[0] > a[1] + 0.1:
                            twice.append(q)
                            break
                    top[(round(x / step), round(y / step))] = max(s[1] for s in sp)
            y += step
        x += step
    steps = []
    for (i, j), z in top.items():
        for di, dj in ((1, 0), (0, 1)):
            z2 = top.get((i + di, j + dj))
            if z2 is not None and abs(z2 - z) > step * tan + 0.6:
                steps.append(((i * step, j * step), round(z, 1), round(z2, 1)))
    check(cols > 500 and not low, f'{label}: no roof brush comes down into the rooms: {cols} columns, low at {low[:3]}')
    check(not holes, f'{label}: no hole seen from above, the eaves all round: {len(holes)} {holes[:3]}')
    check(not twice, f'{label}: one slope over each spot, none under another: {len(twice)} {twice[:3]}')
    check(not steps, f'{label}: the surface meets itself without a step: {steps[:3]}')
    check(not outside, f'{label}: nothing out past the eave line: {outside[:3]}')
    return top


# a narrow room against the middle of a long one
T1_BAR = ((-640, -256), (-128, 0))
T1_STEM = ((-480, 0), (-288, 256))
T1 = [(-640, -256), (-128, -256), (-128, 0), (-288, 0), (-288, 256), (-480, 256), (-480, 0), (-640, 0)]
# a stem wider than the crossbar is deep, drawn on after the crossbar got its roof
T2_STEM = ((-544, 832), (-224, 1152))
T2_BAR = ((-640, 640), (-128, 832))
T2 = [(-640, 640), (-128, 640), (-128, 832), (-224, 832), (-224, 1152), (-544, 1152), (-544, 832), (-640, 832)]
# an L whose first room was roofed alone first
L3_A = ((128, -256), (512, 0))
L3_B = ((128, 0), (320, 320))
L3 = [(128, -256), (512, -256), (512, 0), (320, 0), (320, 320), (128, 320)]


def mid(r, dx=0, dy=0):
    return px(((r[0][0] + r[1][0]) / 2 + dx, (r[0][1] + r[1][1]) / 2 + dy, 0))[0]


def roof_on(outline):
    return [r for r in roofs() if corners(r['poly']) == sorted(outline)]


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    room_tool()
    ed.click('build:room_ceiling')
    cam([-100, -700, 1900], [62, 90])
    for a, b in (T1_BAR, T1_STEM, T2_BAR, L3_A):
        room(a, b)
    ws = [p for p in info()['parts'] if p['kind'] == 'wall']
    check(len(ws) >= 14, f'four rooms drawn: {len(ws)} walls')
    wt = max(p['t'] for p in ws)
    cam([-100, -1500, 1000], [40, 90])

    roof_tool()
    # 1. the bare T: one click
    i = hover(mid(T1_BAR, 120))
    check(i['error'] is None and i['fill'] is not None, f'the T offers a roof: {i["hint"]} / {i["error"]}')
    ed.shot('1_ghost_t')
    n0 = undo_len()
    click(mid(T1_BAR, 120))
    t1 = roof_on(T1)
    check(len(t1) == 1 and undo_len() == n0 + 1, f'one roof over both rooms of the T: {[corners(r["poly"]) for r in roofs()]}')
    i = hover(mid(T1_STEM, 0, 40))
    check('уже есть крыша' in (i['error'] or ''), f'the stem is under it already: {i["error"]}')

    # 2. and 3. a room roofed alone, then its neighbour drawn on
    cam([-100, -700, 1900], [62, 90])
    click(mid(T2_BAR, 150))
    click(mid(L3_A))
    alone = sorted(corners(r['poly']) for r in roofs() if len(r['poly']) == 4)
    check(len(alone) == 2, f'the crossbar and the L\'s first room roofed alone: {alone}')
    room_tool()
    # straight down: a roof under the cursor stands right over the ground point it hides
    cam([-100, 400, 2600], [89, 90])
    for a, b in (T2_STEM, L3_B):
        room(a, b)
    ws = [(p['a'], p['b']) for p in info()['parts'] if p['kind'] == 'wall']
    ed.shot('1b_rooms_added')
    check(any(a == [-544.0, 1152.0] or b == [-544.0, 1152.0] for a, b in ws) and any(a == [320.0, 320.0] or b == [320.0, 320.0] for a, b in ws), f'the stem and the L\'s second room drawn on: {len(ws)} walls')
    roof_tool()
    cam([-100, -700, 1900], [62, 90])
    before = len(roofs())
    i = hover(mid(T2_STEM))
    check(i['error'] is None and i['fill'] is not None, f'the stem offers a roof: {i["hint"]} / {i["error"]}')
    n1 = undo_len()
    click(mid(T2_STEM))
    t2 = roof_on(T2)
    check(len(t2) == 1 and len(roofs()) == before and undo_len() == n1 + 1, f'the crossbar\'s roof grows over the stem, in one step: {len(roofs())} roofs, {[corners(r["poly"]) for r in roofs()]}')
    ctrl('z')
    check(len(roof_on(T2)) == 0 and len(roofs()) == before and any(corners(r['poly']) == sorted([(-640, 640), (-128, 640), (-128, 832), (-640, 832)]) for r in roofs()), 'Ctrl+Z gives the crossbar its own roof back')
    ctrl('y')
    check(len(roof_on(T2)) == 1, 'Ctrl+Y grows it again')
    click(mid(L3_B, 0, 40))
    l3 = roof_on(L3)
    check(len(l3) == 1 and len(roofs()) == before, f'the L\'s roof grows over the room drawn on: {[corners(r["poly"]) for r in roofs()]}')

    tops = {}
    for name, outline in (('T', T1), ('wide T', T2), ('L', L3)):
        r = roof_on(outline)
        if r:
            r = r[0]
            check(r['shape'] == 'gable' and r['stop'] == [], f'{name}: a gable, no edge stopped short: {r["shape"]} {r["stop"]}')
            tops[name] = judge(r, name, wt, 16)

    cam([-1150, -900, 160], [6, 40])
    ed.shot('2_t_low_sw')
    cam([-384, 470, 330], [16, 270])
    ed.shot('3_t_valleys_from_stem')
    cam([-900, 1500, 300], [12, -45])
    ed.shot('4_wide_t_nw')
    cam([-384, 1400, 900], [45, 270])
    ed.shot('5_wide_t_above')
    cam([700, 600, 260], [10, 225])
    ed.shot('6_l_ne')
    cam([-384, -128, 30], [-30, 90])
    ed.shot('7_t_inside_up')

    stands(ed, check, 'before saving')
    keep = sorted((r['shape'], str(corners(r['poly'])), r['brushes']) for r in roofs())
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    again = sorted((r['shape'], str(corners(r['poly'])), r['brushes']) for r in roofs())
    check(again == keep, f'after reopening the same {len(again)} roofs')
    for name, outline in (('T', T1), ('wide T', T2), ('L', L3)):
        r = roof_on(outline)
        if r and name in tops:
            t2 = judge(r[0], name + ' reopened', wt, 16)
            check(all(abs(t2.get(k, -1e9) - z) < 0.01 for k, z in tops[name].items()), f'{name} reopened: the surface is where it was')
    stands(ed, check, 'after reopening')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
