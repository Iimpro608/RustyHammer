"""Review #16 and the brush-layer item: what a switched-off layer hides is not picked by a 3D click (brushes)
or a 2D box (things); the 2D top view draws its own background on a cold cache. Real input."""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

shutil.rmtree(W + '/lad/RustyHammer/minimap', ignore_errors=True)
e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q16')


def bsel():
    return e.call(cmd='brush', op='info').get('selected', 0)


def palette(words):
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=6)
    for c in words:
        e.inp({'text': c}, frames=2)
    e.key('Enter', frames=10)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    check(not e.call(cmd='minimap')['ready'], 'cold minimap cache')
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    o = p['origin']
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.call(cmd='tool', name='move')
    e.settle(10)

    # 3D: Ctrl+click on a wall with «Блоки мира» off picks nothing; on again, it picks the structure
    e.call(cmd='layers', hide=['brushes'])
    e.settle(6)
    e.call(cmd='brush', op='clear')
    e.inp({'move': [250, 150]}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    print(e.shot('brushes_off'))
    check(bsel() == 0, f'brushes layer off: Ctrl+click on the wall selects no brush ({bsel()})')
    e.call(cmd='layers', show=['brushes'])
    e.settle(6)
    e.inp({'move': [250, 150]}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    check(bsel() > 0, f'brushes layer on: the same click selects the structure ({bsel()})')
    e.call(cmd='brush', op='clear')

    # 2D top view, opened from Ctrl+K, asks for the picture from above by itself
    e.call(cmd='camera', pos=[o[0], o[1], o[2] + 3000], ang=[89, 0])
    palette('2d-вид сверху')
    t0 = time.time()
    while time.time() - t0 < 30 and not e.call(cmd='minimap')['ready']:
        time.sleep(0.3)
    check(e.call(cmd='minimap')['ready'], f'2D top view drew its background on a cold cache in {time.time() - t0:.1f} s')
    r = None
    for _ in range(20):
        r = e.rect('ortho:top')
        if r:
            break
        e.settle(5)
    check(r is not None, f'2D top view on screen: {r}')
    e.settle(10)
    print(e.shot('top2d'))

    def box():
        e.call(cmd='select', ids=[])
        e.settle(4)
        x0, y0, x1, y1 = r[0] + 10, r[1] + 10, r[2] - 10, r[3] - 10
        e.inp({'move': [x0, y0]}, {'wait': 2}, {'key_down': 'Shift'}, {'press': 'left'}, {'drag': {'to': [x1, y1], 'frames': 10}}, {'release': 'left'}, {'key_up': 'Shift'}, frames=10)
        st = e.call(cmd='status').get('selection') or []
        return st.get('ids') if isinstance(st, dict) else st

    # trees off first: the box then starts on bare ground (a press on a thing would drag it instead)
    e.call(cmd='layers', hide=['trees'])
    e.settle(6)
    off_ids = box()
    print(e.shot('top2d_trees_off'))
    trees = [i for i in off_ids if e.call(cmd='list', expr=f'id={i} & layer=trees')['entities']]
    check(len(off_ids) > 20 and not trees, f'trees layer off: the 2D box takes {len(off_ids)} things, trees among them: {len(trees)}')
    e.call(cmd='layers', show=['trees'])
    e.settle(6)
    shown = e.ui().get('ortho') or {}
    print('2D drawn with trees on:', shown)
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
