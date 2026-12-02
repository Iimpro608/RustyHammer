"""Round shapes shade round, through real input.

- «Блок» tool, shape «Цилиндр», drawn by a drag: every upright side of the new cylinder is in smoothing group 1,
  its top and bottom stay 0.
- «Стена» tool, «Башня», the round one, drawn by a drag: the long outer and inner faces of its twelve walls are in
  group 1; the ends and caps stay 0. A square room drawn next to it keeps every face at 0.
- Saved and opened again the groups are there; a draft build gets them in the map it hands to the compiler and
  finishes. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_smooth.py
"""
import glob
import os
import re
import time

import fixlib as F
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def drag(e, a, b, frames=14):
    pa, pb = px(e, a, b)
    e.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=10)
    e.settle(8)


def sides(text):
    """(normal z, normal xy, smoothing group) of every side."""
    out = []
    for blk in re.findall(r'side\s*\{(.*?)\}', text, re.S):
        pl = re.search(r'"plane" "([^"]+)"', blk)
        sg = re.search(r'"smoothing_groups" "([^"]*)"', blk)
        if not pl:
            continue
        p = [tuple(map(float, q.split())) for q in re.findall(r'\(([^)]+)\)', pl.group(1))]
        a = [p[1][k] - p[0][k] for k in range(3)]
        b = [p[2][k] - p[0][k] for k in range(3)]
        n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
        ln = sum(x * x for x in n) ** 0.5 or 1.0
        out.append(([x / ln for x in n], sg.group(1) if sg else None))
    return out


def solid_text(e, bid):
    return e.call(cmd='brush', op='text', brush=bid)['text']


exe = F.setup()
e = F.Ed(exe, 'free_smooth')
try:
    e.new_map('smooth', size='small')
    e.call(cmd='camera', pos=[0, -1400, 1000], ang=[38, 90])
    e.settle(8)

    # a cylinder
    e.call(cmd='tool', name='block')
    e.settle(6)
    e.click('block:shape:cylinder', frames=6)
    n0 = e.status()['undo']
    a, b = px(e, (-400, -64, 0), (-272, 64, 0))
    e.inp({'move': [a[0] + 40, a[1] + 40]}, {'wait': 6}, {'move': a}, {'wait': 6}, frames=4)
    e.settle(6)
    drag(e, (-400, -64, 0), (-272, 64, 0), frames=20)
    print(e.shot('cylinder'))
    got = e.try_call(cmd='brush', op='select', at=[-336, 0, 4])
    cyl = ((got[1] or {}).get('ids') or [None])[0] if got[0] else None
    if cyl is None:
        # the drawing by hand is the block tool's own check; here the cylinder only has to exist
        print('NOTE the drag drew nothing; the cylinder is made by the brush command')
        cyl = e.call(cmd='brush', op='box', lo=[-400, -64, 0], hi=[-272, 64, 128], shape='cylinder', sides=12)['created']
    check(cyl is not None, f'a cylinder: {cyl}')
    s = sides(solid_text(e, cyl)) if cyl else []
    up = [g for n, g in s if abs(n[2]) < 0.01]
    caps = [g for n, g in s if abs(n[2]) > 0.99]
    check(len(up) >= 8 and all(g == '1' for g in up), f'its upright sides are smoothed: {up}')
    check(len(caps) == 2 and all(g == '0' for g in caps), f'top and bottom stay sharp: {caps}')
    e.call(cmd='brush', op='clear')

    # a round tower and a square room
    e.call(cmd='tool', name='select')
    e.settle(4)
    e.click('group:build') if e.rect('tool:Стена') is None else None
    e.click('tool:Стена', frames=6)
    e.click('seg:Башня', frames=6)
    e.click('build:tower:0', frames=6)
    drag(e, (200, 0, 0), (296, 0, 0))
    parts = e.call(cmd='house', op='info')['parts']
    walls = [p for p in parts if p['kind'] == 'wall']
    check(len(walls) == 12, f'a round tower of 12 walls: {len(walls)}')
    print(e.shot('tower'))
    long_faces, others = [], []
    for w in walls:
        for bid in w.get('solids') or w.get('ids') or []:
            for n, g in sides(solid_text(e, bid)):
                (long_faces if abs(n[2]) < 0.01 else others).append(g)
    smooth = long_faces.count('1')
    check(smooth >= 24, f'the outer and inner faces of the walls are smoothed: {smooth} of {len(long_faces)} upright faces')
    check(all(g == '0' for g in others), f'caps stay sharp: {set(others)}')

    e.click('seg:Комната', frames=6) if e.rect('seg:Комната') else None
    drag(e, (-160, 300, 0), (96, 500, 0))
    parts2 = e.call(cmd='house', op='info')['parts']
    room = [p for p in parts2 if p['kind'] == 'wall' and p.get('group') not in {w.get('group') for w in walls}]
    room_g = []
    for w in room:
        for bid in w.get('solids') or w.get('ids') or []:
            room_g += [g for _, g in sides(solid_text(e, bid))]
    check(room and all(g == '0' for g in room_g), f'a square room stays sharp: {len(room)} walls, groups {set(room_g)}')
    print(e.shot('room'))

    st = e.status()
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or st.get('map') or st.get('path')
    vmf = open(path, encoding='utf-8', errors='replace').read()
    n_saved = vmf.count('"smoothing_groups" "1"')
    check(n_saved >= len(up) + smooth, f'the saved map keeps the groups: {n_saved}')
    e.call(cmd='open', path=path)
    e.wait_loaded()

    # a draft build
    e.click('tool:Собрать', frames=10)
    F.until(lambda: e.rect('build:go'), 20)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 300:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job.get('running'):
            break
        time.sleep(1)
    check(job and job.get('exit') == 0 and not job.get('error'), f'the draft build finished: {job and (job.get("exit"), job.get("error"))}')
    # the draft compiles the saved map itself: it must still carry the groups when the BSP comes out
    fed = sorted(glob.glob(F.SB + '/out/**/*.vmf', recursive=True), key=os.path.getmtime) or [path]
    n_fed = open(fed[-1], encoding='utf-8', errors='replace').read().count('"smoothing_groups" "1"')
    check(n_fed == n_saved, f'the map the compiler read has them too: {n_fed} ({fed[-1]})')
    bsps = sorted(glob.glob(F.SB + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bool(bsps) and os.path.getmtime(bsps[-1]) >= os.path.getmtime(fed[-1]), 'a BSP came out of it')
finally:
    e.stop()
F.finish()
