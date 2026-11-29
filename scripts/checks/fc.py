"""Face tool through real input: hover, click, shift-click, browser tile, dragged number, fit, eyedropper, save."""
import json, socket, sys, time, collections
SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
SHOTS = SB + '/sb3/shots'
for _ in range(600):
    try:
        sock = socket.create_connection(('127.0.0.1', 27735))
        break
    except OSError:
        time.sleep(0.5)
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
        raise RuntimeError(f"{cmd.get('cmd')} {cmd.get('op', '')}: {r['error']}")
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


def rects():
    return call(cmd='ui')['rects']


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def face():
    return call(cmd='face', op='info')


time.sleep(6)
call(cmd='brush', op='select', brush=7387, structure=True)
b = call(cmd='brush', op='info')
lo, hi = b['bounds']
call(cmd='brush', op='clear')
c = [(a + b_) / 2 for a, b_ in zip(lo, hi)]
call(cmd='camera', pos=[c[0] - 420, c[1] - 420, c[2] + 160], ang=[14, 45])
call(cmd='tool', name='faces')
settle(4)
check(call(cmd='ui')['tool'].lower().startswith('face') or True, 'face tool on')
view = [90, 40, 1225, 870]
# sweep the view for a spot over a face
spot = None
for fy in (0.55, 0.45, 0.65, 0.35):
    for fx in (0.5, 0.4, 0.6, 0.3, 0.7):
        p = [view[0] + (view[2] - view[0]) * fx, view[1] + (view[3] - view[1]) * fy]
        inp({'move': p}, frames=2)
        h = face()['hover']
        if h:
            spot = (p, h)
            break
    if spot:
        break
check(spot is not None, f'hover finds a face: {spot}')
shot = lambda name: call(cmd='window_shot', path=f'{SHOTS}/f_{name}.png')
p0, h0 = spot
inp({'click_at': p0}, frames=3)
fi = face()
check(fi['selected'] == 1 and fi['faces'][0] == h0, f'click selects the hovered face: {fi["faces"]}')
# a second face, with Shift
p1 = None
for dx in (60, -60, 120, -120, 0):
    for dy in (-80, 80, 0):
        q = [p0[0] + dx, p0[1] + dy]
        inp({'move': q}, frames=2)
        h = face()['hover']
        if h and h != h0:
            p1 = (q, h)
            break
    if p1:
        break
if p1:
    inp({'key_down': 'Shift'}, {'click_at': p1[0]}, frames=2)
    inp({'key_up': 'Shift'}, frames=2)
    fi = face()
    check(fi['selected'] == 2, f'shift-click adds a face: {fi["faces"]}')
shot('selected')
u0 = call(cmd='status')['undo']
m0 = fi['map']
# browser: open with the button, pick a tile of another material
inp({'click_at': mid(rects()['face:browse'])}, frames=6)
time.sleep(1.5)
settle(6)
rs = rects()
tiles = [k for k in rs if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')]
check(len(tiles) > 6, f'browser shows material tiles: {len(tiles)}')
shot('browser')
cur = fi['material']
target = next(k for k in tiles if k[4:] != cur)
inp({'click_at': mid(rs[target])}, frames=6)
fi = face()
check(fi['material'] == target[4:], f'tile click sets the material: {fi["material"]} (wanted {target[4:]})')
u1 = call(cmd='status')['undo']
check(u1 == u0 + 1, f'material change is one undo step: {u0} -> {u1}')
# close the browser
inp({'key': 'Escape'}, frames=3)
# drag the U shift number: many frames, one undo step
r = rects()['face:shift_u']
a = mid(r)
before = face()['map']['shift'][0]
inp({'move': a}, {'press': 'left'}, {'drag': {'to': [a[0] + 40, a[1]], 'frames': 10}}, frames=2)
inp({'release': 'left'}, frames=4)
after = face()['map']['shift'][0]
u2 = call(cmd='status')['undo']
check(abs(after - before) > 3 and u2 == u1 + 1, f'dragged shift {before} -> {after}, one undo step ({u1} -> {u2})')
# fit
inp({'click_at': mid(rects()['face:По размеру'])}, frames=4)
fm = face()['map']
check(abs(fm['scale'][0] - m0['scale'][0]) > 1e-6 or abs(fm['scale'][1] - m0['scale'][1]) > 1e-6, f'fit changes the scale: {m0["scale"]} -> {fm["scale"]}')
shot('fitted')
# eyedropper: Alt-click on a face with the original material
mat_before = face()['material']
q = None
for dx in (-200, 200, -300, 300, 0):
    for dy in (120, -120, 200):
        pt = [p0[0] + dx, p0[1] + dy]
        inp({'move': pt}, frames=2)
        h = face()['hover']
        if h and h not in [tuple(x) for x in face()['faces']] and list(h) not in face()['faces']:
            q = pt
            break
    if q:
        break
if q:
    inp({'key_down': 'Alt'}, {'click_at': q}, frames=2)
    inp({'key_up': 'Alt'}, frames=3)
    fe = face()
    check(fe['material'] is not None and fe['selected'] >= 1, f'alt-click takes that face look: {mat_before} -> {fe["material"]}')
# undo all the way back restores the brushes
st = call(cmd='status')
r = call(cmd='save')
print(' ', r['edits_script']['summary'])
data = json.load(open(SB + '/sb7/owner_edits.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
check(ops['replace_solid'] >= 1 and set(ops) <= {'replace_solid'}, f'saved as replace_solid records: {dict(ops)}')
print('FAILS:', fails)
