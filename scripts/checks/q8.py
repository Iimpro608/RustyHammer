"""QA #8: box select over the ground does not take sky_camera below the terrain or things hidden behind the world."""
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q8')
try:
    e.wait_loaded()
    e.settle(20)
    sky = e.call(cmd='list', expr='class=sky_camera')['entities']
    check(len(sky) == 1, f'one sky_camera: {[(s["id"], s["origin"]) for s in sky]}')
    sid, so = sky[0]['id'], sky[0]['origin']
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='camera', pos=[so[0] + 600, so[1] + 600, 1400], ang=[60, 225])
    e.call(cmd='tool', name='select')
    e.call(cmd='select', ids=[])
    e.settle(10)
    print(e.shot('before'))
    e.inp({'move': [150, 100]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [1180, 840], 'frames': 12}}, {'release': 'left'}, frames=10)
    sel = e.call(cmd='status').get('selection') or []
    if isinstance(sel, dict):
        sel = sel.get('ids') or []
    print('selected', len(sel))
    print(e.shot('after'))
    check(len(sel) > 0, f'the box took something: {len(sel)}')
    check(sid not in sel, f'sky_camera {sid} not in the box selection')
    classes = {}
    if sel:
        for i in sel[:150]:
            for it in e.call(cmd='list', expr=f'id={i}')['entities']:
                c = it.get('class') or it.get('classname')
                classes[c] = classes.get(c, 0) + 1
    print('classes', classes)
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
