"""Lifting a thing keeps its height (owner's report «не поднимается, будто привязано к земле»).

For a barrel seen from above, a tall tree seen close and a small cup far away, at handle size 1.0 and 1.5:
lift with the Z arrow (pressed mid-shaft, where a hand takes it), with Alt+drag, and by typing the
height in the card; then drag the thing sideways by its centre and check the height above the ground stays.

usage: ux_lift.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()

CASES = [
    # name, id, camera
    ('barrel_above', 38101, dict(pos=[-8176, 12108, 1091], ang=[80, 90])),
    ('tree_close', 8057, dict(pos=[3203, -13886, 200], ang=[0, 0])),
    ('cup_far', 38207, dict(pos=[-1460, -11451, 351], ang=[14, 0])),
]


def z(i):
    return e.ent(i)['origin'][2]


def hd():
    return e.ui().get('handles') or {}


def undo_to(n):
    for _ in range(20):
        h = e.call(cmd='history').get('undo') or []
        if len(h) <= n:
            return
        e.call(cmd='undo')


def setup(i, cam):
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='tool', name='select')
    e.call(cmd='camera', **cam)
    e.call(cmd='select', ids=[i])
    e.settle(6)


def side_drag(i, tag):
    c = hd().get('centre')
    if not c:
        e.check(False, f'{tag}: handles to drag sideways')
        return
    a0 = hd().get('above') or 0
    x0 = e.ent(i)['origin'][:2]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 40, c[1] + 6], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=8)
    e.settle(6)
    a1 = hd().get('above') or 0
    x1 = e.ent(i)['origin'][:2]
    moved = abs(x1[0] - x0[0]) + abs(x1[1] - x0[1])
    e.check(moved > 4 and abs(a1 - a0) < 12, f'{tag}: a sideways drag ({moved:.0f}) keeps the height above the ground ({a0:.0f} -> {a1:.0f})')


for size in (1.0, 1.5):
    e.call(cmd='settings', set={'handle_size': size, 'simple': False})
    for name, i, cam in CASES:
        tag = f'{name} @{size}'
        base = len(e.call(cmd='history').get('undo') or [])
        z0 = z(i)

        # Z arrow, pressed in the middle of its drawn part (over the thing only a thin lead runs)
        setup(i, cam)
        tips = hd().get('tips') or [None, None, None]
        c = hd().get('centre')
        lift = hd().get('lift')
        f = (1 + (hd().get('z_from') or 0.22)) / 2
        grip = None
        if tips[2] and c:
            grip = [c[0] + (tips[2][0] - c[0]) * f, c[1] + (tips[2][1] - c[1]) * f]
            up = [tips[2][0] - c[0], tips[2][1] - c[1]]
            n = max((up[0] ** 2 + up[1] ** 2) ** 0.5, 1)
            to = [grip[0] + up[0] / n * 90, grip[1] + up[1] / n * 90]
        elif lift:
            grip = lift
            to = [lift[0], lift[1] - 90]
        e.check(grip is not None, f'{tag}: a Z arrow or lift handle to grab')
        if grip:
            e.inp({'move': grip}, {'wait': 3}, frames=3)
            e.check(hd().get('hover') in ('z', 'lift'), f'{tag}: the Z handle lights up under the cursor before the press ({hd().get("hover")})')
            e.inp({'press': 'left'}, {'drag': {'to': to, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
            e.settle(6)
            dz = z(i) - z0
            e.check(dz > 40, f'{tag}: dragging the Z handle up lifts the thing ({dz:+.0f})')
            if size == 1.0:
                e.shot(f'lift_{name}_z')
            if dz > 40:
                side_drag(i, f'{tag} after Z')
        undo_to(base)

        # Alt pressed once the thing is in hand lifts it (Alt held at the press makes a copy instead)
        setup(i, cam)
        c = hd().get('centre')
        if c:
            e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'key_down': 'Alt'}, {'drag': {'to': [c[0], c[1] - 80], 'frames': 14}}, {'wait': 3}, {'key_up': 'Alt'}, {'wait': 2}, {'release': 'left'}, frames=8)
            e.settle(6)
            dz = z(i) - z0
            e.check(dz > 30, f'{tag}: Alt in the drag lifts, even when Alt is let go before the button ({dz:+.0f})')
            if dz > 30:
                side_drag(i, f'{tag} after Alt')
        undo_to(base)

        # the card's height field
        if size == 1.0:
            setup(i, cam)
            e.call(cmd='ui', panel='props')
            e.settle(4)
            f = e.mark('axis:Место:2')
            e.check(f is not None, f'{tag}: the card has the height field')
            if f:
                want = round(z0 + 200)
                e.inp({'click_at': centre(f)}, {'wait': 3}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(want)}, {'key': 'Enter'}, frames=8)
                e.settle(6)
                e.check(abs(z(i) - want) < 2, f'{tag}: the typed height is kept ({z(i):.0f}, typed {want})')
                if abs(z(i) - want) < 2:
                    t = e.mark('lift:tag')
                    e.check(t is not None, f'{tag}: «над землёй» tag shows by a raised thing')
                    e.shot(f'lift_{name}_tag')
                    side_drag(i, f'{tag} after the card')
                    g = e.mark('lift:ground')
                    if g:
                        e.inp({'click_at': centre(g)}, frames=8)
                        e.settle(6)
                        e.check(z(i) < want - 100, f'{tag}: «на землю» sets it down ({z(i):.0f})')
            undo_to(base)

e.call(cmd='settings', set={'handle_size': 1.0})
sys.exit(1 if e.done() else 0)
