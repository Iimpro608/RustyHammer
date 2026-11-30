"""Quick look at the 3D view beyond the world on the sandbox Widows Field: the moon disc and the 3D sky,
with shots looking at the moon and at the horizon. usage: world_probe.py"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from worldlib import *

import shutil
fresh_sandbox()
# PROBE_EXE: another build to compare with (copied under the sandbox name)
other = os.environ.get('PROBE_EXE')
if other:
    os.makedirs(W + '/bin', exist_ok=True)
    shutil.copy2(other, EXE)
else:
    install_copy()
tag = os.environ.get('PROBE_TAG', 'probe')
ed = Ed(tag, EDIT, 1.0)
try:
    ed.wait_loaded()
    ed.click('tab:world', frames=10)
    if os.environ.get('PROBE_FAST'):
        # «Как в игре (быстро)»: the middle of the three light modes; the flat night preview dims the sky
        ed.key('4')
        r = ed.rect('light:mode')
        ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)
        ed.click('tab:world', frames=10)
    ed.settle(30)
    print('light', (ed.call(cmd='status').get('light') or {}).get('mode'))
    info = ed.world(op='info')
    print(json.dumps(info.get('shown'), ensure_ascii=False, indent=1))
    h, b = info['moon']['height'], info['moon']['bearing']
    ed.call(cmd='camera', pos=[-11264, -4608, 200], ang=[-h, b])
    ed.settle(20)
    print(json.dumps(ed.world(op='info').get('shown'), ensure_ascii=False))
    ed.shot('moon')
    ed.call(cmd='camera', pos=[-11264, -4608, 200], ang=[-5, b + 90])
    ed.settle(20)
    ed.shot('horizon')
    json.dump(ed.world(op='skies'), open(W + '/skies.json', 'w'))
    # the outdoor places of the game captures, at the same eye and angles
    cap = SB + '/lit2/capture_1129/game'
    for name in ('b_field', 'hamlet_street', 'wood_0', 'fort_yard'):
        j = json.load(open(f'{cap}/{name}.json'))
        # the capture holds the player's feet; the eye is 64 above
        x, y, z = j['position']
        ed.call(cmd='camera', pos=[x, y, z + 64], ang=j['angles'][:2])
        ed.settle(20)
        ed.shot('cap_' + name)
finally:
    ed.stop()
done()
