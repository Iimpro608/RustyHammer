"""Move/turn handles and direct drag, through real input messages. usage: hd.py <tag>"""
import json, math, socket, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
SHOTS = SB + '/sb3/shots'
TAG = sys.argv[1] if len(sys.argv) > 1 else 's100'
sock = socket.create_connection(('127.0.0.1', 27735))
f = sock.makefile('rwb')
n = 0
fails = []
PROP = 38672


def call(**cmd):
    global n
    n += 1
    cmd['id'] = n
    f.write((json.dumps(cmd) + '\n').encode())
    f.flush()
    r = json.loads(f.readline())
    if not r['ok']:
        raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
    return r['result']


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        fails.append(msg)


def settle(frames=3):
    while call(cmd='status')['input_pending']:
        time.sleep(0.02)
    call(cmd='input', steps=[{'wait': frames}])
    while call(cmd='status')['input_pending']:
        time.sleep(0.02)


def inp(*steps, frames=3):
    call(cmd='input', steps=list(steps))
    settle(frames)


def ui():
    return call(cmd='ui')


def hd():
    return ui()['handles']


def org(i=PROP):
    return call(cmd='list', query=str(i), limit=5)['entities'][0]


def undo_n():
    return call(cmd='status')['undo']


def shot(name):
    call(cmd='window_shot', path=f'{SHOTS}/h_{TAG}_{name}.png')


def lerp(a, b, t):
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]


def perp_off(a, b, t, d):
    """A point a fraction t along a->b, d pixels to the side."""
    p = lerp(a, b, t)
    dx, dy = b[0] - a[0], b[1] - a[1]
    l = math.hypot(dx, dy) or 1
    return [p[0] - dy / l * d, p[1] + dx / l * d]


def reset():
    inp({'key_up': 'Shift'}, {'key_up': 'Control'}, {'key_up': 'Alt'}, {'release': 'left'}, frames=2)
    call(cmd='brush', op='clear')
    call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])
    call(cmd='select', ids=[PROP])
    call(cmd='tool', name='move')
    inp({'move': [300, 700]}, frames=4)


while not call(cmd='status').get('loaded'):
    time.sleep(1)
zoom = ui()['zoom']
print('zoom', zoom)

# ---- hover: a point beside the drawn arrow still counts (wide hit capsule)
reset()
h = hd()
c, tips = h['centre'], h['tips']
for i, name in enumerate('xyz'):
    if not tips[i]:
        check(False, f'arrow {name} not shown')
        continue
    p = perp_off(c, tips[i], 0.7, 9 * zoom)
    inp({'move': p}, frames=2)
    check(hd()['hover'] == name, f'hover {name} at 9 pt beside the arrow: {hd()["hover"]}')
p = perp_off(c, tips[0], 0.7, 9 * zoom)
inp({'move': p}, frames=2)
shot('hover_x')
inp({'move': c}, frames=2)
check(hd()['hover'] == 'centre', f'hover centre: {hd()["hover"]}')
for k, name in enumerate(['xy', 'xz', 'yz']):
    q = h['planes'][k]
    if q:
        inp({'move': q}, frames=2)
        check(hd()['hover'] == name, f'hover plane {name}: {hd()["hover"]}')
# the bar above the selection keeps clear of the handles
u = ui()
bars = [v for k, v in u['rects'].items() if k.startswith('bar:')]
pts = [c] + [t for t in tips if t]
lowest_bar = max(b[3] for b in bars) if bars else None
top_handle = min(p[1] for p in pts)
check(bars and lowest_bar < top_handle - 4, f'bar clear of the handles: bar bottom {lowest_bar}, handles top {top_handle:.0f}')

# ---- drag along X: only X changes, the readout shows it, one undo step
reset()
o0 = org()['origin']
u0 = undo_n()
h = hd()
c, tx = h['centre'], h['tips'][0]
a = perp_off(c, tx, 0.75, 6 * zoom)
b = [a[0] + (tx[0] - c[0]) * 1.2, a[1] + (tx[1] - c[1]) * 1.2]
inp({'move': a}, {'press': 'left'}, {'drag': {'to': b, 'frames': 10}}, frames=2)
mid = hd()
shot('drag_x')
check(mid['drag'] == 'x' and mid['readout'] and 'сдвиг' in mid['readout'], f'drag x live: {mid["drag"]} / {mid["readout"]}')
inp({'release': 'left'}, frames=4)
o1 = org()['origin']
check(abs(o1[0] - o0[0]) > 8 and abs(o1[1] - o0[1]) < 0.5 and abs(o1[2] - o0[2]) < 0.5, f'x drag moved only X: {o0} -> {o1}')
check(undo_n() == u0 + 1, f'one undo step: {u0} -> {undo_n()}')
call(cmd='undo')

# ---- drag up the Z arrow
reset()
o0 = org()['origin']
h = hd()
c, tz = h['centre'], h['tips'][2]
a = lerp(c, tz, 0.8)
inp({'move': a}, {'press': 'left'}, {'drag': {'to': [a[0], a[1] - 60 * zoom], 'frames': 8}}, {'release': 'left'}, frames=4)
o1 = org()['origin']
check(o1[2] - o0[2] > 8 and abs(o1[0] - o0[0]) < 0.5, f'z drag lifts: {o0} -> {o1}')
call(cmd='undo')

# ---- ground square: X and Y change, height kept
reset()
o0 = org()['origin']
q = hd()['planes'][0]
inp({'move': q}, {'press': 'left'}, {'drag': {'to': [q[0] + 70 * zoom, q[1] + 30 * zoom], 'frames': 8}}, {'release': 'left'}, frames=4)
o1 = org()['origin']
check(abs(o1[2] - o0[2]) < 0.5 and math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 10, f'xy square: {o0} -> {o1}')
call(cmd='undo')

# ---- Esc and right button cancel a drag
for how in ['esc', 'rmb']:
    reset()
    o0 = org()['origin']
    u0 = undo_n()
    q = hd()['planes'][0]
    inp({'move': q}, {'press': 'left'}, {'drag': {'to': [q[0] + 80 * zoom, q[1]], 'frames': 6}}, frames=2)
    inp({'key': 'Escape'} if how == 'esc' else {'click': 'right'}, frames=2)
    inp({'release': 'left'}, frames=3)
    o1 = org()['origin']
    st = call(cmd='status')
    check(o1 == o0 and st['undo'] == u0 and st['selection'] == [PROP], f'{how} cancels: {o0} -> {o1}, undo {u0}->{st["undo"]}, selection {st["selection"]}')

# ---- direct drag: press on the body (not a handle), it slides over the ground keeping its height above it
reset()
call(cmd='select', clear=True)
settle(2)
spot = None
BODY = None
for y in range(380, 820, 40):
    for x in range(300, 1100, 40):
        inp({'move': [x, y]}, frames=1)
        ids = ui()['hover_ids'][:1]
        if ids:
            e = org(ids[0])
            if e.get('model') and e['class'].startswith('prop'):
                spot, BODY = [x, y], ids[0]
                break
    if spot:
        break
print('body test on', BODY, spot)
call(cmd='select', clear=True)
settle(2)
if not spot:
    check(False, 'no spot on the body away from the handles')
else:
    o0 = org(BODY)['origin']
    gz0 = call(cmd='raycast', pos=[o0[0], o0[1], o0[2] + 300], dir=[0, 0, -1], skip=[BODY]) if False else None
    inp({'move': spot}, {'press': 'left'}, {'drag': {'to': [spot[0] + 90 * zoom, spot[1] + 40 * zoom], 'frames': 10}}, frames=2)
    mid = hd()
    shot('drag_body')
    check(mid['drag'] == 'body', f'press on the body starts a body drag (unselected before): {mid["drag"]}')
    inp({'release': 'left'}, frames=4)
    o1 = org(BODY)['origin']
    st = call(cmd='status')
    check(st['selection'] == [BODY] and math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 20, f'body drag moved and selected it: {o0} -> {o1}, sel {st["selection"]}')
    call(cmd='undo')
    # a short click selects and does not move
    call(cmd='select', clear=True)
    settle(2)
    inp({'move': spot}, frames=2)
    o0 = org(BODY)['origin']
    inp({'move': spot}, {'press': 'left'}, {'drag': {'to': [spot[0] + 2, spot[1] + 1], 'frames': 2}}, {'release': 'left'}, frames=4)
    st = call(cmd='status')
    check(st['selection'] == [BODY] and org(BODY)['origin'] == o0, f'short click selects, no move: sel {st["selection"]}, {o0} -> {org(BODY)["origin"]}')
    # with it selected, aim at the body away from its handles
    for r in range(0, 80, 6):
        hit_ = None
        for k in range(12):
            ang = k / 12 * math.tau
            p = [spot[0] + math.cos(ang) * r, spot[1] + math.sin(ang) * r]
            inp({'move': p}, frames=1)
            u = ui()
            if u['handles']['hover'] is None and u['hover_ids'][:1] == [BODY]:
                hit_ = p
                break
        if hit_:
            spot = hit_
            break
    # Shift: one ground axis
    o0 = org(BODY)['origin']
    inp({'key_down': 'Shift'}, {'move': spot}, {'press': 'left'}, {'drag': {'to': [spot[0] + 90 * zoom, spot[1] + 25 * zoom], 'frames': 10}}, {'release': 'left'}, {'key_up': 'Shift'}, frames=4)
    o1 = org(BODY)['origin']
    dx, dy = o1[0] - o0[0], o1[1] - o0[1]
    check(min(abs(dx), abs(dy)) < 0.5 and max(abs(dx), abs(dy)) > 10, f'shift keeps one axis: dx {dx:.1f} dy {dy:.1f}')
    call(cmd='undo')
    # Ctrl: without snapping
    o0 = org(BODY)['origin']
    inp({'key_down': 'Control'}, {'move': spot}, {'press': 'left'}, {'drag': {'to': [spot[0] + 77 * zoom, spot[1] + 33 * zoom], 'frames': 10}}, {'release': 'left'}, {'key_up': 'Control'}, frames=4)
    o1 = org(BODY)['origin']
    dx, dy = o1[0] - o0[0], o1[1] - o0[1]
    check((dx or dy) and (abs(dx - round(dx)) > 0.01 or abs(dy - round(dy)) > 0.01), f'ctrl moves off the grid: dx {dx:.2f} dy {dy:.2f}')
    call(cmd='undo')
    # Alt during the drag lifts (Alt at the press makes a copy instead)
    o0 = org(BODY)['origin']
    inp({'move': spot}, {'press': 'left'}, {'drag': {'to': [spot[0] + 1, spot[1] - 2], 'frames': 3}}, {'key_down': 'Alt'}, {'drag': {'to': [spot[0] + 3, spot[1] - 70 * zoom], 'frames': 10}}, {'release': 'left'}, {'key_up': 'Alt'}, frames=4)
    o1 = org(BODY)['origin']
    check(o1[2] - o0[2] > 8 and math.hypot(o1[0] - o0[0], o1[1] - o0[1]) < 0.5, f'alt lifts: {o0} -> {o1}')
    call(cmd='undo')

# ---- turn: ring, in steps of the angle setting
reset()
call(cmd='tool', name='rotate')
inp({'move': [300, 700]}, frames=3)
h = hd()
ring = h['ring']
check(ring is not None and len(ring) >= 6, f'ring shown: {ring and len(ring)} sample points')
if ring:
    c = h['centre']
    a = ring[2]
    for cand in [ring[2]] + ring:
        inp({'move': cand}, frames=2)
        u_ = ui()
        print('  try', [round(v) for v in cand], u_['handles']['hover'], 'over_ui', u_['over_ui'], 'pick', u_['pick'] is not None, 'popup', u_['popup_open'])
        if u_['handles']['hover'] == 'ring':
            a = cand
            break
    print('ring grabbed at', a, 'samples', ring)
    check(hd()['hover'] == 'ring', f'hover ring: {hd()["hover"]}')
    shot('hover_ring')
    y0 = org()['angles'][1]
    # around the centre, a quarter or so, with Ctrl
    pts = []
    r0 = math.hypot(a[0] - c[0], a[1] - c[1])
    a0 = math.atan2(a[1] - c[1], a[0] - c[0])
    step = call(cmd='view').get('angle_snap') or 5
    steps = [{'press': 'left'}]
    for k in range(1, 11):
        ang = a0 + k * 0.09
        steps.append({'move': [c[0] + math.cos(ang) * r0, c[1] + math.sin(ang) * r0]})
    inp(*steps, frames=2)
    mid = hd()
    shot('drag_ring')
    check(mid['drag'] == 'ring' and mid['readout'] and '°' in mid['readout'], f'ring readout: {mid["readout"]}')
    inp({'release': 'left'}, frames=4)
    y1 = org()['angles'][1]
    d = (y1 - y0 + 540) % 360 - 180
    check(abs(d) > 4 and abs(d / step - round(d / step)) < 0.01, f'turn in {step}° steps: {y0} -> {y1} ({d:+.2f})')
    if abs(d) > 0.01:
        call(cmd='undo')

# ---- brushes: the centre handle moves a brush selection, one edit
reset()
call(cmd='select', clear=True)
call(cmd='brush', op='select', brush=37558)
call(cmd='tool', name='move')
inp({'move': [300, 700]}, frames=4)
h = hd()
if not h['centre']:
    check(False, 'no handles on the brush selection')
else:
    st0 = call(cmd='status')
    q = h['planes'][0] or h['centre']
    inp({'move': q}, {'press': 'left'}, {'drag': {'to': [q[0] + 60 * zoom, q[1] + 20 * zoom], 'frames': 8}}, frames=2)
    shot('drag_brush')
    inp({'release': 'left'}, frames=6)
    st1 = call(cmd='status')
    check(st1['undo'] == st0['undo'] + 1 and st1['changed_brushes'] > st0['changed_brushes'], f'brush move is one edit: undo {st0["undo"]}->{st1["undo"]}, changed brushes {st0["changed_brushes"]}->{st1["changed_brushes"]}')
    call(cmd='undo')
    call(cmd='brush', op='clear')

reset()
call(cmd='select', clear=True)
print('FAILS:', fails)
