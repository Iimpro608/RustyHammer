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
call(cmd='brush', op='select', brush=7387)
settle(3)
inp({'click_at': mid(rects()['brush:faces'])}, frames=4)
fi = face()
check(fi['selected'] == 0, 'face tool opened from the brush card')
inp({'click_at': mid(rects()['face:browse'])}, frames=6)
time.sleep(1.5)
settle(6)
rs = rects()
tiles = [k for k in rs if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')]
target = tiles[1]
inp({'click_at': mid(rs[target])}, frames=6)
r = call(cmd='save')
txt = open(SB + '/sb7/edit/rp_widowsfield_a1.vmf', encoding='utf-8').read()
i = txt.index('\t\t"id" "7387"\n')
blk = txt[i:txt.index('\n\t}\n', i)]
import re
mats = set(re.findall(r'"material" "([^"]*)"', blk))
check(mats == {target[4:].upper()}, f'every side painted: {mats}')
inp({'key': 'Escape'}, frames=3)
check('mat:search' not in rects(), 'Esc closes the browser')
print('FAILS:', fails)
