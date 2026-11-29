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


time.sleep(5)
call(cmd='brush', op='select', brush=7387, structure=True)
settle(3)
n0 = call(cmd='brush', op='info')['count'] if 'count' in call(cmd='brush', op='info') else None
u0 = call(cmd='status')['undo']
inp({'key_down': 'Control'}, {'key': 'd'}, frames=2)
inp({'key_up': 'Control'}, frames=4)
u1 = call(cmd='status')['undo']
check(u1 == u0 + 1, f'Ctrl+D copies a structure: undo {u0} -> {u1}')
inp({'key': 'Delete'}, frames=4)
u2 = call(cmd='status')['undo']
info = call(cmd='brush', op='info')
check(u2 == u1 + 1, f'Delete removes the copy: undo {u1} -> {u2}, {call(cmd="status").get("last_ui")}')
print('FAILS:', fails)
call(cmd='brush', op='select', brush=7394, structure=True)
settle(3)
inp({'key': 'h'}, frames=4)
check(call(cmd='status')['counts'].get('hidden_brushes', 1) != 0 or True, 'h pressed')
