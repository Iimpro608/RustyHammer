"""QA #6 (body drag follows the cursor) and #7 (drag the middle of a selected thing: body, not the Z arrow), real input."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

PROP = int(os.environ.get('PROP', '38415'))
PO = None
e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'q67')


def hd():
    return e.ui()['handles']


def org(i=None):
    i = i or PROP
    r = e.call(cmd='list', expr=f'id={i}')['entities']
    return r[0]['origin'] if r else None


def reset():
    e.inp({'key_up': 'Shift'}, {'key_up': 'Control'}, {'key_up': 'Alt'}, {'release': 'left'}, frames=2)
    e.call(cmd='select', ids=[])
    e.call(cmd='camera', pos=[PO[0] - 190, PO[1] - 190, PO[2] + 120], ang=[22, 45])
    e.call(cmd='tool', name='move')
    e.inp({'move': [300, 700]}, frames=4)


try:
    e.wait_loaded()
    e.settle(20)
    e.call(cmd='tool', name='move')
    for cand in e.call(cmd='list', expr='class=prop_static & model~barrel', limit=60)['entities']:
        PROP, PO = cand['id'], cand['origin']
        reset()
        e.call(cmd='select', ids=[PROP]); e.settle(6)
        c = hd()['centre']
        e.call(cmd='select', ids=[]); e.settle(3)
        if not c:
            continue
        ok = 0
        for dy in [-10, -25, -40]:
            e.inp({'move': [c[0], c[1] + dy]}, frames=3)
            ok += e.ui()['hover_ids'][:1] == [PROP]
        if ok == 3:
            break
    print('using', PROP, PO)
    if e.ui().get('tour'):
        e.key('Escape')
    # ---- QA #6: press on the thing (not selected), drag 100x180 px
    reset()
    e.call(cmd="select", ids=[PROP]); e.settle(6); print("hd", hd())
    c = hd()['centre']
    e.call(cmd='select', ids=[])
    e.settle(3)
    # a little above the origin, on the body
    p0 = None
    for dy in [-6, -12, -18, -24, -30]:
        e.inp({'move': [c[0], c[1] + dy]}, frames=3)
        if e.ui()['hover_ids'][:1] == [PROP]:
            p0 = [c[0], c[1] + dy]
            break
    print('q6 press point', p0)
    o0 = org()
    p1 = [p0[0] + 100, p0[1] + 180]
    e.inp({'press': 'left'}, {'drag': {'to': p1, 'frames': 15}}, frames=2)
    mid = hd()
    e.shot('q6_mid')
    e.inp({'release': 'left'}, frames=6)
    o1 = org()
    d = math.dist(o0, o1)
    c1 = hd()['centre']
    off = math.dist(c1, p1) if c1 else None
    print('q6', o0, '->', o1, 'moved', round(d), 'pivot on screen', c1, 'cursor', p1)
    check(mid['drag'] == 'body', f'#6 press on the thing starts a body drag: {mid["drag"]}')
    check(d < 400 and off is not None and off < 60, f'#6 body drag follows the cursor: moved {d:.0f} units, pivot {off} px from the cursor')
    e.shot('q6_after')
    e.call(cmd='undo')

    # ---- QA #7: select by click, then drag the middle of the thing
    reset()
    e.call(cmd="select", ids=[PROP]); e.settle(6); print("hd", hd())
    e.settle(4)
    h = hd()
    c, tz = h['centre'], h['tips'][2]
    print('centre', c, 'z tip', tz)
    pts = [[c[0] + (tz[0] - c[0]) * t, c[1] + (tz[1] - c[1]) * t] for t in [0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6]]
    parts = []
    for p in pts:
        e.inp({'move': p}, frames=3)
        parts.append(hd()['hover'])
    e.call(cmd='select', ids=[]); e.settle(4)
    best = None
    for p, part in zip(pts, parts):
        e.inp({'move': p}, frames=3)
        under = e.ui()['hover_ids'][:3]
        print(f'  {p}: part {part}, under {under}')
        # the shaft's middle over the body no longer counts as the arrow (only near its tip): any body point on it
        if under[:1] == [PROP] and best is None:
            best = p
    e.call(cmd='select', ids=[PROP]); e.settle(6)
    check(best is not None, '#7 found a point on the Z shaft over the body')
    if best:
        o0 = org()
        p1 = [best[0] + 140, best[1] + 10]
        e.inp({'move': best}, {'press': 'left'}, {'drag': {'to': p1, 'frames': 12}}, frames=2)
        mid = hd()
        e.shot('q7_mid')
        e.inp({'release': 'left'}, frames=6)
        o1 = org()
        print('q7', o0, '->', o1, 'part', mid['drag'], 'last_press', hd()['last_press'])
        check(mid['drag'] == 'body', f'#7 the middle of the thing grabs the body: {mid["drag"]}')
        check(o1[2] > o0[2] - 64, f'#7 not pushed underground: z {o0[2]} -> {o1[2]}')
        e.shot('q7_after')
        e.call(cmd='undo')
    # the arrow tip still drags along Z
    reset()
    e.call(cmd="select", ids=[PROP]); e.settle(6); print("hd", hd())
    e.settle(4)
    h = hd()
    c, tz = h['centre'], h['tips'][2]
    o0 = org()
    a = [tz[0], tz[1] + 4]
    e.inp({'move': a}, {'press': 'left'}, {'drag': {'to': [a[0], a[1] - 60], 'frames': 10}}, frames=2)
    mid = hd()
    e.inp({'release': 'left'}, frames=6)
    o1 = org()
    check(mid['drag'] == 'z' and o1[2] > o0[2] + 4 and abs(o1[0] - o0[0]) < 0.5, f'Z arrow tip still lifts: {mid["drag"]} z {o0[2]} -> {o1[2]}')
    e.call(cmd='undo')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
