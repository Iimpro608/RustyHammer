"""«Прилипание к соседним» and «Двигаться, пока ставишь», through real input on a map with a step of 1.

Sticking: a block carried by its arrow to 1.5 units short of a wall whose face is off whole units (x = -8325.5)
lands flush on it, no gap and no overlap, and the cue names it; with Ctrl, or with the setting off, it goes
by whole units instead. Its top pulled to 2 units under the wall's top stops level with it; a top corner raised
near a neighbour's top (770.5) takes that level. Save, restart: the block is exactly where it stuck.

Moving while dragging: with the arrow held, the right button held and moved turns the view, W flies, the
wheel comes nearer; the drag goes on and the block lands where the pointer points from the new viewpoint.
A plain right click drops the drag; with the setting off a right press drops it at once.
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
