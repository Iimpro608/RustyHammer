"""Hiding against the history and against a carried structure.

redo: move A, hide B, Ctrl+Z twice, then a new edit (move C): Ctrl+Y must not hide B, which belongs to
the abandoned branch. Without the new edit, Ctrl+Y twice brings both back as before.
carry: a thing standing on a structure is carried by its drag; hidden, it stays where it is, both when
hidden before the structure is selected and when hidden after the structure worked out what it carries.

usage: ux_hidecarry.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed

e = Ed()
e.wait_loaded()
e.call(cmd='settings', set={'simple': False, 'handle_size': 1.0})
e.call(cmd='tool', name='select')


def key(k, ctrl=False):
    steps = [{'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}] if ctrl else [{'key': k}]
    e.inp(*steps, frames=6)


def hidden():
    return e.call(cmd='layers').get('hidden', 0)


def hd():
    return e.ui().get('handles') or {}


barrel = e.call(cmd='list', query='barrel', limit=1)['entities'][0]['model']
cam = e.call(cmd='camera')
at = cam.get('pos') or [0, 0, 0]

# ------------------------------------------------------------------ redo after a divergent edit
for divergent in (True, False):
    e.reset_input()
    ids = [e.call(cmd='place', model=barrel, pos=[at[0] + 200 + 60 * k, at[1] + 200, at[2]], ground=True)['id'] for k in range(3)]
    a, b, c = ids
    e.call(cmd='move', ids=[a], delta=[16, 0, 0])
    e.call(cmd='select', ids=[b])
    e.settle(4)
    key('h')
    e.check(hidden() == 1, f'redo{"/branch" if divergent else ""}: H hides B')
    key('z', ctrl=True)
    key('z', ctrl=True)
    e.check(hidden() == 0, 'two Ctrl+Z bring B back and take back the move')
    if divergent:
        e.call(cmd='move', ids=[c], delta=[0, 16, 0])
        key('y', ctrl=True)
        e.check(hidden() == 0, f'after a new edit Ctrl+Y does not hide B from the abandoned branch ({hidden()})')
        key('z', ctrl=True)
    else:
        key('y', ctrl=True)
        key('y', ctrl=True)
        e.check(hidden() == 1, f'without one Ctrl+Y twice redoes the move and the hide ({hidden()})')
        key('z', ctrl=True)
    e.inp({'key_down': 'Alt'}, {'key': 'h'}, {'key_up': 'Alt'}, frames=6)
    e.call(cmd='delete', ids=ids)

# ------------------------------------------------------------------ a hidden thing is not carried
BRUSH = 7387
for when in ('before', 'after'):
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    info = e.call(cmd='brush', op='select', brush=BRUSH)
    info = e.call(cmd='brush', op='info')
    lo, hi = info.get('bounds') or (None, None)
    if not lo:
        e.check(False, f'carry/{when}: structure {BRUSH} box ({info})')
        break
    # a barrel standing on its top, in the middle
    top = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]]
    t = e.call(cmd='place', model=barrel, pos=top, ground=False)['id']
    o0 = e.ent(t)['origin']
    e.call(cmd='brush', op='clear')
    if when == 'before':
        e.call(cmd='select', ids=[t])
        e.settle(4)
        key('h')
        e.call(cmd='brush', op='select', brush=BRUSH)
    else:
        e.call(cmd='brush', op='select', brush=BRUSH)
        e.settle(6)
        n0 = e.call(cmd='brush', op='info').get('carried') or 0
        e.check(n0 >= 1, f'carry/{when}: the barrel on top is carried while seen ({n0})')
        e.call(cmd='select', ids=[t])
        e.settle(4)
        key('h')
        e.call(cmd='brush', op='select', brush=BRUSH)
    e.check(hidden() >= 1, f'carry/{when}: the barrel is hidden')
    e.call(cmd='camera', pos=[top[0], top[1] - 700, top[2] + 500], ang=[35, 90])
    e.settle(8)
    c = hd().get('centre')
    if not c:
        e.check(False, f'carry/{when}: handles on the structure')
    else:
        e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0] + 80, c[1]], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
        e.settle(6)
        o1 = e.ent(t)['origin']
        d = sum(abs(o1[k] - o0[k]) for k in range(3))
        e.check(d < 0.5, f'carry/{when}: the hidden barrel stayed where it was (moved {d:.1f})')
        key('z', ctrl=True)
    e.inp({'key_down': 'Alt'}, {'key': 'h'}, {'key_up': 'Alt'}, frames=6)
    e.call(cmd='brush', op='clear')
    e.call(cmd='delete', ids=[t])
sys.exit(1 if e.done() else 0)
