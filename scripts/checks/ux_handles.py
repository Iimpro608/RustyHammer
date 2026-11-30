"""Handles and picking through real input (QA 7, 15, 16, 29, 38; body drag with Shift / Alt; large handles).

usage: ux_handles.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time, math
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


def fresh(cam=CAM):
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.call(cmd='settings', set={'handle_size': 1.0})
    e.call(cmd='camera', **cam)
    # the «Неизвестное, сохранено как есть» note sits over the top left of the view, where a tall tree's Z tip lands
    ok = (e.ui().get('rects') or {}).get('foreign:ok')
    if ok:
        e.inp({'move': centre(ok)}, {'wait': 2}, {'click': 'left'}, frames=6)
    e.inp({'move': vp(0.5, 0.02)}, frames=4)



def find_prop(cls='prop_static'):
    # models stream in after the camera jumps: hovering finds nothing until they are drawn
    for _ in range(4):
        for fy in (0.55, 0.65, 0.45, 0.75, 0.35):
            for fx in (0.25, 0.3, 0.2, 0.6, 0.75, 0.85, 0.4, 0.5):
                p = vp(fx, fy)
                e.inp({'move': p}, frames=4)
                for i in e.ui().get('hover_ids') or []:
                    ent = e.ent(i)
                    if ent and ent.get('class', '') == cls and 'tree' in (ent.get('model') or ''):
                        return p, i
        e.settle(60)
    return None, None


def oz(i):
    return e.ent(i)['origin'][2]


# ---------------------------------------------------------------- 7: click, then drag the middle of a thing
fresh()
p, pid = find_prop()
e.check(pid is not None, f'7 a tree under the pointer ({pid})')
if pid:
    z0 = oz(pid)
    o0 = e.ent(pid)['origin']
    e.click(p)
    e.inp({'move': p}, frames=4)
    h = e.ui()['handles']
    e.shot('7_selected')
    e.check(h['hover'] not in ('x', 'y', 'z'), f'7 the middle of the selected tree does not offer an arrow (hover {h["hover"]})')
    e.drag(p, [p[0] + 120, p[1] + 40], frames=14)
    lp = e.ui()['handles']['last_press']
    o1 = e.ent(pid)['origin']
    e.check(lp and lp['part'] is None, f'7 the press went to the body, not a handle ({lp})')
    e.check(abs(o1[2] - z0) < 64, f'7 the tree stays on the ground: z {z0:.0} -> {o1[2]:.0}')
    e.check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 30, f'7 the tree moved over the ground {o0[:2]} -> {o1[:2]}')
    e.shot('7_after_drag')
    e.call(cmd='undo')
    # the arrow tip still takes the arrow
    e.click(p)
    e.inp({'move': p}, frames=3)
    h = e.ui()['handles']
    tz = h['tips'][2] if h['tips'] else None
    if tz:
        e.inp({'move': tz}, frames=3)
        e.shot('7_z_tip')
        print('  7 tip', tz, 'ui', {k: e.ui().get(k) for k in ('over_ui', 'hover_mark')})
        e.check(e.ui()['handles']['hover'] == 'z', f'7 the Z arrow tip still offers Z ({e.ui()["handles"]["hover"]})')

# ---------------------------------------------------------------- body drag with Shift and Alt
fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    o0 = e.ent(pid)['origin']
    e.inp({'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [p[0] + 15, p[1] + 2], 'frames': 3}},
          {'key_down': 'Shift'}, {'drag': {'to': [p[0] + 130, p[1] + 25], 'frames': 10}}, {'wait': 2}, {'release': 'left'}, {'key_up': 'Shift'}, frames=4)
    o1 = e.ent(pid)['origin']
    d = [o1[0] - o0[0], o1[1] - o0[1]]
    e.check(min(abs(d[0]), abs(d[1])) < 1.0 and max(abs(d[0]), abs(d[1])) > 20, f'B Shift keeps the body drag on one ground axis: d {d[0]:.0} {d[1]:.0}')
    e.call(cmd='undo')
    e.click(p)
    o0 = e.ent(pid)['origin']
    # Alt pressed in the drag lifts the thing itself
    n0 = e.call(cmd='list', limit=1)['total']
    e.inp({'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [p[0], p[1] - 3], 'frames': 3}}, {'wait': 2},
          {'key_down': 'Alt'}, {'wait': 2}, {'drag': {'to': [p[0], p[1] - 90], 'frames': 12}}, {'wait': 2}, {'release': 'left'}, {'key_up': 'Alt'}, frames=4)
    o1 = e.ent(pid)['origin']
    n1 = e.call(cmd='list', limit=1)['total']
    e.check(o1[2] - o0[2] > 20 and math.hypot(o1[0] - o0[0], o1[1] - o0[1]) < 8, f'B Alt in the drag lifts the body: dz {o1[2] - o0[2]:.0f}, dxy {math.hypot(o1[0] - o0[0], o1[1] - o0[1]):.0f}')
    e.check(n1 == n0, f'B Alt in the drag makes no copy ({n0} -> {n1})')
    e.shot('B_alt_lift')
    e.call(cmd='undo')
    # Alt held at the press copies: the original stays, the copy goes where the drag ends
    e.click(p)
    o0 = e.ent(pid)['origin']
    e.inp({'move': p}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [p[0] + 120, p[1] + 30], 'frames': 12}},
          {'wait': 2}, {'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=6)
    o1 = e.ent(pid)['origin']
    n2 = e.call(cmd='list', limit=1)['total']
    sel = e.call(cmd='list', selected=True, limit=2)['entities']
    e.check(n2 == n0 + 1, f'B Alt at the press makes one copy ({n0} -> {n2})')
    e.check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) < 0.5, f'B the original stays put ({o0[:2]} -> {o1[:2]})')
    if sel and sel[0]['id'] != pid:
        c = sel[0]['origin']
        e.check(math.hypot(c[0] - o0[0], c[1] - o0[1]) > 30, f'B the copy stands where the drag ended ({c[:2]})')
    else:
        e.check(False, f'B the copy is selected ({sel and sel[0]["id"]})')
    e.shot('B_alt_copy')
    e.call(cmd='undo')
    e.check(e.call(cmd='list', limit=1)['total'] == n0, 'B one undo takes the copy away')

# ---------------------------------------------------------------- large handles: the click spot stays clickable
fresh()
p, pid = find_prop()
if pid:
    e.call(cmd='settings', set={'handle_size': 2.0})
    e.click(p)
    # the Z arrow wins over the thing along all of its drawn length (lifting is never out of reach):
    # the click spot is taken off it
    for dx, dy in ((0, 0), (40, 0), (-40, 0), (0, 40), (60, 30), (-60, 30), (0, -40)):
        q = [p[0] + dx, p[1] + dy]
        e.inp({'move': q}, frames=3)
        if e.ui()['handles'].get('hover') is None and pid in (e.ui().get('hover_ids') or []):
            p = q
            break
    o0 = e.ent(pid)['origin']
    e.drag(p, [p[0] + 100, p[1] + 30], frames=12)
    o1 = e.ent(pid)['origin']
    lp = e.ui()['handles']['last_press']
    e.check(lp and lp['part'] is None and abs(o1[2] - o0[2]) < 64, f'L with handles at 2x a drag from the click spot moves the body ({lp and lp["part"]}, dz {o1[2] - o0[2]:.0})')
    e.shot('L_big_handles')
    e.call(cmd='undo')
    e.call(cmd='settings', set={'handle_size': 1.0})


# ---------------------------------------------------------------- 16: structure square at yaw 45
def find_brush():
    for fy in (0.45, 0.5, 0.4, 0.55):
        for fx in (0.5, 0.55, 0.45, 0.6):
            q = vp(fx, fy)
            e.click(q)
            b = e.call(cmd='brush', op='info')
            if b.get('selected', 0) > 0 and not e.call(cmd='list', selected=True, limit=1)['entities']:
                return q
            e.call(cmd='brush', op='clear')
    return None


fresh()
b = find_brush()
if b:
    e.inp({'move': b}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=6)
    h = e.ui()['handles']
    sq = h['planes'][0] if h['planes'] else None
    e.check(sq is not None, f'16 the structure shows its XY square {sq}')
    if sq:
        e.inp({'move': sq}, frames=4)
        hv = e.ui()['handles']['hover']
        e.shot('16_xy_hover')
        e.check(hv == 'xy', f'16 the XY square takes the pointer at yaw 45 (hover {hv})')
        b0 = e.call(cmd='brush', op='info')['bounds']
        e.drag(sq, [sq[0] + 60, sq[1] + 20], frames=10)
        b1 = e.call(cmd='brush', op='info')['bounds']
        e.check(abs(b1[0][2] - b0[0][2]) < 1 and abs(b1[0][0] - b0[0][0]) + abs(b1[0][1] - b0[0][1]) > 8, f'16 the structure moved level: lo {b0[0]} -> {b1[0]}')
        e.call(cmd='undo')
    e.call(cmd='brush', op='clear')


# ---------------------------------------------------------------- 15: double click on a small brush
def small_brush():
    best = None
    for fy in (0.3, 0.4, 0.5, 0.6, 0.7, 0.8):
        for fx in (0.15, 0.25, 0.35, 0.45, 0.55, 0.65, 0.75, 0.85):
            q = vp(fx, fy)
            e.click(q)
            info = e.call(cmd='brush', op='info')
            if info.get('selected') == 1 and not e.call(cmd='list', selected=True, limit=1)['entities']:
                lo, hi = info['bounds']
                size = max(hi[i] - lo[i] for i in range(3))
                if best is None or size < best[1]:
                    best = (q, size)
            e.call(cmd='brush', op='clear')
            e.call(cmd='select', clear=True)
    return best


fresh()
sb = small_brush()
e.check(sb is not None, f'15 a single brush found ({sb})')
if sb:
    q = sb[0]
    n0 = len(e.call(cmd='history')['undo'])
    e.inp({'move': q}, {'wait': 2}, {'click': 'left'}, {'wait': 3}, {'click': 'left'}, frames=6)
    info = e.call(cmd='brush', op='info')
    lp = e.ui()['handles']['last_press']
    e.shot('15_double_click')
    e.check(info.get('structure') or info.get('selected', 0) > 1, f'15 a double click on a {sb[1]:.0}-unit brush selects its structure (selected {info.get("selected")}, last press {lp})')
    e.check(len(e.call(cmd='history')['undo']) == n0, '15 the double click moved nothing')
    e.call(cmd='brush', op='clear')

# ---------------------------------------------------------------- 38: a turn by the ring is a turn in the history
fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    e.inp({'move': vp(0.5, 0.02)}, {'key': 'e'}, frames=4)
    ring = e.ui()['handles']['ring']
    e.check(bool(ring), '38 the turning ring is shown')
    if ring:
        a, b = ring[0], ring[2]
        e.drag(a, b, frames=12)
        h = e.call(cmd='history')['undo']
        e.check(h and h[-1]['label'] == 'Поворот', f'38 the ring turn is listed as «Поворот» ({h[-1]["label"] if h else None})')
        e.call(cmd='undo')
    e.inp({'key': 'Escape'}, frames=2)

# ---------------------------------------------------------------- 29: the pick list does not take the next drag
fresh()
# two barrels on one spot in the middle of the view
# a model already used on the map: a just-placed banned one brings its problem card up beside it
B = next(x['model'] for x in e.call(cmd='list', query='tree', limit=50)['entities'] if x.get('class') == 'prop_static')
o = e.call(cmd='place', model=B)['entity']['origin']
e.call(cmd='place', model=B, pos=o, ground=False)
e.settle(6)
c0 = e.ui()['handles']['centre'] or vp(0.6, 0.5)
e.call(cmd='select', clear=True)
e.settle(4)
stack = None
for _ in range(4):
    for dy in range(-10, -200, -8):
        for dx in (0, -6, 6):
            q = [c0[0] + dx, c0[1] + dy]
            e.inp({'move': q}, frames=3)
            ids = e.ui().get('hover_ids') or []
            if len(ids) > 1:
                # the press a little right and below must land on the same thing
                e.inp({'move': [q[0] + 30, q[1] + 22]}, frames=3)
                if (e.ui().get('hover_ids') or [None])[0] == ids[0]:
                    stack = q
                    break
        if stack:
            break
    if stack:
        break
    # the just-placed model may not be drawn yet
    e.settle(60)
e.check(stack is not None, f'29 a spot with several things under it {stack}')
if stack:
    e.click(stack)
    e.rclick(stack)
    r = next((v for k, v in e.ui()['rects'].items() if k.startswith('ctx:Что здесь')), None)
    e.check(r is not None, '29 «Что здесь…» in the menu')
    if r:
        e.inp({'click_at': centre(r)}, frames=5)
    u = e.ui()
    e.check(u.get('pick') is not None and u['rects'].get('pick:0') is not None, '29 the pick list is on screen')
    e.shot('29_pick_open')
    sel = u['pick']['ids'][u['pick']['cur']] if u.get('pick') else None
    if sel:
        o0 = e.ent(sel)['origin']
        a = [stack[0] + 30, stack[1] + 22]
        # back on the thing (the menu row it was opened from lies over the list), then press beside it
        e.inp({'move': stack}, frames=4)
        e.inp({'move': a}, {'press': 'left'}, frames=2)
        lp = e.ui()['handles']['last_press']
        e.check(lp is not None and dist(lp['at'], a) < 1.0, f'29 a quick press where the list lies goes to the view ({lp})')
        e.inp({'drag': {'to': [a[0] + 90, a[1] + 30], 'frames': 10}}, {'wait': 2}, {'release': 'left'}, frames=4)
        o1 = e.ent(sel)['origin']
        e.check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 10, f'29 that press drags the chosen thing ({o0[:2]} -> {o1[:2]})')
        e.check(e.ui().get('pick') is None, '29 the drag closed the list')
        e.shot('29_after_drag')
        e.call(cmd='undo')
        # resting on the list arms it
        e.rclick(stack)
        r = next((v for k, v in e.ui()['rects'].items() if k.startswith('ctx:Что здесь')), None)
        if r:
            e.inp({'click_at': centre(r)}, frames=5)
        r = e.ui()['rects'].get('pick:1')
        if r:
            e.inp({'move': centre(r)}, {'wait': 30}, frames=3)
            e.inp({'click': 'left'}, frames=4)
            u = e.ui()
            e.check(u.get('pick') is not None and u['pick']['cur'] == 1, f'29 after resting on the list its rows take clicks ({u.get("pick")})')

sys.exit(1 if e.done() else 0)
