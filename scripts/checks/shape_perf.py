"""A long river on a sandbox copy of Widows Field: 40 points, about 6000 units. Times the first build, then a
point dragged on the selected river by real input: frame rate while dragging (perf) and the rebuild on release
(the record's report `ms`, and wall time to the undo step). With `road`, a road along the same line instead: its
pieces per 100 m bare and with kerbs, then the same drag; with `gentle` the line bends as a country road does
(turns some 30 m across) instead of every 20 m.
usage: shape_perf.py [fixed] [road] [gentle]   env TER_EXE, SHAPE_PORT"""
import math
import os, shutil, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbshape')
os.environ.setdefault('TER_PORT', os.environ.get('SHAPE_PORT', '27893'))
os.environ.setdefault('TER_EXE', SB + '/shapetarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

PRI = SB + '/sbter/pristine'
os.makedirs(W + '/edit', exist_ok=True)
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
if os.path.exists(W + '/owner_edits.json'):
    os.remove(W + '/owner_edits.json')
os.makedirs(SHOTS, exist_ok=True)

C = (-1216.0, 5504.0)
N, LEN = 40, 6000.0
WHAT = 'road' if 'road' in sys.argv[1:] else 'water'
METRE = 52.49


def info(e):
    return e.call(cmd='shape', op='info')


def steps(e):
    return e.call(cmd='status').get('undo', 0)


e = Ed('shape_perf')
try:
    e.opened()
    if e.ui().get('tour') is not None:
        e.key('Escape', frames=6)
    amp, turn = (600, 0.15) if 'gentle' in sys.argv[1:] else (500, 0.45)
    xy = [[C[0] - LEN / 2 + LEN * i / (N - 1), C[1] + amp * math.sin(i * turn)] for i in range(N)]
    g = e.call(cmd='shape', op='probe', at=xy)['at']
    pts = [[x, y, r['ground']] for (x, y), r in zip(xy, g) if r['ground'] is not None]
    print('points on ground', len(pts), 'of', N)
    t0 = time.time()
    n0 = steps(e)
    r = e.call(cmd='shape', op='make', what=WHAT, pts=pts, closed=False)
    wall = time.time() - t0
    i = info(e)
    rep = i.get('report') or {}
    print('  parts', rep.get('ms_parts'))
    print(f'first build: wall {wall * 1000:.0f} ms, report {rep.get("ms")} ms, pieces {rep.get("made")}, moved {rep.get("moved")}, level {rep.get("level")}, steps +{steps(e) - n0}')
    if WHAT == 'road':
        per = lambda r: r.get('made', 0) * 100 / max(1e-9, (r.get('length') or 0) / METRE)
        print(f'road: {(rep.get("length") or 0) / METRE:.0f} m, {rep.get("made")} pieces, {rep.get("stations")} sections: {per(rep):.0f} per 100 m')
        for edge in (1, 2):
            e.call(cmd='shape', op='set', edge=edge)
            rep = info(e).get('report') or {}
            print(f'road, edge {edge}: {rep.get("made")} pieces, {per(rep):.0f} per 100 m, {rep.get("ms")} ms')
        i = info(e)
    # the level fixed where it came out (as the card's level field does): a rebuild at the same level
    # keeps every piece
    if 'fixed' in sys.argv[1:]:
        r2 = e.call(cmd='shape', op='set', level=rep.get('level'))
        i = info(e)
        rep = i.get('report') or {}
        print(f'level fixed: report {rep.get("ms")} ms, kept {rep.get("kept")} of {rep.get("made")} pieces, parts {rep.get("ms_parts")}')
        check(rep.get('kept') == rep.get('made'), f'the same level keeps every piece ({rep.get("kept")} of {rep.get("made")})')
    sel = i.get('sel')
    check(sel is not None and len(sel['pts']) == len(pts), f'the long river is selected with its points ({sel and len(sel["pts"])})')

    # screen mapping: the cursor's ground point while drawing
    mid = pts[N // 2]
    K = N // 2 - 3  # a point off the middle of the view, clear of the selection bar
    e.call(cmd='camera', pos=[mid[0], mid[1], mid[2] + 3500], ang=[89.9, 90])
    e.settle(15)
    e.call(cmd='shape', op='arm', what=WHAT)
    e.settle(4)
    # off the middle: the selection bar sits there
    cx, cy = 480, 640

    def at(sx, sy):
        for k in range(12):
            e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
            i = info(e)
            if i.get('cur') is not None:
                return i['cur']
            if not i.get('armed'):
                e.call(cmd='shape', op='arm', what=WHAT)
            e.settle(6)
        e.shot('perf_nocursor')
        raise RuntimeError(f'no ground under the cursor (armed {i.get("armed")}, over ui {e.call(cmd="status").get("over_ui")})')
    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 120)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 120], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 120]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def s(p):
        return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]
    e.call(cmd='shape', op='cancel')
    e.settle(4)
    # the river stays selected after it is made (a click here could land on a decal of this map)
    e.settle(6)
    i = info(e)
    check(i.get('sel') is not None, f'the river is still selected after drawing stopped ({i.get("sel") is not None})')
    p = i['sel']['pts'][K] if i.get('sel') else pts[K]
    px = (i.get('pts_px') or [None] * N)[K]
    print('  point on screen: mapped', [round(v) for v in s(p)], 'projected', px)
    q = px if px else s(p)
    n0 = steps(e)
    e.call(cmd='perf', reset=True)
    # about 200 units: one point nudged, as a user corrects a bend
    moves = [{'move': [q[0] + k, q[1] - k]} for k in range(1, 41)]
    e.inp({'move': q}, {'sleep': 150}, {'press': 'left'}, *[x for mv in moves for x in (mv, {'sleep': 25})], frames=2)
    pf = e.call(cmd='perf', reset=True)
    t0 = time.time()
    e.inp({'release': 'left'}, frames=2)
    while time.time() - t0 < 30 and steps(e) < n0 + 1:
        time.sleep(0.05)
    wall = time.time() - t0
    rep = info(e).get('report') or {}
    print('drag perf:', {k: pf.get(k) for k in ('fps', 'ms_avg', 'ms_p99', 'ms_max', 'low1_fps', 'hitches_50ms')})
    print('  parts', rep.get('ms_parts'))
    print(f'rebuild on release: wall {wall * 1000:.0f} ms, report {rep.get("ms")} ms, kept {rep.get("kept")} of {rep.get("made")} pieces, level {rep.get("level")}, moved {rep.get("moved")}, steps +{steps(e) - n0}')
    print('  history', str(e.call(cmd='history'))[:600])
    check(steps(e) - n0 == 1, 'the drag rebuilds as one undo step')
    check((rep.get('ms') or 1e9) <= 100, f'rebuild within 100 ms ({rep.get("ms")})')
    check((pf.get('fps') or 0) >= 30, f'dragging at 30 fps or more ({pf.get("fps")})')
    e.shot('perf_river')
    e.inp({'move': q}, frames=2)
finally:
    e.stop()
print("ALL OK" if not FAILS else f"{len(FAILS)} FAILS: {FAILS}")
