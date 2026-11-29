"""Windows, finder and copies through real input (QA 34, 35, 37, 39).

usage: ux_windows.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre, dist

e = Ed()
e.wait_loaded()
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])


def view():
    return e.ui().get('view_rect') or [78, 38, 1228, 874]


def vp(fx, fy):
    v = view()
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def fresh():
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.call(cmd='camera', **CAM)
    e.inp({'move': vp(0.5, 0.02)}, frames=4)


def find_prop():
    for fy in (0.55, 0.65, 0.45, 0.75, 0.35):
        for fx in (0.6, 0.75, 0.85, 0.4, 0.3, 0.5, 0.2):
            p = vp(fx, fy)
            e.inp({'move': p}, frames=4)
            for i in e.ui().get('hover_ids') or []:
                ent = e.ent(i)
                if ent and ent.get('class', '').startswith('prop_'):
                    return p, i
    return None, None


def selected():
    return [x['id'] for x in e.call(cmd='list', selected=True, limit=20)['entities']]


# ---------------------------------------------------------------- 39: Ctrl+D puts the copy beside, not into the original
fresh()
p, pid = find_prop()
e.check(pid is not None, '39 a prop under the pointer')
if pid:
    e.click(p)
    o0 = e.ent(pid)['origin']
    e.inp({'key_down': 'Control'}, {'key': 'd'}, {'key_up': 'Control'}, frames=6)
    s = selected()
    e.check(len(s) == 1 and s[0] != pid, f'39 Ctrl+D selected a new copy ({s})')
    if len(s) == 1 and s[0] != pid:
        o1 = e.ent(s[0])['origin']
        d = [o1[i] - o0[i] for i in range(3)]
        moved = [abs(x) > 0.5 for x in d]
        e.check(sum(moved) == 1 and max(abs(x) for x in d) >= 32, f'39 the copy stands beside along one axis, clear of the original ({d})')
        e.shot('39_copy_beside')
        e.call(cmd='undo')

# ---------------------------------------------------------------- 37: the finder's arrows stay put
fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    e.inp({'key_down': 'Shift'}, {'key': 'f'}, {'key_up': 'Shift'}, frames=8)
    f = e.ui().get('finder')
    e.check(f is not None, f'37 Shift+F starts «где на карте» ({f})')
    a = e.mark('finder:next')
    if a:
        e.inp({'click_at': centre(a)}, frames=10)
        b = e.mark('finder:next')
        e.check(b is not None and abs(b[0] - a[0]) < 1.5, f'37 «следующая» stays under the pointer after a step ({a} -> {b})')
        e.inp({'click_at': centre(b)}, frames=10)
        c = e.mark('finder:next')
        e.check(c is not None and abs(c[0] - a[0]) < 1.5, f'37 and after the second step ({c})')
        e.shot('37_finder_step')
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)

# ---------------------------------------------------------------- 34: the map window: Esc closes it, staleness in words
fresh()
e.inp({'move': vp(0.5, 0.5)}, {'key': 'm'}, frames=6)
e.check(e.status()['minimap']['show'], '34 M opens the map from above')
for _ in range(80):
    if e.status()['minimap']['ready']:
        break
    time.sleep(0.25)
time.sleep(0.5)
e.settle(4)
e.shot('34_map_window')
p, pid = find_prop()
if pid:
    e.click(p)
    e.inp({'key': 'End'}, frames=6)
    e.inp({'move': vp(0.5, 0.02)}, frames=6)
    e.check(e.mark('mm:redraw') is not None, '34 after an edit the window says the picture is out of date')
    e.shot('34_map_stale')
    e.call(cmd='undo')
    # 35: drag the window by its title over the selected thing; the handles must stay under the window
    h = e.ui()['handles']
    hc = h.get('centre') if isinstance(h, dict) else None
    title = e.mark('mm:redraw') or e.mark('mm:title')
    if hc and title:
        grab = [title[0] + 120, title[1] - 45 * (e.ui().get('zoom') or 1.0)]
        e.drag(grab, [hc[0] - 40, hc[1] - 60], frames=14)
        e.shot('35_handles_under_window')
e.call(cmd='select', clear=True)
e.inp({'move': vp(0.6, 0.6)}, {'key': 'Escape'}, frames=6)
e.check(not e.status()['minimap']['show'], '34 Esc closes the map window')

# ---------------------------------------------------------------- 35: problems window rows take clicks across the whole button
fresh()
e.call(cmd='ui', problems=True)
for _ in range(40):
    if e.ui().get('problems'):
        break
    time.sleep(0.25)
e.settle(6)
rects = e.ui().get('rects', {})
fixes = sorted((k for k in rects if k.startswith('problem:fix:')), key=lambda k: rects[k][1])
e.check(bool(fixes), f'35 rows with a fix button ({len(fixes)})')
if fixes:
    r = rects[fixes[0]]
    pid = int(fixes[0].rsplit(':', 1)[1])
    before = e.call(cmd='history')['undo']
    e.inp({'move': [r[2] - 2, (r[1] + r[3]) / 2]}, {'wait': 3}, {'click': 'left'}, frames=8)
    after = e.call(cmd='history')['undo']
    e.check(len(after) == len(before) + 1, f'35 a click on the right edge of a row fix applies it ({len(before)} -> {len(after)})')
    e.shot('35_problems_fix')
    if len(after) > len(before):
        e.call(cmd='undo')
    sk = [k for k in e.ui().get('rects', {}) if k.startswith('problem:skip:')]
    e.check(bool(sk), '35 each row can be dismissed («это не проблема»)')
e.inp({'key': 'Escape'}, frames=3)

sys.exit(1 if e.done() else 0)
