"""Stage 6c, face grips: a selected block shows a grip on every face; dragging the top grip up through real input
makes the block taller by whole grid steps in one undo step, a side grip widens it, a drag that would turn the
block inside out is refused and leaves it as it was; the result saves and compiles in an area build."""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])

e = Ed('s6c2')


def size():
    lo, hi = e.call(cmd='brush', op='info').get('bounds')
    return [round(hi[k] - lo[k], 3) for k in range(3)], lo, hi


def grips():
    return {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith('grip:')}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    # grid steps are checked here; neighbours nearby on the map would pull the side to their level
    e.call(cmd='settings', set={'stick': False})
    e.call(cmd='camera', **CAM)
    r = e.call(cmd='brush', op='box', lo=[-8400, 11440, 649], hi=[-8208, 11632, 777])
    sid = r['created']
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(20)
    g = grips()
    print('grips:', sorted(g))
    check('grip:0' in g and 2 <= len(g) <= 3, f'grips on the faces turned to the camera, the top among them: {sorted(g)}')
    print(e.shot('grips'))
    (s0, lo0, hi0) = size()
    n0 = len(e.call(cmd='history').get('undo') or [])

    # top (side 0) up: 60 px on screen
    t = centre(g['grip:0'])
    e.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] - 60], 'frames': 12}}, {'wait': 3}, frames=4)
    print(e.shot('dragging_top'))
    e.inp({'release': 'left'}, frames=12)
    e.settle(8)
    (s1, lo1, hi1) = size()
    hist = e.call(cmd='history').get('undo') or []
    print('top:', s0, '->', s1, hist[-1] if hist else None)
    grow = s1[2] - s0[2]
    check(grow > 0 and abs(grow / 16 - round(grow / 16)) < 1e-6 and s1[:2] == s0[:2] and abs(lo1[2] - lo0[2]) < 1e-6, f'the top went up by grid steps, nothing else moved: {s0} -> {s1}')
    check(len(hist) == n0 + 1 and hist[-1].get('label') == 'Грань блока', f'one undo step «Грань блока»: {hist[-1:]}')
    check(sid in (e.call(cmd='brush', op='info').get('ids') or []), 'the block stays selected')

    # a side grip outward
    e.settle(6)
    g = grips()
    side = None
    for k in ('grip:3', 'grip:2', 'grip:4', 'grip:5'):
        if k in g:
            side = k
            break
    c = centre(g[side])
    v = e.ui().get('view_rect')
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    out = [c[0] + (c[0] - mid[0]) * 0.25, c[1] + (c[1] - mid[1]) * 0.25]
    e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': out, 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(8)
    (s2, _, _) = size()
    print(side, s1, '->', s2)
    check(s2 != s1 and s2[2] == s1[2], f'{side} moved its face only: {s1} -> {s2}')

    # the top dragged far down, past the bottom: refused, unchanged
    e.settle(6)
    g = grips()
    t = centre(g['grip:0'])
    h = len(e.call(cmd='history').get('undo') or [])
    e.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] + 600], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(8)
    (s3, _, _) = size()
    msg = str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')
    print('inside out:', s3, msg)
    check(s3 == s2 and len(e.call(cmd='history').get('undo') or []) == h, f'turning it inside out is refused: {s2} -> {s3}')
    check('вывернется' in msg or 'не встанет' in msg, f'and says why: {msg}')

    # Ctrl+Z undoes the side, then the top
    e.inp({'move': mid}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.call(cmd='brush', op='select', brush=sid)
    (s4, _, _) = size()
    check(s4 == s1, f'undo takes back the side: {s4} == {s1}')

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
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
    check(log and not bad, f'vbsp quiet about the block: {bad[:3]}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
