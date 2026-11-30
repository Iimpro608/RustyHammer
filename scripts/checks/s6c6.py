"""Stage 6c, shapes of «Блок»: the options pick a cylinder of 12 sides 96 high, a wedge and a pyramid; each drag
on the ground makes that brush in one undo step, func_detail, in whole units; all are saved and an area build
around them compiles."""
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


def vp(e, fx, fy):
    v = e.ui()['view_rect']
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def hist(e):
    return e.call(cmd='history').get('undo') or []


def set_value(e, name, v):
    e.click(name, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(v)}, {'key': 'Enter'}, frames=6)


def drag(e, a, b):
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, frames=4)


e = Ed('s6c6')
made = []
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(6)
    show_tool(e, 'Блок')
    e.click('tool:Блок', frames=6)
    check(e.ui().get('tool') == 'Block', 'the block tool')
    for code in ('block', 'wedge', 'cylinder', 'spike'):
        check(e.rect(f'block:shape:{code}') is not None, f'the options offer {code}')

    for shape, a, b, label, n_corners, height in [
        ('cylinder', (0.30, 0.62), (0.44, 0.80), 'Новый браш: цилиндр', 24, 96),
        ('wedge', (0.52, 0.62), (0.64, 0.78), 'Новый браш: клин', 6, 96),
        ('spike', (0.70, 0.62), (0.80, 0.78), 'Новый браш: пирамида', 5, 96),
    ]:
        e.click(f'block:shape:{shape}', frames=4)
        if shape == 'cylinder':
            set_value(e, 'block:sides', 12)
            set_value(e, 'block:height', 96)
        h0 = len(hist(e))
        drag(e, vp(e, *a), vp(e, *b))
        print(e.shot(f'drag_{shape}'))
        e.inp({'release': 'left'}, frames=12)
        e.settle(8)
        h = hist(e)
        i = e.call(cmd='brush', op='info')
        ids = i.get('ids') or []
        print(shape, ids, h[-1:], i.get('owners'), i.get('bounds'))
        check(len(h) == h0 + 1 and h[-1].get('label') == label and len(ids) == 1, f'{shape}: one undo step «{label}»: {h[-1:]}')
        if len(ids) != 1:
            continue
        made.append(ids[0])
        cs = e.call(cmd='brush', op='corners', brush=ids[0])['corners']
        lo, hi = i.get('bounds')
        check(len(cs) == n_corners, f'{shape}: {n_corners} corners: {len(cs)}')
        check(abs(hi[2] - lo[2] - height) < 0.01, f'{shape}: {height} high: {hi[2] - lo[2]}')
        check(all(abs(x - round(x)) < 1e-6 for c in cs for x in c), f'{shape}: corners in whole units')
        check(i.get('owners') == 'func_detail', f'{shape}: func_detail: {i.get("owners")}')
    print(e.shot('shapes'))

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
    vmf = open(W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8', errors='replace').read()
    check(all(f'"id" "{s}"' in vmf for s in made) and len(made) == 3, f'the three shapes are in the saved file: {made}')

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
    check(log and not bad, f'vbsp quiet about the shapes: {bad[:3]}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
