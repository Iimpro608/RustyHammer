"""Large interface sizes through real input (QA 36).

usage: ux_scale.py   (env WF_PORT, WF_SHOTS, WF_TAG)
The interface size setting is set over the port; what is checked is laid out by the frame after.
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()

for simple in (False, True):
    for sc in (1.2, 1.5, 2.0):
        e.call(cmd='settings', set={'ui_scale': sc, 'simple': simple})
        e.inp({'move': [700, 400]}, {'key': 'Escape'}, frames=8)
        u = e.ui()
        r = u.get('rects', {})
        v = u.get('view_rect')
        # the view sits between the top bar and the status line
        st = [0, v[3]] if v else None
        name = f'{"simple" if simple else "full"} {int(sc * 100)} %'
        for t in ('Сохранить', 'Собрать'):
            m = r.get(f'tool:{t}')
            e.check(m is not None and st is not None and m[3] <= st[1] + 1, f'36 {name}: «{t}» is on the strip ({m}, status {st and st[1]})')
        e.shot(f'36_strip_{"s" if simple else "f"}{int(sc * 100)}')
        if not simple:
            last = r.get('menu:2D')
            more = r.get('top:more')
            # the right-hand group starts after the menus: «Ещё» when folded, else two icons from the edge
            limit = more[0] if more else 1600 - 2 * 30 * sc - 10 * sc
            e.check(last is not None and last[2] <= limit, f'36 {name}: the menus end before the icons on the right ({last}, more {more})')
        if sc >= 1.5:
            e.inp({'key_down': 'Control'}, {'key': ','}, {'key_up': 'Control'}, frames=8)
            w = e.mark('win:settings')
            top = [0, 0, 0, v[1]] if v else None
            e.check(w is not None and top is not None and w[1] >= top[3] - 1, f'36 {name}: the settings window stays under the top bar ({w}, bar {top})')
            e.shot(f'36_settings_{"s" if simple else "f"}{int(sc * 100)}')
            e.inp({'key': 'Escape'}, frames=4)

e.call(cmd='settings', set={'ui_scale': 1.0, 'simple': False})
sys.exit(1 if e.done() else 0)
