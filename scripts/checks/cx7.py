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
print(call(cmd='list', **{'class': 'prop_static'}, limit=1))
lights = call(cmd='list', **{'class': 'light'}, limit=1)
props = call(cmd='list', **{'class': 'prop_static'}, limit=2)
def ids(r):
    items = r.get('entities') or r.get('items') or r.get('ids') or r
    return [x['id'] if isinstance(x, dict) else x for x in items]
L, P = ids(lights)[:1], ids(props)[:2]
print('light', L, 'props', P)
for p in P:
    call(cmd='set', ids=[p], skin=None, kv={'skin': '5'}) if False else None
r = call(cmd='set', ids=P + L, model='models/props_farm/wagon01.mdl')
print(r['entities'][0])
print(' ', {k: r[k] for k in ('skipped',) if k in r})
got = call(cmd='list', ids=P + L) if False else None
ents = {e['id']: e for e in r['entities']}
check(all((ents[p].get('classname') or ents[p].get('class')) == 'prop_dynamic' for p in P), f"static props became prop_dynamic: {[(ents[p].get('classname') or ents[p].get('class')) for p in P]}")
check(r.get('skipped') == L, f"the light is skipped: {r.get('skipped')}")
call(cmd='save')
data = json.load(open(SB + '/sb7/owner_edits.json', encoding='utf-8'))
ops = collections.Counter(x['op'] for x in data['edits'])
check(ops == {'change': 2}, f'recorded as two changes: {dict(ops)}')
print('FAILS:', fails)
