"""A press held long, as on a slow frame, still counts as a click; a drag is still a drag.

egui used to drop a click whose button stayed down over 0.8 s by its frame clock, so one long frame between
press and release made a button do nothing. Here every press is held 1.5 s of wall time, without moving:
- the «Вещи» group tile opens its row;
- a catalogue tile takes the model into «Поставить»;
- the ground grid switch on the top bar (or in its folded «Вид ▾») flips;
- the Z arrow of a selected model, pressed for 1.5 s and then pulled, still lifts it;
- «Копия рядом» in the model's own menu makes a copy.

usage: ux_slowclick.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

HOLD = 1500

e = Ed()
e.wait_loaded()
e.settle(20)


def hold(at, frames=8):
    e.inp({'move': at}, {'wait': 3}, {'press': 'left'}, {'sleep': HOLD}, {'release': 'left'}, frames=frames)
    e.settle(4)


def fresh():
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='tool', name='select')
    e.settle(4)


# the group tile
fresh()
g = until(lambda: e.mark('group:things'), 4)
if e.check(g is not None, '«Вещи» is on the strip'):
    hold(centre(g))
    e.check(until(lambda: e.mark('group:row:things') is not None, 3), 'a 1.5 s press on «Вещи» opens its row')
    e.shot('slow_group')
fresh()

# a catalogue tile
tile = until(lambda: next((v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('model:')), None), 10)
if e.check(tile is not None, 'the catalogue shows a tile'):
    hold(centre(tile))
    t = e.ui().get('tool') or ''
    e.check(t.startswith('Place'), f'a 1.5 s press on a catalogue tile takes the model ({t})')
    e.shot('slow_tile')
fresh()

# the ground grid switch on the top bar
g0 = (e.ui().get('viewbar') or {}).get('grid')
folded = (e.ui().get('viewbar') or {}).get('folded')
if folded:
    m = until(lambda: e.mark('vt:menu'), 3)
    if m:
        e.click(centre(m), frames=8)
v = until(lambda: e.mark('vt:grid'), 3)
if e.check(v is not None, f'the grid switch is there (folded {folded})'):
    hold(centre(v))
    e.check(until(lambda: (e.ui().get('viewbar') or {}).get('grid') != g0, 3), f'a 1.5 s press on the grid switch flips it ({g0} -> {(e.ui().get("viewbar") or {}).get("grid")})')
    e.shot('slow_toggle')
fresh()

# a handle still drags after a long press
cam = e.call(cmd='status').get('camera') or {}
c0 = cam.get('pos') or [0, 0, 0]
barrel = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]['model']
gz = e.call(cmd='raycast', **{'from': [c0[0], c0[1] + 500, 6000]}, dir=[0, 0, -1], ground=True)
gz = gz['point'][2] if gz.get('hit') else 0.0
M = e.call(cmd='place', model=barrel, pos=[c0[0], c0[1] + 500, gz], ground=True)['id']
e.call(cmd='camera', pos=[c0[0] - 260, c0[1] + 100, gz + 160], ang=[12, 57])
e.call(cmd='select', ids=[M])
e.settle(20)
z0 = e.ent(M)['origin'][2]
tips = (e.ui().get('handles') or {}).get('tips')
tz = tips[2] if tips else None
if e.check(tz is not None, f'the selected model shows its arrows ({tips})'):
    e.inp({'move': tz}, {'wait': 3}, {'press': 'left'}, {'sleep': HOLD}, {'drag': {'to': [tz[0], tz[1] - 90], 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=10)
    e.settle(8)
    z1 = e.ent(M)['origin'][2]
    e.check(z1 > z0 + 10, f'the Z arrow pressed 1.5 s and pulled still lifts the model ({z0:.0f} -> {z1:.0f})')
    e.shot('slow_handle')

# a menu item: «Копия рядом» in the model's own menu
e.call(cmd='undo')
e.settle(6)
# with nothing selected there are no arrows over the model to catch the right click
e.call(cmd='select', ids=[], clear=True)
e.settle(4)
n0 = len(e.call(cmd='list', expr=f'class=prop_static & model~{barrel.rsplit("/", 1)[-1]}', limit=5000)['entities'])
o = e.ent(M)['origin']
p = e.call(cmd='house', op='screen', pts=[[o[0], o[1], o[2] + 18]])['px'][0]
e.rclick(p, frames=8)
it = until(lambda: e.mark('ctx:Копия рядом'), 4)
if e.check(it is not None, "the model's menu has «Копия рядом»"):
    hold(centre(it))
    n1 = len(e.call(cmd='list', expr=f'class=prop_static & model~{barrel.rsplit("/", 1)[-1]}', limit=5000)['entities'])
    e.check(n1 == n0 + 1, f'a 1.5 s press on the menu item makes the copy ({n0} -> {n1})')
    e.shot('slow_menu')
sys.exit(1 if e.done() else 0)
