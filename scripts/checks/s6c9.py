"""Stage 6c, Hammer's brush tools that were missing, through real input: two blocks side by side picked with
Shift+click become one brush with «Слить в один» (one undo step, Ctrl+Z gives both back); a pair with a gap is
refused with a plain reason and left alone; the texture travels with a block turned by the card's «⟲ 90°»
(texture lock); the merged block saves and comes back after a restart.
usage: s6c9.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c9_' + scale.replace('.', '')
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
A = ([-8400, 11440, 649], [-8272, 11568, 777])
B = ([-8272, 11440, 649], [-8144, 11568, 777])
GAP = ([-8128, 11440, 649], [-8064, 11568, 777])


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def mid_front(lo, hi):
    # right of the middle: the first pick's move arrow runs along +x through the middle of its neighbour
    return (lo[0] + (hi[0] - lo[0]) * 0.75, lo[1], lo[2] + (hi[2] - lo[2]) * 0.3)


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} | {u.get('status_msg') or ''}"


def pick(e, *boxes):
    """Click the first block, Shift+click the rest, on their faces turned to the camera."""
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='clear')
    e.settle(4)
    for i, (lo, hi) in enumerate(boxes):
        p = px(e, mid_front(lo, hi))[0]
        if i == 0:
            e.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=8)
        else:
            e.inp({'move': p}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    e.settle(6)
    return e.call(cmd='brush', op='info')


def face_map(e, sid, side):
    e.call(cmd='face', op='select', brush=sid, side=side)
    m = e.call(cmd='face', op='info')
    e.call(cmd='face', op='clear')
    return m


e = Ed(tag, {'WF_SCALE': scale})
kept = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(8)
    a = e.call(cmd='brush', op='box', lo=A[0], hi=A[1])['created']
    b = e.call(cmd='brush', op='box', lo=B[0], hi=B[1])['created']
    g = e.call(cmd='brush', op='box', lo=GAP[0], hi=GAP[1])['created']
    print('blocks', a, b, g)

    # 1. side by side: one brush
    i = pick(e, A, B)
    check(sorted(i.get('ids') or []) == sorted([a, b]), f'Shift+click picks both: {i.get("ids")}')
    check(e.rect('brush:merge') is not None, 'the card offers «Слить в один» for two brushes')
    n0 = len(e.call(cmd='history').get('undo') or [])
    e.click('brush:merge', frames=10)
    e.settle(6)
    i = e.call(cmd='brush', op='info')
    hist = e.call(cmd='history').get('undo') or []
    kept = (i.get('ids') or [None])[0]
    lo, hi = i.get('bounds')
    corners = e.call(cmd='brush', op='corners', brush=kept)['corners'] if kept else []
    print('merged', i.get('ids'), lo, hi, len(corners), hist[-1:])
    check(i.get('selected') == 1 and len(corners) == 8 and abs(lo[0] - A[0][0]) < 0.01 and abs(hi[0] - B[1][0]) < 0.01, f'one box over both: {lo} {hi}, {len(corners)} corners')
    check(len(hist) == n0 + 1 and hist[-1].get('label') == 'Слить блоки', f'one undo step: {hist[-1:]}')
    check(not e.try_call(cmd='brush', op='corners', brush=b)[0], 'the second brush is gone')
    print(e.shot('merged'))
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    back = [e.try_call(cmd='brush', op='corners', brush=x)[0] for x in (a, b)]
    check(all(back), f'Ctrl+Z gives both back: {back}')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)

    # 2. a gap: refused, nothing changes
    i = pick(e, (A[0], B[1]), GAP)
    n0 = len(e.call(cmd='history').get('undo') or [])
    sel = i.get('ids') or []
    e.click('brush:merge', frames=10)
    e.settle(6)
    m = say(e)
    hist = e.call(cmd='history').get('undo') or []
    check(len(sel) == 2 and len(hist) == n0 and 'Не вышло' in m and 'щель' in m, f'a pair with a gap is refused, plainly: {sel}; {m}')
    print(e.shot('gap_refused'))

    # 3. texture lock: turning by the card's button carries the texture along
    e.call(cmd='brush', op='select', ids=[kept])
    e.settle(6)
    before = face_map(e, kept, 2)
    e.call(cmd='brush', op='select', ids=[kept])
    e.settle(6)
    e.click('brush:rot_l', frames=8)
    e.settle(6)
    after = face_map(e, kept, 2)
    bm, am = before.get('map') or {}, after.get('map') or {}
    print('texture before', bm, 'after', am)
    turned = bm and am and abs(abs(am['u'][0]) - abs(bm['u'][1])) < 1e-3 and abs(abs(am['u'][1]) - abs(bm['u'][0])) < 1e-3
    check(turned, f'the texture axes turned with the block: {bm.get("u")} -> {am.get("u")}')

    # 4. save; the merged brush is there after a restart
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
    ok, c = e.try_call(cmd='brush', op='corners', brush=kept)
    check(ok and len(c.get('corners') or []) == 8, f'the merged brush is back after a restart: {ok}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
