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
call(cmd='variant', save='cx8')
call(cmd='brush', op='select', brush=7387)
call(cmd='brush', op='move', delta=[0, 0, 32])
check(st()['changed_brushes'] >= 1, 'brush moved')
r = call(cmd='variant', restore='cx8')
s = st()
check(s['changed_brushes'] == 0 and r.get('brushes', 0) >= 1, f"checkpoint puts the brush back: {r} changed_brushes={s['changed_brushes']}")
call(cmd='brush', op='move', delta=[0, 0, 32])
call(cmd='variant', save='cx8b')
call(cmd='brush', op='move', delta=[0, 0, 32])
r = call(cmd='variant', restore='cx8b')
check(st()['changed_brushes'] >= 1 and r.get('brushes', 0) >= 1, f'checkpoint with a moved brush restores that state: {r}')
call(cmd='save')
try:
    call(cmd='variant', restore='cx8b')
    check(False, 'after a save a checkpoint with brushes is refused')
except RuntimeError as e:
    check('saved since' in str(e), f'refused: {e}')
r = call(cmd='variant', restore='cx8')
check(bool(r.get('brushes_note')), f'a points-only checkpoint after a save says brushes are untouched: {r.get("brushes_note")}')
print('FAILS:', fails)
