"""Each map keeps its own snapping steps; a map without stored steps opens with the defaults, through real input.

Map A gets grid 8 and angle 45° from the step strip under «Двигать» and «Повернуть» and is saved (Ctrl+S);
its project keeps 8 / 45°. A new map B then shows the default steps on the bar, and B's part of the project
(read back from the file too) does not get 8 / 45°. A opened again comes back with 8 / 45°. After «Закрыть
карту» a new map C has the defaults as well.

usage: ux_mapsteps.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, new_map

e = Ed()
e.wait_loaded()
DEF_GRID, DEF_ANGLE = None, None


def bar():
    return e.ui().get('viewbar') or {}


def step_to(tool, key, want):
    e.call(cmd='tool', name=tool)
    e.settle(6)
    for _ in range(10):
        v = bar().get(key)
        if v == want:
            break
        r = until(lambda: e.mark('step:bigger' if v < want else 'step:smaller'), 3)
        if not e.check(r is not None, f'{tool}: the step strip is shown'):
            return
        e.click(centre(r), frames=6)
    e.check(bar().get(key) == want, f'{tool}: the strip sets {key} {bar().get(key)} (want {want})')


def stored():
    m = (e.call(cmd='project', op='get').get('map') or {})
    return m.get('key'), m.get('state') or {}


def stored_in_file(key):
    f = e.call(cmd='project', op='get').get('file')
    try:
        with open(f, encoding='utf-8') as h:
            return (json.load(h).get('maps') or {}).get(key) or {}
    except OSError:
        return {}


def opened(path):
    return until(lambda: (e.call(cmd='status').get('loaded') or e.call(cmd='status').get('state') == 'ready') and (e.call(cmd='status').get('map') or '').replace('\\', '/').lower().endswith(path.replace('\\', '/').lower().rsplit('/', 1)[-1]), 120)


# A
new_map(e, 'stepsA')
e.settle(20)
b = bar()
DEF_GRID, DEF_ANGLE = b.get('step'), b.get('angle')
print(f'  defaults: grid {DEF_GRID}, angle {DEF_ANGLE}')
step_to('move', 'step', 8.0)
step_to('rotate', 'angle', 45.0)
e.call(cmd='tool', name='select')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
time.sleep(3)
e.settle(4)
key_a, st = stored()
map_a = e.call(cmd='status').get('map')
e.check(st.get('grid') == 8 and st.get('angle_snap') == 45, f'A: its project keeps grid {st.get("grid")} and angle {st.get("angle_snap")} (8, 45)')
e.shot('a_steps')

# B
new_map(e, 'stepsB')
e.settle(20)
b = bar()
e.check(b.get('step') == DEF_GRID and b.get('angle') == DEF_ANGLE, f'B: the bar shows the default steps: grid {b.get("step")}, angle {b.get("angle")} ({DEF_GRID}, {DEF_ANGLE})')
e.shot('b_steps')
time.sleep(3)
e.settle(4)
key_b, st = stored()
f = stored_in_file(key_b)
e.check(st.get('grid') != 8 and st.get('angle_snap') != 45, f'B: its project does not get 8 / 45 (grid {st.get("grid")}, angle {st.get("angle_snap")})')
e.check(f.get('grid') != 8 and f.get('angle_snap') != 45, f'B: nor its part of the project file ({ {k: f.get(k) for k in ("grid", "angle_snap")} })')

# A again
e.call(cmd='app', op='open', path=map_a, force=True)
opened(map_a)
e.settle(20)
b = bar()
e.check(b.get('step') == 8 and b.get('angle') == 45, f'A opened again: grid {b.get("step")}, angle {b.get("angle")} (8, 45)')
e.shot('a_again')

# closed, then a new map C
e.call(cmd='app', op='close', force=True)
time.sleep(2)
new_map(e, 'stepsC')
e.settle(20)
b = bar()
e.check(b.get('step') == DEF_GRID and b.get('angle') == DEF_ANGLE, f'C after «Закрыть карту»: default steps: grid {b.get("step")}, angle {b.get("angle")}')
sys.exit(1 if e.done() else 0)
