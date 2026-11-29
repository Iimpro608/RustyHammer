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

time.sleep(5)
st = lambda: call(cmd='status')
if sys.argv[1] == 'crash':
    call(cmd='brush', op='select', brush=7387)
    call(cmd='brush', op='move', delta=[0, 0, 128])
    call(cmd='input', steps=[{'wait': 10}])
    time.sleep(1)
    try:
        call(cmd='crash_test', confirm='crash')
    except Exception as e:
        print('crash sent', e)
else:
    s = st()
    off = s.get('restore_offer')
    check(bool(off) and off.get('brushes', 0) >= 1, f'brush-only autosave is offered: {off}')
    r = call(cmd='restore', apply=True)
    check(st()['changed_brushes'] == 1, f'restore brings the moved brush back: {r}')
    print('FAILS:', fails)
