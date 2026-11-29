"""A raised thing dragged onto a table lands on it, keeping its height above the new support.

A barrel lifted 12 units over flat open ground is dragged by its body, seen from above, onto a table
standing beside it. Its body would cut through the table top, so the top is its support now: it ends
up 12 above the top, not 12 above the ground under the table. A barrel lifted the same over the ground
and dragged sideways onto bare ground still keeps 12 over the ground.

usage: ux_deck.py   (env WF_PORT, WF_SHOTS, WF_TAG; WF_VMF — the map file, by default the one the editor has open)
"""
import os, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed
import terrain_h as T

TABLE = 'models/batrexus/gothic/g2/static/nw_city_table_peasant_01.mdl'
LIFT = 12

e = Ed()
e.wait_loaded()
tr = T.Terrain(os.environ.get('WF_VMF') or e.call(cmd='status')['file'])


def hd():
    return e.ui().get('handles') or {}


def box(i):
    return e.ent(i)['box']


def find_flat():
    near = [(p['origin'][0], p['origin'][1]) for p in e.call(cmd='list', limit=20000)['entities']]
    for x in range(-12000, 12001, 400):
        for y in range(-12000, 12001, 400):
            s = tr.slope(x, y, 64)
            if s is None or s > 0.03:
                continue
            if any((nx - x) ** 2 + (ny - y) ** 2 < 400 ** 2 for nx, ny in near):
                continue
            if None in [tr.height(x + d, y) for d in (-200, 0, 200)]:
                continue
            return x, y
    return None


def drag_to(i, target):
    e.call(cmd='select', ids=[i])
    e.settle(6)
    c = hd().get('centre')
    if not c:
        e.check(False, 'handles on the barrel')
        return
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': target, 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=8)
    e.settle(6)


e.call(cmd='settings', set={'simple': False, 'handle_size': 1.0})
e.call(cmd='tool', name='select')
barrel = e.call(cmd='list', query='barrel', limit=1)['entities'][0]['model']
spot = find_flat()
e.check(spot is not None, f'flat open ground {spot}')
if spot:
    x, y = spot
    g = tr.height(x, y)
    table = e.call(cmd='place', model=TABLE, pos=[x, y, g], ground=True)['id']
    tb = box(table)
    print('table box', tb)
    for name, dest in (('onto the table', 'table'), ('onto bare ground', 'ground')):
        e.reset_input()
        b = e.call(cmd='place', model=barrel, pos=[x + 140, y, g], ground=True)['id']
        e.call(cmd='move', ids=[b], delta=[0, 0, LIFT])
        e.call(cmd='camera', pos=[x + 70, y, g + 520], ang=[89, 90])
        e.call(cmd='select', ids=[b])
        e.settle(8)
        a0 = hd().get('above')
        e.check(a0 is not None and abs(a0 - LIFT) < 3, f'{name}: barrel starts {LIFT} up ({a0})')
        if dest == 'table':
            e.call(cmd='select', ids=[table])
            e.settle(6)
            target = hd().get('centre')
        else:
            c = hd().get('centre')
            e.call(cmd='select', ids=[b])
            e.settle(6)
            c = hd().get('centre')
            target = [c[0], c[1] + 120] if c else None
        if not target:
            e.check(False, f'{name}: a target on screen')
            continue
        drag_to(b, target)
        bb = box(b)
        e.shot(f'deck_{dest}')
        moved = abs(e.ent(b)['origin'][0] - (x + 140)) + abs(e.ent(b)['origin'][1] - y)
        e.check(moved > 60, f'{name}: the barrel moved ({moved:.0f})')
        if dest == 'table':
            gap = bb[0][2] - tb[1][2]
            print(f'  barrel bottom {bb[0][2]:.1f}, table top {tb[1][2]:.1f}')
            e.check(abs(gap - LIFT) < 6, f'{name}: {LIFT} above the table top ({gap:+.1f})')
        else:
            under = tr.height((bb[0][0] + bb[1][0]) / 2, (bb[0][1] + bb[1][1]) / 2)
            gap = bb[0][2] - under
            e.check(abs(gap - LIFT) < 6, f'{name}: {LIFT} above the ground ({gap:+.1f})')
        e.call(cmd='delete', ids=[b])
sys.exit(1 if e.done() else 0)
