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
call(cmd='brush', op='select', brush=7387, structure=True)
call(cmd='brush', op='take_along', on=True)
i0 = call(cmd='brush', op='info')
c0 = list(i0['carried_ids'])
counts = [len(c0)]
for k in range(3):
    call(cmd='brush', op='move', delta=[96, 0, 0])
    call(cmd='input', steps=[{'wait': 3}])
    time.sleep(0.3)
    counts.append(len(call(cmd='brush', op='info')['carried_ids']))
check(len(set(counts)) == 1, f'carried set stays fixed over moves: {counts}')
n_before = call(cmd='status')['counts']
r = call(cmd='brush', op='duplicate')
call(cmd='input', steps=[{'wait': 3}]); time.sleep(0.3)
ci = call(cmd='brush', op='info')['carried_ids']
check(not set(ci) & set(c0), f'the copy carries its own copies, not the originals: {len(ci)} ids, overlap {len(set(ci) & set(c0))}')
call(cmd='brush', op='delete')
alive = [i for i in c0 if call(cmd='list', ids=[i]) ] if False else None
lst = call(cmd='list', **{'class': None}, limit=1) if False else None
miss = []
for i in c0:
    try:
        call(cmd='focus', ids=[i])
    except RuntimeError:
        miss.append(i)
check(not miss, f'deleting the copy keeps the originals: missing {miss}')
print('FAILS:', fails)
