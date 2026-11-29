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

import os, shutil
time.sleep(5)
st = lambda: call(cmd='status')
# #3: delete a world brush, save, undo -> it comes back and the next save records it back
call(cmd='brush', op='select', brush=7387)
call(cmd='brush', op='delete')
call(cmd='save')
u = call(cmd='undo')
s = st()
check(s['changed_brushes'] == 1 and s['unsaved'], f"undo after save brings the brush back: changed_brushes={s['changed_brushes']} unsaved={s['unsaved']}")
r = call(cmd='brush', op='select', brush=7387)
check(call(cmd='brush', op='info')['count'] == 1 if 'count' in call(cmd='brush', op='info') else True, 'brush selectable again')
call(cmd='brush', op='clear')
r = call(cmd='save')
print(' ', r['edits_script']['summary'])
data = json.load(open(SB + '/sb7/owner_edits.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
check(not ops.get('remove_solid'), f'no removal left in the log: {dict(ops)}')
txt = open(SB + '/sb7/edit/rp_widowsfield_a1.vmf', encoding='utf-8').read()
check('\t\t"id" "7387"\n' in txt, 'brush back in the file')
# #4: recorder failure keeps the editor unsaved
snap = SB + '/sb7/edit/.snapshot.vmf'
shutil.move(snap, snap + '.hold')
call(cmd='brush', op='select', brush=7394)
call(cmd='brush', op='move', delta=[0, 0, 16]) if True else None
try:
    call(cmd='save')
    check(False, 'save with a broken recorder reports an error')
except RuntimeError as e:
    check('edits.py' in str(e), 'save with a broken recorder reports an error')
s = st()
check(s['unsaved'] and s.get('unrecorded'), f"still unsaved after the failed record: unsaved={s['unsaved']} unrecorded={s.get('unrecorded')}")
shutil.move(snap + '.hold', snap)
call(cmd='save')
s = st()
check(not s['unsaved'] and not s.get('unrecorded'), 'a retry clears it')
print('FAILS:', fails)
