"""Fine steps by default, through real input. With a map that has no step stored: a block dragged by the move arrow,
its top pulled by the face grip, a corner raised in «Вершины» and the arrow keys all go by whole units (a 7-unit
drag gives 7, not 0 or 16); a block standing off whole units keeps its half unit when selected and nudged. A side
pulled through the opposite one and a corner pushed into the block are refused, the block stays as it was and the
status line says what did not happen, why and what to do. Then a step of 16 chosen with ] moves by 16, Ctrl+arrow
still by 1; save, restart: the block is where it was and the chosen 16 is still the step.
usage: step_one.py [scale]   (SB8_DIR / SB8_PORT pick the sandbox; it needs a project with no step stored)"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 'step_one_' + scale.replace('.', '')
ENV = {'WF_SCALE': scale, 'WF_WINDOW': '1280x800'}
# close enough that a few units are many pixels at any UI scale: a press must travel before it is a drag
CAM = dict(pos=[-8370, 11300, 800], ang=[35, 90])
# small enough to stay clear of the panels around the 3D view at 1.5
LO, HI = [-8400, 11440, 649], [-8304, 11536, 745]
# half a unit off: selecting and nudging must keep the half
OFF_LO, OFF_HI = [-8000.5, 11440, 649], [-7900.5, 11540, 700]


def until(what, f, secs=15):
    t0 = time.time()
    while time.time() - t0 < secs:
        v = f()
        if v:
            return v
        time.sleep(0.2)
    print(f'  waited {secs} s for {what}')
    return None


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def rects(e, pre):
    return {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith(pre)}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def bounds(e, sid):
    e.call(cmd='brush', op='select', brush=sid)
    lo, hi = e.call(cmd='brush', op='info').get('bounds')
    return lo, hi


def corners(e, sid):
    return sorted(tuple(c) for c in e.call(cmd='brush', op='corners', brush=sid)['corners'])


def undo_n(e):
    return len(e.call(cmd='history').get('undo') or [])


def say(e):
    u = e.ui()
    return f"{u.get('status_msg') or ''} | {u.get('toast') or ''}"


def whole(x):
    return abs(x - round(x)) < 1e-6


def near(a, b):
    """Corners of a block with a sloped side are worked out from its planes: equal up to float noise. The planes
    themselves are checked for whole numbers in the saved file."""
    if isinstance(a, list):
        return len(a) == len(b) and all(near(x, y) for x, y in zip(a, b))
    return abs(a - b) < 1e-6


def plane_numbers(sid):
    """Every number of the plane points of solid sid in the saved map."""
    import glob, re
    vmf = [p for p in glob.glob(W + '/edit/*.vmf') if not re.search(r'\.(gen|snapshot|crash|autosave)\.', os.path.basename(p))][0]
    lines = open(vmf, encoding='utf-8', errors='replace').read().splitlines()
    out, inside = [], False
    for i, ln in enumerate(lines):
        s = ln.strip()
        if s == 'solid' and i + 2 < len(lines) and lines[i + 2].strip() == f'"id" "{sid}"':
            inside = True
            continue
        if inside and s in ('solid', 'entity', 'hidden', 'editor'):
            if s != 'editor':
                break
        if inside and s.startswith('"plane"'):
            out += [float(x) for x in re.findall(r'-?\d+(?:\.\d+)?(?:e-?\d+)?', s.split('"plane"', 1)[1])]
    return out


def step_now(e):
    return (e.ui().get('viewbar') or {}).get('step')


def pick_select(e, sid):
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)
    # the weather offer comes up over the middle of the small view at 1.5 and takes the grips' presses
    if e.rect('daylight:offer_no'):
        e.click('daylight:offer_no', frames=8)


def arrow_drag(e, sid, units):
    """Drags the X arrow of the move handles so far that the pivot would go `units` along X."""
    get = lambda: until('handles', lambda: (lambda h: h if h.get('tips') and h['tips'][0] and h.get('pivot') else None)(e.ui().get('handles') or {}), 10)
    h = get()
    if not h:
        return False
    # the handles sit at the bottom of the block, under the light switch and the key list at 1.5
    frame(e, h['pivot'], 0.35, 0.4)
    h = get()
    piv = h['pivot']
    a, b = px(e, piv, (piv[0] + units, piv[1], piv[2]))
    tip = h['tips'][0]
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    e.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': end, 'frames': 14}}, {'wait': 4}, frames=4)
    print('  dragging:', (e.ui().get('handles') or {}).get('drag'), (e.ui().get('handles') or {}).get('drag_hint'))
    e.inp({'release': 'left'}, frames=10)
    e.settle(6)
    return True


def frame(e, pt, fx=0.4, fy=0.45):
    """Shifts the camera sideways and up/down so that pt lands at (fx, fy) of the 3D view. The view is much
    smaller at 1.5, and handles near its edges end up under the panel or the tool bar."""
    for _ in range(3):
        view = e.ui().get('view_rect')
        a, bx, bz = px(e, pt, (pt[0] + 10, pt[1], pt[2]), (pt[0], pt[1], pt[2] + 10))
        want = [view[0] + (view[2] - view[0]) * fx, view[1] + (view[3] - view[1]) * fy]
        ux, uz = (bx[0] - a[0]) / 10, (bz[1] - a[1]) / 10
        if not ux or not uz:
            return
        CAM['pos'][0] += (a[0] - want[0]) / ux
        CAM['pos'][2] += (a[1] - want[1]) / uz
        e.call(cmd='camera', **CAM)
        e.settle(4)
    print('  framed:', px(e, pt), e.ui().get('view_rect'))


def key(e, k, mod=None):
    if mod:
        e.inp({'key_down': mod}, {'key': k}, {'key_up': mod}, frames=6)
    else:
        e.inp({'key': k}, frames=6)
    e.settle(4)


install_copy(os.environ.get('STEP_EXE') or BUILT)
e = Ed(tag, ENV)
sid = None
final = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(8)
    check(step_now(e) == 1, f'a map with no step stored starts with a step of 1: {step_now(e)}')
    sid = e.call(cmd='brush', op='box', lo=LO, hi=HI)['created']
    off = e.call(cmd='brush', op='box', lo=OFF_LO, hi=OFF_HI)['created']
    e.call(cmd='brush', op='clear')
    frame(e, [(LO[0] + HI[0]) / 2, (LO[1] + HI[1]) / 2, HI[2]])

    # 1. the move arrow: 7 units of pointer travel give 7, not 0 or 16
    pick_select(e, sid)
    lo0, hi0 = bounds(e, sid)
    n0 = undo_n(e)
    arrow_drag(e, sid, 7)
    print(e.shot('1_move'))
    lo1, hi1 = until('the move', lambda: (lambda b: b if b[0][0] != lo0[0] else None)(bounds(e, sid)), 10) or bounds(e, sid)
    dx = lo1[0] - lo0[0]
    check(whole(dx) and 5 <= dx <= 9 and dx % 16 != 0, f'a 7-unit drag moves the block by whole units, not by 16: {dx}')
    check(lo1[1:] == lo0[1:] and hi1[0] - lo1[0] == hi0[0] - lo0[0], f'only along X, the size kept: {lo0}->{lo1}')
    check(undo_n(e) == n0 + 1, 'one undo step')

    # 2. the top face grip: 5 units up give 5
    frame(e, [(lo1[0] + hi1[0]) / 2, (lo1[1] + hi1[1]) / 2, hi1[2]])
    pick_select(e, sid)
    g = rects(e, 'grip:')
    # the grip of the top face is the highest one on screen from this camera
    top = min(g, key=lambda k: centre(g[k])[1]) if g else None
    lo1, hi1 = bounds(e, sid)
    if top:
        c = centre(g[top])
        mid = [(lo1[0] + hi1[0]) / 2, (lo1[1] + hi1[1]) / 2, hi1[2]]
        a, b = px(e, mid, (mid[0], mid[1], mid[2] + 5))
        e.inp({'move': c}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [c[0] + b[0] - a[0], c[1] + b[1] - a[1]], 'frames': 14}}, {'wait': 4}, frames=4)
        print('  grip drag:', e.ui().get('grip_drag'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(6)
    lo2, hi2 = until('the resize', lambda: (lambda b: b if b[1][2] != hi1[2] else None)(bounds(e, sid)), 10) or bounds(e, sid)
    dz = hi2[2] - hi1[2]
    print(e.shot('2_resize'))
    check(top is not None and whole(dz) and 3 <= dz <= 7 and dz % 16 != 0, f'the top pulled up 5 units grows the block by whole units, not 16: {top} {dz}')
    check(lo2 == lo1, f'the bottom stays: {lo1} -> {lo2}')

    # 3. a refused face drag: the top pulled through the bottom; nothing changes, the reason is plain
    pick_select(e, sid)
    g = rects(e, 'grip:')
    top = min(g, key=lambda k: centre(g[k])[1]) if g else None
    n0 = undo_n(e)
    refused = None
    if top:
        c = centre(g[top])
        mid = [(lo2[0] + hi2[0]) / 2, (lo2[1] + hi2[1]) / 2, hi2[2]]
        a, b = px(e, mid, (mid[0], mid[1], lo2[2] - 40))
        e.inp({'move': c}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [c[0] + b[0] - a[0], c[1] + b[1] - a[1]], 'frames': 14}}, {'wait': 4}, frames=4)
        refused = (e.ui().get('grip_drag') or {}).get('refused')
        print(e.shot('3_face_refused'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(6)
    check(bool(refused) and 'тоньше 1 ед.' in refused, f'while dragging, the grip says why: {refused}')
    m = say(e)
    check(bounds(e, sid) == (lo2, hi2) and undo_n(e) == n0, 'the block is as it was, no undo step')
    check('Грань так не встанет' in m and 'тоньше 1 ед.' in m and 'Удалите блок или тяните другую сторону' in m, f'the status line says what, why and what instead: {m}')

    # 4. «Вершины»: a top corner raised with Alt by 6 units goes up by whole units
    e.call(cmd='tool', name='vertex')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(12)
    cs = e.call(cmd='brush', op='corners', brush=sid)['corners']
    vs = rects(e, 'vert:')
    tops = [i for i, c in enumerate(cs) if abs(c[2] - hi2[2]) < 0.01]
    i = min(tops, key=lambda i: (cs[i][1], -cs[i][0])) if tops else None
    c0 = cs[i] if i is not None else None
    if i is not None and f'vert:{i}' in vs:
        t = centre(vs[f'vert:{i}'])
        a, b = px(e, c0, (c0[0], c0[1], c0[2] + 6))
        e.inp({'move': t}, {'wait': 3}, {'key_down': 'Alt'}, {'press': 'left'}, {'drag': {'to': [t[0] + b[0] - a[0], t[1] + b[1] - a[1]], 'frames': 14}}, {'wait': 4}, frames=4)
        print('  corner drag:', e.ui().get('grip_drag'))
        e.inp({'release': 'left'}, {'key_up': 'Alt'}, frames=10)
        e.settle(8)
    cs1 = e.call(cmd='brush', op='corners', brush=sid)['corners']
    up = [c for c in cs1 if c0 and abs(c[0] - c0[0]) < 0.01 and abs(c[1] - c0[1]) < 0.01 and c[2] > c0[2] + 0.5]
    dzc = up[0][2] - c0[2] if up else None
    print(e.shot('4_vertex'))
    check(dzc is not None and whole(dzc) and 3 <= dzc <= 9 and dzc % 16 != 0, f'the corner went up by whole units, not 16: {c0} -> {up}')

    # 5. a refused corner: dragged over the ground into the middle of the top, the block would dent
    e.settle(6)
    vs = rects(e, 'vert:')
    cs = cs1
    ztop = [k for k, c in enumerate(cs) if abs(c[2] - hi2[2]) < 0.01]
    far = max(ztop, key=lambda k: (cs[k][1], cs[k][0])) if ztop else None
    close = min(ztop, key=lambda k: (cs[k][1], cs[k][0])) if ztop else None
    before = corners(e, sid)
    n0 = undo_n(e)
    refused = None
    if far is not None and f'vert:{far}' in vs and f'vert:{close}' in vs:
        p0, p1 = centre(vs[f'vert:{far}']), centre(vs[f'vert:{close}'])
        to = [(p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2]
        e.inp({'move': p0}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': to, 'frames': 14}}, {'wait': 4}, frames=4)
        refused = (e.ui().get('grip_drag') or {}).get('refused')
        print(e.shot('5_corner_refused'))
        e.inp({'release': 'left'}, frames=10)
        e.settle(6)
    m = say(e)
    check(bool(refused) and refused.startswith('Вершину так не сдвинуть'), f'while dragging, the corner says why: {refused}')
    check(corners(e, sid) == before and undo_n(e) == n0, 'the block keeps its shape, no undo step')
    check('Вершину так не сдвинуть' in m and ('выпуклые' in m or 'Остановитесь' in m or 'толщины' in m), f'the status line says why and what instead: {m}')

    # 6. arrow keys: one unit per press, along the view's right and away from it; Page Up raises
    pick_select(e, sid)
    lo3, hi3 = bounds(e, sid)
    n0 = undo_n(e)
    view = e.ui().get('view_rect')
    e.inp({'move': [(view[0] + view[2]) / 2, view[1] + 30]}, frames=2)
    for _ in range(3):
        key(e, 'ArrowRight')
    key(e, 'ArrowUp')
    key(e, 'PageUp')
    lo4, hi4 = until('three nudges', lambda: (lambda b: b if undo_n(e) >= n0 + 5 else None)(bounds(e, sid)), 10) or bounds(e, sid)
    d = [lo4[k] - lo3[k] for k in range(3)]
    print(e.shot('6_keys'))
    check(near(d, [3, 1, 1]), f'→ three times, ↑ and Page Up: 3, 1 and 1 unit: {d}')
    check(undo_n(e) == n0 + 5, f'one undo step a press: {undo_n(e) - n0}')

    # 7. a block off whole units: selected, it stays; nudged, it keeps its half unit
    c_off = corners(e, off)
    pick_select(e, off)
    check(corners(e, off) == c_off, 'selecting a block off whole units does not round it')
    key(e, 'ArrowRight')
    lo5, _ = until('the half-unit nudge', lambda: (lambda b: b if b[0][0] != OFF_LO[0] else None)(bounds(e, off)), 10) or bounds(e, off)
    check(lo5[0] == OFF_LO[0] + 1, f'a nudge keeps the half unit: {OFF_LO[0]} -> {lo5[0]}')
    lo5, _ = bounds(e, off)

    # 8. a coarser step chosen by the person: ] four times, 1 -> 16
    e.call(cmd='brush', op='clear')
    e.call(cmd='select', ids=[], clear=True)
    e.settle(4)
    for _ in range(4):
        key(e, ']')
    check(step_now(e) == 16, f'] four times makes the step 16: {step_now(e)}')
    print(e.shot('8_step16'))
    pick_select(e, sid)
    lo6, _ = bounds(e, sid)
    key(e, 'ArrowRight')
    lo7, _ = until('the 16 nudge', lambda: (lambda b: b if b[0][0] != lo6[0] else None)(bounds(e, sid)), 10) or bounds(e, sid)
    check(near(lo7[0] - lo6[0], 16), f'with 16 chosen a press moves 16: {lo7[0] - lo6[0]}')
    key(e, 'ArrowRight', 'Control')
    lo8, _ = until('the Ctrl nudge', lambda: (lambda b: b if b[0][0] != lo7[0] else None)(bounds(e, sid)), 10) or bounds(e, sid)
    check(near(lo8[0] - lo7[0], 1), f'Ctrl+→ still moves 1: {lo8[0] - lo7[0]}')
    pick_select(e, sid)
    arrow_drag(e, sid, 22)
    lo9, hi9 = until('the 16 drag', lambda: (lambda b: b if b[0][0] != lo8[0] else None)(bounds(e, sid)), 10) or bounds(e, sid)
    check(near(lo9[0] - lo8[0], 16), f'a 22-unit drag with 16 chosen moves 16: {lo9[0] - lo8[0]}')
    final = (bounds(e, sid), corners(e, sid), bounds(e, off))

    # save; the chosen step is written to the project after a moment of quiet
    time.sleep(2.5)
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    until('saved', lambda: not e.call(cmd='status').get('unsaved'), 90)
    st = e.call(cmd='status')
    check(not st.get('unsaved'), f'saved: {st.get("unsaved")}')
    pn, po = plane_numbers(sid), plane_numbers(off)
    check(len(pn) >= 36 and all(whole(x) for x in pn), f'the moved block\'s planes are on whole units in the file: {len(pn)} numbers, off: {[x for x in pn if not whole(x)][:4]}')
    check(len(po) >= 36 and any(abs(x - round(x)) == 0.5 for x in po), f'the half-unit block kept its halves in the file: {po[:9]}')
finally:
    e.stop()

e = Ed(tag + 'b', ENV)
try:
    e.wait_loaded()
    e.settle(20)
    ok, _ = e.try_call(cmd='brush', op='select', brush=sid)
    got = (bounds(e, sid), corners(e, sid), bounds(e, off)) if ok else None
    check(ok and final is not None and got == final, f'after a restart the blocks are exactly where they were: {got and got[0]} {final and final[0]}')
    check(step_now(e) == 16, f'the chosen step 16 is kept for this map: {step_now(e)}')
    print(e.shot('9_reopen'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
