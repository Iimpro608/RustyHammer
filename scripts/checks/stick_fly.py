"""«Прилипание к соседним» and «Двигаться, пока ставишь», through real input on a map with a step of 1.

Sticking: a block carried by its arrow to 1.5 units short of a wall whose face is off whole units (x = -8325.5)
lands flush on it, no gap and no overlap, and the cue names it; with Ctrl, or with the setting off, it goes
by whole units instead. Its top pulled to 2 units under the wall's top stops level with it; a top corner raised
near a neighbour's top (770.5) takes that level. Save, restart: the block is exactly where it stuck.

Moving while dragging: with the arrow held, the right button held and moved turns the view, W flies, the
wheel comes nearer; the drag goes on and the block lands where the pointer points from the new viewpoint.
A plain right click drops the drag; with the setting off a right press drops it at once.

Then, on a second block and wall: with a step of 64 the block is still caught from where the pointer is; a crate
from the catalogue put down near the wall lies against it; a room's first corner lands on the wall's corner;
the cut line pressed and held while the view flies is drawn to where the pointer now is, and the wheel moves
the view; the shape cut stays in hand while the view turns and its release ends it.
usage: stick_fly.py [scale]   (SB8_DIR / SB8_PORT pick the sandbox; it needs a project with no step stored)"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 'stick_fly_' + scale.replace('.', '')
ENV = {'WF_SCALE': scale, 'WF_WINDOW': '1280x800'}
CAM = dict(pos=[-8370, 11300, 800], ang=[35, 90])
A_LO, A_HI = [-8400, 11440, 649], [-8336, 11504, 713]
WALL_LO, WALL_HI = [-8325.5, 11400, 649], [-8309.5, 11620, 760]
# behind the block: its top is the level a raised corner takes
BACK_LO, BACK_HI = [-8400, 11540, 649], [-8336, 11600, 770.5]
# the second pair, for the parts after the first save: a block and a wall off whole units
C_LO, C_HI = [-8800, 11440, 649], [-8736, 11504, 713]
W2_LO, W2_HI = [-8725.5, 11400, 649], [-8709.5, 11620, 760]
CRATE = 'models/props_junk/wood_crate001a.mdl'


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


def bounds(e, sid):
    e.call(cmd='brush', op='select', brush=sid)
    lo, hi = e.call(cmd='brush', op='info').get('bounds')
    return lo, hi


def undo_n(e):
    return len(e.call(cmd='history').get('undo') or [])


def cam_now(e):
    return e.call(cmd='status').get('camera') or {}


def frame(e, pt, fx=0.4, fy=0.45):
    """The camera shifted so pt lands at (fx, fy) of the 3D view: handles near the edges of the small view at 1.5
    end up under the panels."""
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


def handles(e):
    return until('handles', lambda: (lambda h: h if h.get('tips') and h['tips'][0] and h.get('pivot') else None)(e.ui().get('handles') or {}), 10)


def pick(e, sid):
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)


def arrow_press(e, sid):
    """Presses on the X arrow; returns the press pixel and the pivot."""
    h = handles(e)
    frame(e, h['pivot'], 0.35, 0.4)
    h = handles(e)
    tip = h['tips'][0]
    start = [tip[0] * 0.85 + h['centre'][0] * 0.15, tip[1] * 0.85 + h['centre'][1] * 0.15]
    return start, h['pivot']


def arrow_drag(e, sid, units, mod=None):
    start, piv = arrow_press(e, sid)
    a, b = px(e, piv, (piv[0] + units, piv[1], piv[2]))
    end = [start[0] + b[0] - a[0], start[1] + b[1] - a[1]]
    steps = [{'move': start}, {'wait': 3}]
    if mod:
        steps.append({'key_down': mod})
    steps += [{'press': 'left'}, {'drag': {'to': end, 'frames': 14}}, {'wait': 4}]
    e.inp(*steps, frames=4)
    u = e.ui()
    seen = (u.get('stick'), (u.get('keys_now') or {}).get('rows'))
    shot = e.shot(f'drag{units}{mod or ""}')
    e.inp({'release': 'left'}, *([{'key_up': mod}] if mod else []), frames=10)
    e.settle(6)
    return seen, shot


def grip_drag(e, sid, units):
    """Pulls the top face grip up by `units`; returns the cue seen while held."""
    pick(e, sid)
    g = {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('grip:')}
    if not g:
        return None, None
    top = min(g, key=lambda k: (g[k][1] + g[k][3]) / 2)
    c = [(g[top][0] + g[top][2]) / 2, (g[top][1] + g[top][3]) / 2]
    lo, hi = bounds(e, sid)
    mid = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]]
    a, b = px(e, mid, (mid[0], mid[1], mid[2] + units))
    e.inp({'move': c}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [c[0] + b[0] - a[0], c[1] + b[1] - a[1]], 'frames': 14}}, {'wait': 4}, frames=4)
    seen = e.ui().get('stick')
    shot = e.shot('grip')
    e.inp({'release': 'left'}, frames=10)
    e.settle(6)
    return seen, shot


def shown_x(e):
    import re
    r = (e.ui().get('handles') or {}).get('readout') or ''
    m = re.search(r'X ([+-]?\d+)', r)
    return int(m.group(1)) if m else None


def set_setting(e, k, v):
    e.call(cmd='settings', set={k: v})
    e.settle(4)


def ground_z(e, x, y):
    r = e.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else C_LO[2]


def on_screen(e, p):
    return px(e, p)[0]


def held_fly(e, fly=True):
    """Turns the view and flies a little with the right button held; returns the camera before and after."""
    c0 = cam_now(e)
    e.inp({'press': 'right'}, {'wait': 2}, {'raw': [40, 0]}, {'wait': 2}, {'raw': [30, 10]}, {'wait': 3}, frames=4)
    if fly:
        e.inp({'key_down': 'w'}, {'sleep': 150}, {'key_up': 'w'}, frames=2)
    e.inp({'wait': 2}, {'release': 'right'}, {'wait': 4}, frames=6)
    return c0, cam_now(e)


def more(e):
    """A coarse step, a thing from the catalogue, a room's corner, the cut line and the
    shape cut while the view moves. Blocks of their own, away from the first ones."""
    global CAM
    keep = dict(CAM)
    CAM = dict(pos=[-8770, 11300, 800], ang=[35, 90])
    c = e.call(cmd='brush', op='box', lo=C_LO, hi=C_HI)['created']
    e.call(cmd='brush', op='box', lo=W2_LO, hi=W2_HI)['created']
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', **CAM)
    e.settle(8)
    frame(e, [(C_LO[0] + C_HI[0]) / 2, (C_LO[1] + C_HI[1]) / 2, C_HI[2]])

    # 9. a step of 64: the block 1.5 short of the wall is still caught, from where the pointer is
    step0 = e.call(cmd='view').get('grid')
    e.call(cmd='view', grid=64)
    e.settle(4)
    pick(e, c)
    (cue, _), _ = arrow_drag(e, c, 9)
    lo, hi = until('the coarse-step move', lambda: (lambda b: b if b[1][0] != C_HI[0] else None)(bounds(e, c)), 10) or bounds(e, c)
    check(hi[0] == W2_LO[0], f'step 64: the block still lies flush on the wall: {hi[0]} (wall {W2_LO[0]}), cue {cue}')
    e.call(cmd='undo')
    e.settle(6)
    e.call(cmd='view', grid=step0 or 1)
    e.call(cmd='brush', op='clear')
    e.settle(4)

    # 10. a thing from the catalogue put down 1.5 short of the wall lies against it
    e.call(cmd='tool', name='place', model=CRATE)
    e.settle(10)
    # on the wall's far side from the block, where the ground is in sight
    x, y = W2_HI[0] + 21.5, 11450
    p0 = on_screen(e, [x, y, ground_z(e, x, y)])
    e.inp({'move': p0}, {'wait': 8}, frames=6)
    cue = until('the crate ghost', lambda: (lambda s: s if (s or {}).get('words') else None)(e.ui().get('stick')), 8)
    ghost = e.ui().get('ghost')
    n0 = len(e.call(cmd='list', model=CRATE)['entities'])
    e.inp({'click': 'left'}, {'wait': 6}, frames=8)
    e.settle(6)
    ents = sorted(e.call(cmd='list', model=CRATE)['entities'], key=lambda x: x['id'])
    got = ents[-1].get('origin') if len(ents) > n0 else None
    print('  crate', cue, ghost, got)
    check(bool(cue) and any(k['axis'] == 0 and k['at'] == W2_HI[0] and k['how'] == 'Flush' for k in cue.get('catches', [])) and abs(cue['lo'][0] - W2_HI[0]) < 1e-3,
          f'a thing from the catalogue lies against the wall: {cue}')
    check(got is not None and ghost is not None and all(abs(got[k] - ghost[k]) < 0.01 for k in range(3)), f'and goes down where its ghost showed: {got} {ghost}')
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)

    # 11. a room's first corner on the wall's corner, from 1.5 units off
    e.call(cmd='tool', name='build')
    until('the build card', lambda: (e.ui().get('rects') or {}).get('seg:Комната'), 5)
    r = (e.ui().get('rects') or {}).get('seg:Комната')
    if r:
        e.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 3}, {'click': 'left'}, frames=6)
    e.settle(6)
    corner = [W2_LO[0] - 1.5, W2_LO[1] - 1.3, ground_z(e, W2_LO[0] - 1.5, W2_LO[1] - 1.3)]
    q0 = on_screen(e, corner)
    e.inp({'move': q0}, {'wait': 8}, frames=6)
    sn = (e.call(cmd='house', op='info').get('snap') or {})
    cue = e.ui().get('stick')
    q1 = on_screen(e, [W2_LO[0] - 180, W2_LO[1] - 120, corner[2]])
    e.inp({'press': 'left'}, {'wait': 3}, {'drag': {'to': q1, 'frames': 12}}, {'wait': 4}, frames=4)
    dr = (e.call(cmd='house', op='info').get('drawing') or {})
    print(e.shot('11_room'))
    e.inp({'release': 'left'}, {'wait': 8}, frames=8)
    e.settle(8)
    print('  room', sn, dr, cue)
    check(sn.get('p') == [W2_LO[0], W2_LO[1]] and (dr.get('start') == [W2_LO[0], W2_LO[1]]),
          f'the room starts on the wall\'s corner: snap {sn}, drawing {dr}')
    check(bool(cue) and {k['axis'] for k in cue.get('catches', [])} == {0, 1}, f'the corner cue names both lines: {cue}')
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)

    # 12. the cut line: pressed on the top, not moved, the view flown: the line is drawn to where the pointer
    # now is; the wheel moves the view too
    e.call(cmd='brush', op='select', brush=c)
    e.call(cmd='tool', name='clip')
    e.settle(8)
    top = on_screen(e, [(C_LO[0] + C_HI[0]) / 2 - 20, (C_LO[1] + C_HI[1]) / 2, C_HI[2]])
    e.inp({'move': top}, {'wait': 4}, {'press': 'left'}, {'wait': 4}, frames=4)
    # turned only: flown forward the eye would sink under the top it cuts
    cam0, cam1 = held_fly(e, fly=False)
    e.inp({'wheel': 1}, {'wait': 4}, frames=6)
    cam2 = cam_now(e)
    cl0 = e.ui().get('cutline') or {}
    e.inp({'release': 'left'}, {'wait': 6}, frames=6)
    e.settle(6)
    cl = e.ui().get('cutline') or {}
    print('  cut line', cam0, cam1, cam2, cl0, cl)
    check(cam1.get('ang') != cam0.get('ang') and cam2.get('pos') != cam1.get('pos'), f'the view turned and the wheel moved it while the line was held: {cam0} {cam1} {cam2}')
    check(cl.get('stage') == 2 and cl.get('a') and cl.get('b') and cl['a'] != cl['b'], f'the line runs from the press to where the pointer is after flying: {cl}')
    e.key('Escape')
    e.key('Escape')
    e.settle(4)
    e.call(cmd='camera', **CAM)
    e.settle(6)

    # 13. the shape cut: drawn out from the middle, the view turned meanwhile, released: the shape is made
    e.call(cmd='brush', op='select', brush=c)
    e.call(cmd='tool', name='shapecut')
    e.settle(8)
    mid = on_screen(e, [(C_LO[0] + C_HI[0]) / 2, (C_LO[1] + C_HI[1]) / 2, C_HI[2]])
    e.inp({'move': mid}, {'wait': 4}, {'press': 'left'}, {'wait': 3}, {'drag': {'to': [mid[0] + 25, mid[1]], 'frames': 8}}, {'wait': 4}, frames=4)
    s0 = e.ui().get('shape') or {}
    cam0, cam1 = held_fly(e)
    s1 = e.ui().get('shape') or {}
    e.inp({'release': 'left'}, {'wait': 6}, frames=6)
    e.settle(6)
    s2 = e.ui().get('shape') or {}
    print('  shape', s0.get('centre'), s0.get('pointer'), s1.get('centre'), s1.get('pointer'), s2)
    check(cam1.get('ang') != cam0.get('ang'), f'the view turned while the shape was drawn: {cam0} {cam1}')
    check(s0.get('centre') is not None and s1.get('centre') == s0.get('centre'), f'the shape stayed in hand while the view moved: {s0.get("centre")} {s1.get("centre")}')
    ol = s2.get('outline') or []
    mid_ol = [sum(p[0] for p in ol) / len(ol), sum(p[1] for p in ol) / len(ol)] if ol else None
    check(s2.get('centre') is None and mid_ol is not None and s0.get('centre') and all(abs(mid_ol[k] - s0['centre'][k]) < 1.0 for k in range(2)),
          f'the release ends the drawing, the outline round the press: {mid_ol} vs {s0.get("centre")}, {s2.get("why")}')
    e.key('Escape')
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    CAM = keep


install_copy(os.environ.get('STEP_EXE') or BUILT)
e = Ed(tag, ENV)
final = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    # the daylight offer sits over the view; at 1.5 it covers the arrow
    no = (e.ui().get('rects') or {}).get('daylight:offer_no')
    if no:
        e.inp({'move': [(no[0] + no[2]) / 2, (no[1] + no[3]) / 2]}, {'wait': 3}, {'click': 'left'}, frames=6)
    e.call(cmd='camera', **CAM)
    e.settle(8)
    st =e.call(cmd='settings').get('settings') or e.call(cmd='settings')
    check(st.get('stick') is True and st.get('move_while_placing') is True, f'both settings are on by default: {st.get("stick")} {st.get("move_while_placing")}')
    a = e.call(cmd='brush', op='box', lo=A_LO, hi=A_HI)['created']
    wall = e.call(cmd='brush', op='box', lo=WALL_LO, hi=WALL_HI)['created']
    back = e.call(cmd='brush', op='box', lo=BACK_LO, hi=BACK_HI)['created']
    e.call(cmd='brush', op='clear')
    frame(e, [(A_LO[0] + A_HI[0]) / 2, (A_LO[1] + A_HI[1]) / 2, A_HI[2]])

    # 1. carried to 1.5 units short of the wall: flush on its face, which is off whole units
    pick(e, a)
    n0 = undo_n(e)
    (cue, rows), shot = arrow_drag(e, a, 9)
    print(shot)
    lo, hi = until('the move', lambda: (lambda b: b if b[1][0] != A_HI[0] else None)(bounds(e, a)), 10) or bounds(e, a)
    check(hi[0] == WALL_LO[0], f'the block lies flush on the wall, no gap, no overlap: its side {hi[0]}, the wall {WALL_LO[0]}')
    check(lo[1:] == A_LO[1:] and hi[0] - lo[0] == 64, f'only along X, the size kept: {lo} {hi}')
    check(undo_n(e) == n0 + 1, 'one undo step')
    print('  lookup cost:', (cue or {}).get('cost'))
    check(bool(cue) and 'вплотную' in (cue.get('words') or '') and any(c['axis'] == 0 and c['at'] == WALL_LO[0] for c in cue.get('catches', [])), f'while held, the cue names the wall: {cue}')
    check(any('W A S D' in r[0] and 'лететь' in r[1] for r in rows or []) and any('ближе' in r[1] for r in rows or []), f'the key list says the view can move meanwhile: {rows}')

    # 2. Ctrl: no sticking, whole units
    e.call(cmd='undo')
    e.settle(6)
    (cue, _), _ = arrow_drag(e, a, 9, 'Control')
    lo, hi = until('the Ctrl move', lambda: (lambda b: b if b[1][0] != A_HI[0] else None)(bounds(e, a)), 10) or bounds(e, a)
    check(hi[0] != WALL_LO[0] and hi[0] == round(hi[0]) and not (cue or {}).get('words'), f'with Ctrl the block goes by whole units, not onto the wall: {hi[0]} {cue}')

    # 3. the setting off: the same
    e.call(cmd='undo')
    e.settle(6)
    set_setting(e, 'stick', False)
    (cue, _), _ = arrow_drag(e, a, 9)
    lo, hi = until('the move with the setting off', lambda: (lambda b: b if b[1][0] != A_HI[0] else None)(bounds(e, a)), 10) or bounds(e, a)
    check(hi[0] != WALL_LO[0] and hi[0] == round(hi[0]) and not (cue or {}).get('words'), f'with «Прилипать к соседним» off: whole units: {hi[0]} {cue}')
    set_setting(e, 'stick', True)
    e.call(cmd='undo')
    e.settle(6)
    (cue, _), _ = arrow_drag(e, a, 9)
    lo1, hi1 = until('the flush move again', lambda: (lambda b: b if b[1][0] == WALL_LO[0] else None)(bounds(e, a)), 10) or bounds(e, a)
    check(hi1[0] == WALL_LO[0], f'switched back on, it sticks again: {hi1[0]}')

    # 4. the top pulled to 2 units under the wall's top stops level with it
    frame(e, [(lo1[0] + hi1[0]) / 2, (lo1[1] + hi1[1]) / 2, hi1[2]], 0.4, 0.55)
    cue, shot = grip_drag(e, a, WALL_HI[2] - hi1[2] - 2)
    print(shot)
    lo2, hi2 = until('the pulled top', lambda: (lambda b: b if b[1][2] != hi1[2] else None)(bounds(e, a)), 10) or bounds(e, a)
    check(hi2[2] == WALL_HI[2] and lo2 == lo1, f'the top is level with the wall top: {hi2[2]} (wall {WALL_HI[2]})')
    check(bool(cue) and 'уровне' in (cue.get('words') or ''), f'the cue says «на одном уровне»: {cue}')

    # 5. a top corner raised near the back block's top (770.5) takes that level
    # a step back, so the far top corners are in view and clear of the tool bar
    CAM['pos'][1] -= 160
    frame(e, [(lo2[0] + hi2[0]) / 2, (lo2[1] + hi2[1]) / 2, hi2[2]], 0.4, 0.55)
    e.call(cmd='tool', name='vertex')
    e.call(cmd='brush', op='select', brush=a)
    e.settle(12)
    cs = e.call(cmd='brush', op='corners', brush=a)['corners']
    vs = {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('vert:')}
    tops = [i for i, c in enumerate(cs) if abs(c[2] - hi2[2]) < 0.01]
    i = max(tops, key=lambda i: (cs[i][1], -cs[i][0])) if tops else None
    cue = None
    print('  corner', i, cs[i] if i is not None else None, f'vert:{i}' in vs)
    if i is not None and f'vert:{i}' in vs:
        c0 = cs[i]
        t = [(vs[f'vert:{i}'][0] + vs[f'vert:{i}'][2]) / 2, (vs[f'vert:{i}'][1] + vs[f'vert:{i}'][3]) / 2]
        p, q = px(e, c0, (c0[0], c0[1], BACK_HI[2] - 1.5))
        e.inp({'move': t}, {'wait': 3}, {'key_down': 'Alt'}, {'press': 'left'}, {'drag': {'to': [t[0] + q[0] - p[0], t[1] + q[1] - p[1]], 'frames': 14}}, {'wait': 4}, frames=4)
        cue = e.ui().get('stick')
        print('  corner drag:', e.ui().get('grip_drag'), cue)
        print(e.shot('corner'))
        e.inp({'release': 'left'}, {'key_up': 'Alt'}, frames=10)
        e.settle(8)
    cs1 = e.call(cmd='brush', op='corners', brush=a)['corners']
    check(any(abs(c[2] - BACK_HI[2]) < 1e-6 for c in cs1), f'the raised corner is level with the back block: {sorted(set(round(c[2], 3) for c in cs1))}')
    check(bool(cue) and 'уровне' in (cue.get('words') or ''), f'the corner cue: {cue}')
    e.call(cmd='undo')
    e.settle(8)

    # 6. moving the view during a drag: turn, fly, wheel; the drag follows the pointer from the new view and
    # lands where it showed (sticking off, so the pointer alone decides)
    set_setting(e, 'stick', False)
    pick(e, a)
    lo3, hi3 = bounds(e, a)
    n0 = undo_n(e)
    start, piv = arrow_press(e, a)
    p_a, p_b = px(e, piv, (piv[0] - 6, piv[1], piv[2]))
    p1 = [start[0] + p_b[0] - p_a[0], start[1] + p_b[1] - p_a[1]]
    e.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': p1, 'frames': 10}}, {'wait': 4}, frames=4)
    x0 = shown_x(e)
    cam0 = cam_now(e)
    e.inp({'press': 'right'}, {'wait': 2}, {'raw': [40, 0]}, {'wait': 2}, {'raw': [40, 10]}, {'wait': 3}, frames=4)
    e.inp({'key_down': 'w'}, {'sleep': 200}, {'key_up': 'w'}, {'wait': 2}, {'release': 'right'}, {'wait': 4}, frames=6)
    cam1 = cam_now(e)
    e.inp({'wheel': 1}, {'wait': 4}, frames=6)
    cam2 = cam_now(e)
    held = (e.ui().get('handles') or {}).get('drag')
    x1 = shown_x(e)
    print(e.shot('6_flown'))
    e.inp({'release': 'left'}, frames=10)
    e.settle(8)
    lo4, hi4 = until('the move after flying', lambda: (lambda b: b if b[0][0] != lo3[0] else None)(bounds(e, a)), 10) or bounds(e, a)
    print('  camera', cam0, cam1, cam2, 'shown', x0, x1)
    check(cam1.get('ang') != cam0.get('ang') and cam1.get('pos') != cam0.get('pos'), f'the view turned and flew while the arrow was held: {cam0} -> {cam1}')
    check(cam2.get('pos') != cam1.get('pos'), f'the wheel brought it nearer: {cam1.get("pos")} -> {cam2.get("pos")}')
    check(bool(held), f'the drag went on all the while: {held}')
    check(x0 is not None and x1 is not None and x1 != x0, f'from the new view the same pointer points elsewhere, and the drag followed: {x0} -> {x1}')
    check(x1 is not None and lo4[0] - lo3[0] == x1 and undo_n(e) == n0 + 1, f'it landed where it showed: moved {lo4[0] - lo3[0]}, shown {x1}')
    set_setting(e, 'stick', True)
    e.call(cmd='camera', **CAM)
    e.settle(6)
    # 7. a plain right click drops the drag
    pick(e, a)
    lo5, _ = bounds(e, a)
    n0 = undo_n(e)
    start, piv = arrow_press(e, a)
    e.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [start[0] + 30, start[1]], 'frames': 8}}, {'wait': 3}, {'click': 'right'}, {'wait': 4}, frames=4)
    gone = not (e.ui().get('handles') or {}).get('drag')
    e.inp({'release': 'left'}, frames=8)
    e.settle(6)
    check(gone and bounds(e, a)[0] == lo5 and undo_n(e) == n0, f'a right click drops the drag, nothing moves: {gone}')

    # 8. the setting off: a right press drops it at once
    set_setting(e, 'move_while_placing', False)
    pick(e, a)
    start, piv = arrow_press(e, a)
    e.inp({'move': start}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [start[0] + 30, start[1]], 'frames': 8}}, {'wait': 3}, {'press': 'right'}, {'wait': 3}, frames=4)
    gone = not (e.ui().get('handles') or {}).get('drag')
    e.inp({'release': 'right'}, {'release': 'left'}, frames=8)
    e.settle(6)
    check(gone and bounds(e, a)[0] == lo5 and undo_n(e) == n0, f'«Двигаться, пока ставишь» off: the right press drops the drag: {gone}')
    set_setting(e, 'move_while_placing', True)

    # with the setting off the right release after a cancel opens the context menu
    e.key('Escape')
    e.settle(4)
    final = bounds(e, a)
    more(e)
    e.call(cmd='camera', **CAM)
    e.settle(6)
    time.sleep(2.5)
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    until('saved', lambda: not e.call(cmd='status').get('unsaved'), 90)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
finally:
    e.stop()

e = Ed(tag + 'b', ENV)
try:
    e.wait_loaded()
    e.settle(20)
    ok, _ = e.try_call(cmd='brush', op='select', brush=a)
    got = bounds(e, a) if ok else None
    check(ok and final is not None and got == final, f'after a restart the block is exactly where it was: {got} {final}')
    print(e.shot('9_reopen'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
