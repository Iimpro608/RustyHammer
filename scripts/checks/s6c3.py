"""Stage 6c, «Вершины»: the strip tile picks the tool; a selected block shows 8 corner and 12 edge grips; a top
corner dragged with Alt goes up by grid steps, an edge dragged over the ground moves both its corners, a corner
dragged into the block is refused with the reason; each move is one undo step; the result compiles."""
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

e = Ed('s6c3')


def rects(prefix):
    return {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith(prefix)}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def corners(sid):
    return e.call(cmd='brush', op='corners', brush=sid)['corners']


def undo_n():
    return len(e.call(cmd='history').get('undo') or [])


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    sid = e.call(cmd='brush', op='box', lo=[-8400, 11440, 649], hi=[-8208, 11632, 777])['created']
    e.settle(6)
    check(show_tool(e, 'Вершины') is not None, 'the «Вершины» tile is on the strip')
    e.click('tool:Вершины', frames=6)
    check(e.ui().get('tool') == 'Vertex', f'tool picked: {e.ui().get("tool")}')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(20)
    vs, es = rects('vert:'), rects('edge:')
    check(len(vs) == 8 and len(es) == 12, f'8 corner and 12 edge grips: {len(vs)} {len(es)}')
    check(not rects('grip:'), 'no face grips in this tool')
    print(e.shot('grips'))
    cs = corners(sid)

    # the top corner nearest the camera on the right, up with Alt
    top = [i for i, c in enumerate(cs) if abs(c[2] - 777) < 0.01]
    i = min(top, key=lambda i: (cs[i][1], -cs[i][0]))
    c0 = cs[i]
    t = centre(vs[f'vert:{i}'])
    n0 = undo_n()
    e.inp({'move': t}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] - 50], 'frames': 12}}, {'wait': 3}, frames=4)
    print(e.shot('corner_up'))
    e.inp({'release': 'left'}, {'key_up': 'Alt'}, frames=12)
    e.settle(8)
    cs1 = corners(sid)
    moved = [c for c in cs1 if abs(c[0] - c0[0]) < 0.01 and abs(c[1] - c0[1]) < 0.01 and c[2] > c0[2] + 1]
    print('corner', c0, '->', moved, len(cs1))
    check(len(moved) == 1 and abs((moved[0][2] - 777) % 16) < 0.01, f'the corner went straight up by grid steps: {c0} -> {moved}')
    check(len(cs1) == 8, f'still 8 corners: {len(cs1)}')
    h = e.call(cmd='history').get('undo') or []
    check(undo_n() == n0 + 1 and h[-1].get('label') == 'Вершины браша', f'one undo step «Вершины браша»: {h[-1:]}')

    # the front top edge over the ground, towards the camera
    e.settle(6)
    vs, es = rects('vert:'), rects('edge:')
    cs = cs1
    # the front face's two upper corners: one is the raised one
    front = sorted(sorted([k for k, c in enumerate(cs) if abs(c[1] - min(p[1] for p in cs)) < 0.01], key=lambda k: -cs[k][2])[:2])
    key = next((f'edge:{a}-{b}' for a in front for b in front if a < b and f'edge:{a}-{b}' in es), None)
    check(key is not None, f'the front top edge has a grip: {front} {sorted(es)[:4]}')
    a, b = [int(x) for x in key[5:].split('-')]
    t = centre(es[key])
    e.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] + 40], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(8)
    cs2 = corners(sid)
    ya = min(c[1] for c in cs2)
    print('edge', key, cs[a], cs[b], '-> front y', ya)
    check(ya < 11440 - 1 and abs((11440 - ya) % 16) < 0.01, f'the edge came forward by grid steps: front y {ya}')
    check(len(cs2) == 8, f'8 corners after the edge: {len(cs2)}')
    check(undo_n() == n0 + 2, 'one more undo step')

    # the back-right top corner dragged over the ground plane to the middle of the footprint: the top there
    # is higher than the corner, so it would end inside the block
    e.settle(6)
    vs = rects('vert:')
    cs = cs2
    topz = [k for k, c in enumerate(cs) if abs(c[2] - 777) < 0.01]
    far = max(topz, key=lambda k: (cs[k][1], cs[k][0]))
    near = min(topz, key=lambda k: (cs[k][1], cs[k][0]))
    print('dent from', cs[far], 'towards', cs[near])
    p0, p1 = centre(vs[f'vert:{far}']), centre(vs[f'vert:{near}'])
    to = [(p0[0] + p1[0]) / 2, (p0[1] + p1[1]) / 2]
    h = undo_n()
    e.inp({'move': p0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': to, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    e.settle(8)
    cs3 = corners(sid)
    msg = str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')
    print('dent:', msg)
    check(sorted(map(tuple, cs3)) == sorted(map(tuple, cs2)) and undo_n() == h, 'the dent is refused and nothing changed')
    check('Вершину так не сдвинуть' in msg, f'and says why: {msg}')

    # Ctrl+Z twice: the block is a box again
    v = e.ui().get('view_rect')
    mid = [(v[0] + v[2]) / 2, v[1] + 20]
    e.inp({'move': mid}, {'key_down': 'Control'}, {'key': 'z'}, {'wait': 3}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    lo, hi = e.call(cmd='brush', op='info').get('bounds') or [[0] * 3, [0] * 3]
    cs4 = corners(sid)
    check(len(cs4) == 8 and all(abs(c[2] - 649) < 0.01 or abs(c[2] - 777) < 0.01 for c in cs4) and min(c[1] for c in cs4) == 11440, f'undo gives the box back: {cs4}')

    # redo both, save, build
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'wait': 3}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    check(sorted(map(tuple, corners(sid))) == sorted(map(tuple, cs2)), 'redo brings the slope and the edge back')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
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
    check(log and not bad, f'vbsp quiet about the reshaped block: {bad[:3]}')
    print(e.shot('built'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
