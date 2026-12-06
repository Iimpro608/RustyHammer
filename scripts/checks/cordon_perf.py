"""Frame time with build areas: none, at the dimming cap (16 switched-on boxes) and past it (32 areas).

The same camera over the same map each time; `perf` measures a few seconds of frames after a reset.
Asserts the cap holds (the view dims around 16 boxes at most, the panel says so) and the frame time at the
cap stays within a small margin of the frame time without areas.
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import uxlib
from uxlib import Ed, until, new_map

e = Ed()
e.wait_loaded()
e.settle(20)
new_map(e, 'cordp')
e.settle(30)
e.call(cmd='camera', pos=[0, -2600, 1800], ang=[40, 90])
e.settle(20)


def measure(label):
    e.settle(10)
    e.call(cmd='perf', reset=True)
    # the editor draws only when something changes: the camera sways a little the whole time
    t0 = time.time()
    k = 0
    while time.time() - t0 < 4:
        k += 1
        e.call(cmd='camera', pos=[(k % 2) * 8, -2600, 1800], ang=[40, 90])
    r = e.call(cmd='perf')
    print(f'  {label}: avg {r.get("ms_avg")} ms, p99 {r.get("ms_p99")} ms, {r.get("frames")} frames')
    return r


base = measure('no areas')
for i in range(32):
    x, y = (i % 8) * 450 - 1800, (i // 8) * 450 - 900
    r = e.try_call(cmd='cordon', op='add', lo=[x, y, -128], hi=[x + 300, y + 300, 768])
    if i == 15:
        at16 = measure('16 areas')
        c16 = e.ui().get('cordon') or {}
e.check('error' in e.try_call(cmd='cordon', op='add', lo=[0, 0, 0], hi=[256, 256, 256]), 'a 33rd area is refused')
c32 = e.ui().get('cordon') or {}
at32 = measure('32 areas')
e.check(len(c32.get('list') or []) == 32 and len(c32.get('build_boxes') or []) == 32, f'32 areas, all built ({len(c32.get("list") or [])})')
e.check(c32.get('dim_over') is True and not c16.get('dim_over'), 'the dimming stops at 16 boxes and says so past them')
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
r = e.reach('cordon:dim_over', area='opt:tools')
e.check(r is not None, 'the panel has the line about the dimming cap')
r = e.reach('cordon:max', area='opt:tools')
e.check(r is not None, 'and the line that 32 is the limit')
e.shot('cap')
b, a16, a32 = base.get('ms_avg') or 0, at16.get('ms_avg') or 0, at32.get('ms_avg') or 0
print(f'  frame ms: none {b}, 16 areas {a16}, 32 areas {a32}')
e.check(a16 <= b * 1.25 + 2.0 and a32 <= b * 1.25 + 2.0, f'frame time with the cap reached stays close to none ({b} → {a16} / {a32} ms)')
sys.exit(1 if e.done() else 0)
