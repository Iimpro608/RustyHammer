"""Overlay clicks through real input messages: floating bar, pick list, top menus."""
import json, socket, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
SHOTS = SB + '/sb3/shots'
sock = socket.create_connection(('127.0.0.1', int(sys.argv[1]) if len(sys.argv) > 1 else 27735))
f = sock.makefile('rwb')
n = 0
fails = []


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


def ui():
    return call(cmd='ui')


def settle(frames=3):
    while call(cmd='status')['input_pending']:
        time.sleep(0.03)
    call(cmd='input', steps=[{'wait': frames}])
    while call(cmd='status')['input_pending']:
        time.sleep(0.03)


def inp(*steps, frames=3):
    call(cmd='input', steps=list(steps))
    settle(frames)


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def sel():
    return call(cmd='select', ids=None)['ids'] if False else call(cmd='status').get('selected_ids') or call(cmd='status').get('selection', [])


while not call(cmd='status').get('loaded'):
    time.sleep(1)
call(cmd='brush', op='clear')
call(cmd='select', clear=True)
call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])
inp({'move': [700, 300]})
call(cmd='tool', name='select') if False else None

# 1. floating bar: each button acts and the bar stays
PROP = 38672
for btn, want in [('bar:tool.move', 'tool'), ('bar:sel.ground', 'history'), ('bar:sel.duplicate', 'history'), ('bar:tool.rotate', 'tool')]:
    call(cmd='select', ids=[PROP])
    settle(4)
    u = ui()
    rects = u['rects']
    if btn not in rects:
        check(False, f'{btn}: bar not shown ({[k for k in rects if k.startswith("bar:")]})')
        continue
    before = call(cmd='status')
    hist0 = before['undo']
    inp({'click_at': centre(rects[btn])}, frames=4)
    after = call(cmd='status')
    u2 = ui()
    still = any(k.startswith('bar:') for k in u2['rects'])
    selected = after['selection_count']
    hist1 = after['undo']
    if want == 'tool':
        acted = u2['tool'].lower() == btn.split('.')[-1]
    else:
        acted = hist1 != hist0
    check(acted and still and selected >= 1, f'{btn}: acted={acted} (tool {u2.get("tool")}, undo {hist0}->{hist1}), bar still there={still}, selected={selected}')
    if want == 'history':
        try:
            call(cmd='undo')
        except RuntimeError:
            pass
    if btn == 'bar:tool.rotate':
        call(cmd='shot', path=f'{SHOTS}/o1_bar_after_click.png') if False else None
call(cmd='tool', tool='select') if False else None

# 2. pick list: two markers that overlap -> click opens the list, clicking a row selects that thing
call(cmd='select', clear=True)
settle(3)
best = None
call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])
settle(4)
for y in range(160, 820, 45):
    for x in range(140, 1200, 50):
        inp({'move': [x, y]}, frames=2)
        h = ui()['hover_ids']
        if len(h) >= 2:
            best = ([x, y], h[0], h[1])
            break
    if best:
        break
if not best:
    check(False, 'no overlapping markers found for the pick list')
else:
    at, a, b = best
    inp({'move': at}, {'wait': 2}, {'click': 'left'}, frames=4)
    u = ui()
    pick = u.get('pick')
    check(pick is not None and len(pick['ids']) >= 2, f'click on two markers opens the list: {pick and pick["ids"][:4]}')
    if pick:
        k = 1
        row = u['rects'].get(f'pick:{k}')
        want = pick['ids'][k]
        inp({'click_at': centre(row)}, frames=4)
        st = call(cmd='status')
        u = ui()
        got = st['selection']
        check(u.get('pick') is not None, 'the list stays open after choosing a row')
        check(got == [want], f'row {k} selected: want {want}, got {got}')
        call(cmd='window_shot', path=f'{SHOTS}/o2_pick_row.png')
        inp({'key': 'Escape'})

# 3. top menus: open with a click, move over the items, stays open; hover a neighbour header switches
call(cmd='select', clear=True)
settle(2)
rects = ui()['rects']
names = [k[5:] for k in rects if k.startswith('menu:') and k != 'menu:Карта сверху']
print('menus:', names)
for name in names:
    r = rects.get(f'menu:{name}')
    if not r:
        check(False, f'menu {name}: header not marked')
        continue
    inp({'move': centre(r)}, {'wait': 1}, {'click': 'left'}, frames=3)
    open1 = ui()['popup_open']
    # down into the list, slowly, item by item
    x = r[0] + 30
    inp({'drag': {'to': [x, r[3] + 12], 'frames': 3}}, {'drag': {'to': [x, r[3] + 140], 'frames': 12}}, frames=3)
    open2 = ui()['popup_open']
    check(open1 and open2, f'menu {name}: open on click={open1}, still open after moving over items={open2}')
    if name in ('Вид', 'Места'):
        call(cmd='window_shot', path=f'{SHOTS}/o3_menu_open.png')
    inp({'key': 'Escape'}, frames=3)
    check(not ui()['popup_open'], f'menu {name}: Esc closes it')
# the menu does not move when the save note changes
r0 = ui()['rects']['menu:Места']
call(cmd='select', ids=[PROP])
call(cmd='nudge', ids=None, delta=[0, 0, 1]) if False else None
call(cmd='transform', items=[{'id': PROP, 'origin': [-12663, 4, -118]}])
settle(3)
r1 = ui()['rects']['menu:Места']
call(cmd='undo')
check(abs(r0[0] - r1[0]) < 0.5, f'menu header x before/after an edit: {r0[0]:.1f} / {r1[0]:.1f}')
# a click while a menu is open closes it and does nothing to the world
inp({'move': centre(r0)}, {'wait': 1}, {'click': 'left'}, frames=3)
s0 = call(cmd='status')['selection']
inp({'move': [700, 500]}, {'wait': 1}, {'click': 'left'}, frames=4)
s1 = call(cmd='status')['selection']
check(not ui()['popup_open'] and s0 == s1, f'outside click closes the menu ({not ui()["popup_open"]}), selection kept {s0}->{s1}')
inp({'leave': None} if False else {'wait': 1})
print('FAILS:', fails)
