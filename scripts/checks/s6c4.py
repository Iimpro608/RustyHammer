"""Stage 6c, «Резать»: the strip tile picks the tool; a click there selects a block; a line drawn across it
splits it into two brushes of the same entity along an upright plane, as one undo step; a line beside it is
refused and changes nothing; undo and redo; both halves are saved, come back after a restart and compile."""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *


def show_tool(e, label):
    """Opens the «Строить» row (and its «…») until the tile is on screen."""
    e.settle(4)
    for mark in ('group:build', 'group:more:build'):
        if e.rect(f'tool:{label}'):
            break
        if e.rect(mark):
            e.click(mark, frames=6)
            e.settle(4)
    return e.rect(f'tool:{label}')

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
LO, HI = [-8400, 11440, 649], [-8208, 11632, 777]


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def span(e, sid, k):
    cs = e.call(cmd='brush', op='corners', brush=sid)['corners']
    return (min(c[k] for c in cs), max(c[k] for c in cs), len(cs))


e = Ed('s6c4')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    sid = e.call(cmd='brush', op='box', lo=LO, hi=HI)['created']
    owner = e.call(cmd='brush', op='info').get('owners')
    # the top face grip tells where the block is on screen
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)
    top = centre(e.ui()['rects']['grip:0'])
    e.call(cmd='brush', op='clear')

    check(show_tool(e, 'Резать') is not None, 'the «Резать» tile is on the strip')
    e.click('tool:Резать', frames=6)
    check(e.ui().get('tool') == 'Clip', f'tool picked: {e.ui().get("tool")}')
    e.inp({'move': top}, {'wait': 2}, {'click': 'left'}, frames=10)
    e.settle(6)
    check(e.call(cmd='brush', op='info').get('ids') == [sid], f'a click selects the block: {e.call(cmd="brush", op="info").get("ids")}')

    # across the block, left to right through the middle of its top
    n0 = len(e.call(cmd='history').get('undo') or [])
    a, b = [top[0] - 160, top[1]], [top[0] + 160, top[1]]
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, frames=4)
    print(e.shot('cutting'))
    e.inp({'release': 'left'}, frames=12)
    e.settle(8)
    info = e.call(cmd='brush', op='info')
    ids = info.get('ids') or []
    hist = e.call(cmd='history').get('undo') or []
    print('after the cut:', ids, hist[-1:], info.get('owners'), info.get('bounds'))
    check(len(ids) == 2 and sid in ids, f'two pieces, the old id among them: {ids}')
    check(len(hist) == n0 + 1 and hist[-1].get('label') == 'Разрезать блок' and hist[-1].get('brushes') == 2, f'one undo step «Разрезать блок»: {hist[-1:]}')
    other = next((i for i in ids if i != sid), None)
    if other is None:
        raise RuntimeError("the cut made no second piece")
    ya, yb = span(e, sid, 1), span(e, other, 1)
    xa, xb = span(e, sid, 0), span(e, other, 0)
    print('y spans', ya, yb, 'x spans', xa, xb)
    lo_y, hi_y = min(ya[0], yb[0]), max(ya[1], yb[1])
    joint = ya[1] if abs(ya[1] - yb[0]) < 0.01 else yb[1] if abs(yb[1] - ya[0]) < 0.01 else None
    check(abs(lo_y - LO[1]) < 0.01 and abs(hi_y - HI[1]) < 0.01 and joint is not None and LO[1] < joint < HI[1] and abs(joint % 16) < 0.01,
          f'front and back halves meeting on a grid line: {ya} {yb}')
    # drawn through the middle of the top, the cut is near the middle of the block
    check(joint is not None and abs(joint - (LO[1] + HI[1]) / 2) <= 32, f'the cut is where the line was drawn: {joint}')
    check(xa[:2] == xb[:2] == (LO[0], HI[0]), f'each half as wide as the block: {xa} {xb}')
    check(info.get('owners') == f'{owner} ×2', f'both halves are {owner}: {info.get("owners")}')
    print(e.shot('cut'))

    # a line on the ground beside the block
    e.call(cmd='brush', op='select', brush=sid)
    h = len(e.call(cmd='history').get('undo') or [])
    v = e.ui()['view_rect']
    a, b = [v[0] + 60, v[3] - 60], [v[0] + 260, v[3] - 80]
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 10}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(6)
    msg = str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')
    print('beside:', msg)
    check(len(e.call(cmd='history').get('undo') or []) == h, 'a line beside the block changes nothing')
    check('линия не проходит через блок' in msg, f'and says why: {msg}')

    # undo joins the halves, redo splits them again
    mid = [(v[0] + v[2]) / 2, v[1] + 20]
    e.inp({'move': mid}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    gone = e.try_call(cmd='brush', op='corners', brush=other)
    check(not gone[0] and span(e, sid, 1)[:2] == (LO[1], HI[1]), f'undo: one block again ({gone})')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    check(e.try_call(cmd='brush', op='corners', brush=other)[0], 'redo: two halves again')

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
    vmf = open(W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8', errors='replace').read()
    holder = [b for b in re.split(r'\n(?=entity\s*\n)', vmf) if f'"id" "{sid}"' in b and f'"id" "{other}"' in b]
    check(len(holder) == 1 and 'func_detail' in holder[0], f'one func_detail entity holds both halves in the saved file: {len(holder)}')
finally:
    e.stop()

e = Ed('s6c4b')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.try_call(cmd='brush', op='select', ids=[sid, other])
    info = e.call(cmd='brush', op='info')
    check(sorted(info.get('ids') or []) == sorted([sid, other]), f'both halves are back after a restart: {info.get("ids")} {info.get("owners")}')
    e.call(cmd='brush', op='clear')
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
    check(log and not bad, f'vbsp quiet about the halves: {bad[:3]}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
