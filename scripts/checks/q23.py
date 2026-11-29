"""QA #23: Alt+click «копия сюда» over a tree lands on the ground behind it, not up in the crown. Real input."""
import math, os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q23')


def ents(expr, limit=50):
    return e.call(cmd='list', expr=expr, limit=limit)['entities']


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    barrel = ents('class=prop_static & model~barrel', 1)[0]
    trees = ents('layer=trees', 200)
    check(len(trees) > 0, f'trees on the map: {len(trees)}')
    e.call(cmd='tool', name='select')
    found = None
    for t in trees[::7]:
        to = t['origin']
        e.call(cmd='select', ids=[barrel['id']])
        e.call(cmd='camera', pos=[to[0] - 400, to[1], to[2] + 450], ang=[20.6, 0])
        e.settle(8)
        for x in range(560, 800, 40):
            for y in range(300, 520, 40):
                e.inp({'move': [x, y]}, frames=2)
                if t['id'] in (e.ui().get('hover_ids') or [])[:1]:
                    found = (t, x, y)
                    break
            if found:
                break
        if found:
            break
    check(found is not None, f'a tree under the cursor: {found and (found[0]["id"], found[1], found[2])}')
    t, x, y = found
    before = {i['id'] for i in ents(f'model={barrel["model"].lower()}', 500)}
    print(e.shot('before'))
    e.inp({'move': [x, y]}, {'wait': 2}, {'key_down': 'Alt'}, {'click': 'left'}, {'key_up': 'Alt'}, frames=10)
    after = ents(f'model={barrel["model"].lower()}', 500)
    new = [i for i in after if i['id'] not in before]
    check(len(new) == 1, f'one copy made: {len(new)}')
    c = new[0]['origin']
    to = t['origin']
    print('tree', to, 'copy', c)
    print(e.shot('after'))
    near = [i['origin'][2] for i in ents(f'x>{c[0] - 300} & x<{c[0] + 300} & y>{c[1] - 300} & y<{c[1] + 300}', 100)
            if i['id'] != new[0]['id'] and (i['origin'][0] - c[0]) ** 2 + (i['origin'][1] - c[1]) ** 2 < 300 ** 2]
    check(near and c[2] < max(near) + 60, f'copy stands on the ground (z {c[2]:.0f}; bases of things around {sorted(near)}), not in the crown')
    check(abs(c[0] - to[0]) < 400 and abs(c[1] - to[1]) < 400, f'copy is at the foot of the tree ({c[0]:.0f},{c[1]:.0f}; tree {to[0]:.0f},{to[1]:.0f})')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
