"""Alt while making a block sets its height; nothing is lifted into the air while it is made.

On a small flat map of its own, through real input:
- a block dragged without Alt: its base on the ground, the height from the card;
- a block dragged, then Alt held and the mouse moved up: the frame says «Высота блока …», the base stays on
  the ground where it was, only the top goes up, by grid steps; the made block has exactly that height and
  its bottom where the first one's is; one Ctrl+Z takes away only that block;
- Alt and the mouse down before dragging: the next block is lower, and keeps that height without Alt;
- «Поставить» with Alt held and the mouse up: the thing still goes down on the ground;
- «Клавиши сейчас» lists Alt for the height while a block is dragged.

usage: block_height.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
new_map(e, 'blockh')
e.settle(30)
e.call(cmd='settings', set={'simple': False})
e.call(cmd='camera', pos=[0, -900, 700], ang=[40, 90])
e.settle(20)
vr = e.ui()['view_rect']
cx, cy = (vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2


def ui():
    return e.ui()


def binfo():
    return e.call(cmd='brush', op='info')


def nbrush():
    return binfo()['brushes']


def ctrl(k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def made_block(a, b, alt_dy=None, name=None):
    """Drags a block from a to b; with alt_dy, holds Alt at b and moves the mouse that many points up.
    Returns (bounds of the new block, reading while held)."""
    n0 = nbrush()
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'wait': 4}, frames=4)
    seen = {}
    if alt_dy is not None:
        e.inp({'key_down': 'Alt'}, {'wait': 4}, {'drag': {'to': [b[0], b[1] - alt_dy], 'frames': 14}}, {'wait': 4}, frames=4)
        time.sleep(0.2)
        u = ui()
        seen = {'lift': u.get('lift') or {}, 'box': (u.get('block') or {}).get('box'), 'hint': e.mark('lift:hint'), 'keys': [r[0] for r in (u.get('keys_now') or {}).get('rows') or []], 'state': (u.get('keys_now') or {}).get('state')}
        if name:
            e.shot(name)
        e.inp({'release': 'left'}, {'wait': 3}, {'key_up': 'Alt'}, {'wait': 3}, frames=6)
    else:
        u = ui()
        seen = {'box': (u.get('block') or {}).get('box'), 'keys': [r[0] for r in (u.get('keys_now') or {}).get('rows') or []], 'state': (u.get('keys_now') or {}).get('state')}
        e.inp({'release': 'left'}, {'wait': 4}, frames=6)
    e.settle(8)
    until(lambda: nbrush() > n0, 5)
    bi = binfo()
    return (bi['bounds'] if nbrush() > n0 and bi['selected'] == 1 else None), seen


e.call(cmd='tool', name='block')
e.settle(6)
h0 = ui()['block']['height']

# ---------------------------------------------------------------- a plain block
b1, s1 = made_block([cx - 260, cy + 40], [cx - 140, cy + 120])
if e.check(b1 is not None, f'a block is made by a drag ({b1})'):
    z_lo = b1[0][2]
    e.check(abs((b1[1][2] - b1[0][2]) - h0) < 0.6, f'without Alt it has the card height ({b1[1][2] - b1[0][2]:.0f} = {h0:.0f})')
    e.check(s1['state'] == 'block_drag' and 'Alt + мышь вверх-вниз' in s1['keys'], f'«Клавиши сейчас» lists Alt for the height while dragging ({s1["state"]}, {s1["keys"]})')

# ---------------------------------------------------------------- Alt during the drag
nb = nbrush()
b2, s2 = made_block([cx - 40, cy + 40], [cx + 80, cy + 120], alt_dy=120, name='blockh_alt')
lf = s2.get('lift') or {}
hh = lf.get('block_height')
e.check(lf.get('holding') is True and hh and hh > h0, f'Alt + mouse up makes it taller while held ({h0:.0f} -> {hh})')
e.check(s2.get('hint') is not None, 'the height is written by the cursor')
bx = s2.get('box')
if e.check(bx is not None and b1 is not None, f'the block is drawn while held ({bx})'):
    e.check(abs(bx[0][2] - z_lo) < 0.6, f'its base stays on the ground ({bx[0][2]:.1f} vs {z_lo:.1f})')
    e.check(abs((bx[1][2] - bx[0][2]) - hh) < 0.6, f'and its top is at that height ({bx[1][2] - bx[0][2]:.0f})')
line = lf.get('line')
e.check(line is not None and abs(line[0][2] - z_lo) < 1.0 and abs(line[1][2] - line[0][2] - hh) < 1.0, f'the height line goes from the base to the top ({line})')
# the map's own step: 1 on a map that has none stored, the chosen one otherwise
grid = max(1, round((e.call(cmd='ui').get('viewbar') or {}).get('step') or 1))
e.check(hh is not None and abs(hh / grid - round(hh / grid)) < 1e-3, f'the height goes by grid steps ({hh})')
if e.check(b2 is not None, f'the block is made ({b2})'):
    e.check(abs(b2[0][2] - z_lo) < 0.6, f'made: its bottom on the ground where the first one is ({b2[0][2]:.1f} vs {z_lo:.1f})')
    e.check(abs((b2[1][2] - b2[0][2]) - hh) < 0.6, f'made: exactly the height shown ({b2[1][2] - b2[0][2]:.0f} = {hh})')
ctrl('Z')
e.check(nbrush() == nb, f'one Ctrl+Z takes only that block away ({nbrush()} of {nb})')
ctrl('Y')

# ---------------------------------------------------------------- Alt before the drag, then none
at = [cx + 180, cy + 60]
e.inp({'move': at}, {'wait': 3}, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [at[0], at[1] + 100], 'frames': 12}}, {'wait': 3}, frames=4)
low = (ui().get('lift') or {}).get('block_height')
e.inp({'key_up': 'Alt'}, {'wait': 3}, frames=4)
e.check(low is not None and hh is not None and low < hh, f'Alt + mouse down before the drag makes the next one lower ({hh} -> {low})')
b3, _ = made_block([cx + 180, cy + 40], [cx + 280, cy + 120])
if e.check(b3 is not None and low is not None, f'the next block without Alt ({b3})'):
    e.check(abs((b3[1][2] - b3[0][2]) - low) < 0.6, f'keeps that height ({b3[1][2] - b3[0][2]:.0f} = {low})')
    e.check(abs(b3[0][2] - z_lo) < 0.6, f'and stands on the ground ({b3[0][2]:.1f})')
e.shot('blockh_three')
e.inp({'key': 'Escape'}, frames=6)

# ---------------------------------------------------------------- placing does not lift
DRUM = 'models/props_c17/oildrum001.mdl'
e.call(cmd='tool', name='place', model=DRUM)
e.settle(8)
p1 = [cx - 200, cy + 200]
e.inp({'move': p1}, {'wait': 6}, {'click': 'left'}, {'wait': 6}, frames=8)
e.settle(6)
d = sorted(e.call(cmd='list', model=DRUM)['entities'], key=lambda x: x['id'])
p2 = [cx - 120, cy + 200]
e.inp({'move': p2}, {'wait': 4}, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [p2[0], p2[1] - 120], 'frames': 12}}, {'wait': 4}, frames=4)
lf = ui().get('lift') or {}
e.shot('blockh_place_alt')
e.inp({'key_up': 'Alt'}, {'wait': 3}, {'move': p2}, {'wait': 6}, {'click': 'left'}, {'wait': 6}, frames=8)
e.settle(6)
d2 = sorted(e.call(cmd='list', model=DRUM)['entities'], key=lambda x: x['id'])
e.check(not lf.get('holding'), f'«Поставить»: Alt holds nothing ({lf})')
if e.check(len(d) >= 1 and len(d2) == len(d) + 1, f'two drums are placed ({len(d)}, {len(d2)})'):
    z1 = e.ent(d[0]['id'])['origin'][2]
    z2 = e.ent(d2[-1]['id'])['origin'][2]
    e.check(abs(z2 - z1) < 1.0, f'the one placed after Alt + mouse up is on the ground too ({z2:.1f} vs {z1:.1f})')
e.inp({'key': 'Escape'}, frames=6)

sys.exit(1 if e.done() else 0)
