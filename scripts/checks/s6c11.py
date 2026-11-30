"""Stage 6c, «Вычесть» through real input: a wall, then with Shift a block standing in it where a doorway
should be; «Вычесть» leaves the wall as three plain pieces round the opening and the block gone (one undo
step, Ctrl+Z gives the wall and the block back); a block that does not reach into the wall is refused plainly
and changes nothing. After a save and a restart the pieces are there and vbsp builds the area without a word
about them.
usage: s6c11.py [scale]"""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c11_' + scale.replace('.', '')
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
# the wall's middle, where its move handles sit, is off the doorway
WALL = ([-8400, 11440, 656], [-8080, 11456, 784])
DOOR = ([-8336, 11432, 656], [-8272, 11464, 752])
FAR = ([-8048, 11432, 656], [-8016, 11464, 720])


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} | {u.get('status_msg') or ''}"


def pick(e, first, then):
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='clear')
    e.settle(4)
    a, b = px(e, first, then)
    e.inp({'move': a}, {'wait': 3}, {'click': 'left'}, frames=8)
    e.inp({'move': b}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    e.settle(6)
    return e.call(cmd='brush', op='info')


def exists(e, sid):
    return e.try_call(cmd='brush', op='corners', brush=sid)[0]


e = Ed(tag, {'WF_SCALE': scale})
pieces = []
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(6)
    wall = e.call(cmd='brush', op='box', lo=WALL[0], hi=WALL[1])['created']
    door = e.call(cmd='brush', op='box', lo=DOOR[0], hi=DOOR[1])['created']
    far = e.call(cmd='brush', op='box', lo=FAR[0], hi=FAR[1])['created']

    # the wall's face beside the opening, then the block's face sticking out in front of the wall
    i = pick(e, (-8380, WALL[0][1], 740), (-8300, DOOR[0][1], 690))
    check(sorted(i.get('ids') or []) == sorted([wall, door]), f'wall, then the block with Shift: {i.get("ids")}')
    check(e.rect('brush:subtract') is not None, 'the card offers «Вычесть»')
    n0 = len(e.call(cmd='history').get('undo') or [])
    e.click('brush:subtract', frames=10)
    e.settle(6)
    i = e.call(cmd='brush', op='info')
    pieces = i.get('ids') or []
    hist = e.call(cmd='history').get('undo') or []
    print('pieces', pieces, hist[-1:], say(e))
    check(len(pieces) == 3 and wall in pieces and not exists(e, door), f'three pieces of the wall, the block gone: {pieces}')
    check(len(hist) == n0 + 1 and hist[-1].get('label') == 'Вычесть блок', f'one undo step: {hist[-1:]}')
    lo, hi = i.get('bounds')
    check(lo == WALL[0] and hi == WALL[1], f'the pieces fill the wall\'s box: {lo} {hi}')
    print(e.shot('subtracted'))
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    check(exists(e, door) and len(e.call(cmd='brush', op='corners', brush=wall)['corners']) == 8 and not any(exists(e, p) for p in pieces if p != wall), 'Ctrl+Z: the whole wall and the block are back')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)

    # a block beside the wall, not in it: refused, nothing changes
    i = pick(e, (-8380, WALL[0][1], 700), (-8032, FAR[0][1], 690))
    n0 = len(e.call(cmd='history').get('undo') or [])
    e.click('brush:subtract', frames=10)
    e.settle(6)
    m = say(e)
    check(len(i.get('ids') or []) == 2 and len(e.call(cmd='history').get('undo') or []) == n0 and 'Не вышло' in m and 'не заходит' in m and exists(e, far), f'apart: refused plainly: {i.get("ids")}; {m}')
    print(e.shot('apart_refused'))

    e.call(cmd='brush', op='clear')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(90):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    st = e.call(cmd='status')
    check(not st.get('unsaved') and not st.get('unrecorded'), f'saved and recorded: {st.get("unsaved")} {st.get("unrecorded")}')
finally:
    e.stop()

e = Ed(tag + 'b', {'WF_SCALE': scale})
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    back = [exists(e, p) for p in pieces]
    check(pieces and all(back), f'the pieces are back after a restart: {back}')
    e.call(cmd='camera', **CAM)
    e.key('F9', frames=8)
    for _ in range(60):
        if (e.call(cmd='compile', op='status').get('plan') or {}).get('area'):
            break
        time.sleep(1)
    e.click('build:mode:area')
    e.settle(4)
    ok = False
    for _ in range(2):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 15:
            j = e.call(cmd='compile', op='status').get('job') or {}
            if j.get('mode') == 'area' and j.get('running'):
                ok = True
                break
            time.sleep(0.5)
        if ok:
            break
    t0 = time.time()
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status').get('job') or {}
        if not j.get('running'):
            break
        time.sleep(1)
    check(ok and j.get('exit') == 0, f'area build: exit={j.get("exit")} error={j.get("error")}')
    log = open(W + '/out/area/vbsp.log', encoding='utf-8', errors='replace').read() if os.path.exists(W + '/out/area/vbsp.log') else ''
    bad = [l for l in log.splitlines() if re.search(r'leaked|brush.*(invalid|degenerate)|bad brush|mixed face', l, re.I)]
    check(log and not bad, f'vbsp quiet about the pieces: {bad[:3]}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
