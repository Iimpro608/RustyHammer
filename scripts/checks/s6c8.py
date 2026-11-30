"""Stage 6c, blocks for a beginner, through real input: the «Блок» card picks the material by its picture; a
block drawn next to an off-grid neighbour lies on its face and the drag shows the size; face grips grow with
the UI scale, a face seen head-on is dragged by the pointer's height, and a drag the brush would refuse turns
red with its reason before the release; a corner dropped on another one is refused the same way; «Грани»
with no face picked doubles, shifts and turns the texture of the whole block without numbers; the block
with its material survives a save and a restart.
usage: s6c8.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

scale = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_SCALE', '1.0')
tag = 's6c8_' + scale.replace('.', '')
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
# the neighbour: its +x face off the grid, so only the stick puts the new block on it
N_LO, N_HI = [-8400, 11440, 649], [-8202, 11632, 777]


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def rects(e, pre):
    return {k: v for k, v in (e.ui().get('rects') or {}).items() if k.startswith(pre)}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def bounds(e):
    lo, hi = e.call(cmd='brush', op='info').get('bounds')
    return lo, hi, [round(hi[k] - lo[k], 3) for k in range(3)]


def face_map(e, sid, side):
    e.call(cmd='face', op='select', brush=sid, side=side)
    m = e.call(cmd='face', op='info')
    e.call(cmd='face', op='clear')
    return m


def say(e):
    u = e.ui()
    return f"{u.get('toast') or ''} | {u.get('status_msg') or ''}"


e = Ed(tag, {'WF_SCALE': scale})
sid = None
mat = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    e.settle(8)
    nb = e.call(cmd='brush', op='box', lo=N_LO, hi=N_HI)['created']
    e.call(cmd='brush', op='clear')

    # 1. «Блок»: the material by its picture
    e.call(cmd='tool', name='block')
    e.settle(6)
    check(e.rect('block:material') is not None, 'the «Блок» card shows the material picture')
    e.click('block:material', frames=8)
    check(e.rect('mat:search') is not None, 'a click on it opens the material window')
    e.click('mat:search', frames=4)
    e.inp({'text': 'stonewall006'}, frames=12)
    e.settle(20)
    tiles = sorted(k for k in rects(e, 'mat:') if 'stonewall006' in k)
    print('tiles:', tiles[:6])
    check(bool(tiles), f'the search finds stone walls: {tiles[:3]}')
    print(e.shot('materials'))
    if tiles:
        mat = tiles[0][4:]
        e.click(tiles[0], frames=10)
    got = (e.ui().get('block') or {}).get('material') or ''
    check(mat is not None and got.lower() == mat.lower() and e.rect('mat:search') is None, f'the pick becomes the block material and the window closes: {got}')

    # 2. a block drawn 6 units off the neighbour's +x face lies on it; the size shows while dragging
    z = N_LO[2]
    a, b = px(e, (N_HI[0] + 6, N_LO[1] + 20, z), (N_HI[0] + 140, N_LO[1] + 170, z))
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    bl = e.ui().get('block') or {}
    print('dragging:', bl)
    box = bl.get('box')
    check(box is not None and abs(box[0][0] - N_HI[0]) < 0.01 and (bl.get('stuck') or [False])[0], f'the drag lies on the neighbour\'s face: {bl}')
    check(e.rect('block:size') is not None, 'the size shows over the drag')
    print(e.shot('drag_stick'))
    n0 = len(e.call(cmd='history').get('undo') or [])
    e.inp({'release': 'left'}, frames=12)
    e.settle(8)
    hist = e.call(cmd='history').get('undo') or []
    check(len(hist) == n0 + 1 and hist[-1].get('label') == 'Новый блок', f'one undo step: {hist[-1:]}')
    info = e.call(cmd='brush', op='info')
    sid = (info.get('ids') or [None])[0]
    lo, hi, s = bounds(e)
    check(abs(lo[0] - N_HI[0]) < 0.01, f'the new block meets the neighbour flush: lo {lo} (neighbour +x {N_HI[0]})')
    hg = info.get('height') or {}
    check(hg.get('max') is not None and hg['max'] <= 1.0, f'it stands on the ground, not in the air: {hg}')
    fm = face_map(e, sid, 0)
    check((fm.get('material') or '').lower() == (mat or '-').lower(), f'its sides have the picked material: {fm.get("material")}')

    # 3. face grips: their size follows the UI scale; a refused drag is red with its reason before the release
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)
    g = rects(e, 'grip:')
    if not g:
        u = e.ui()
        print('no grips: tool', u.get('tool'), 'sel', e.call(cmd='brush', op='info').get('ids'), 'over_ui', u.get('over_ui'), 'popup', u.get('popup_open'))
        print(e.shot('no_grips'))
    w = min(r[2] - r[0] for r in g.values()) if g else 0
    # rects are in window points: WF_SCALE stretches points to pixels, the editor's own UI scale makes more points
    check(g and w >= 11.0, f'grips are {w:.1f} points wide at scale {scale}')
    top = centre(g['grip:0']) if 'grip:0' in g else None
    check(top is not None, f'the top has a grip: {sorted(g)}')
    lo0, hi0, s0 = bounds(e)
    e.inp({'move': top}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [top[0], top[1] + 420], 'frames': 14}}, {'wait': 4}, frames=4)
    gd = e.ui().get('grip_drag') or {}
    print('refused drag:', gd)
    check(bool(gd.get('refused')), f'pulling the top through the bottom is refused while dragging: {gd}')
    print(e.shot('grip_refused'))
    e.inp({'release': 'left'}, frames=12)
    e.settle(6)
    lo1, hi1, s1 = bounds(e)
    m = say(e)
    check(s1 == s0 and 'Грань так не встанет' in m, f'nothing changes, and the refusal says why: {s0}->{s1}; {m}')

    # head-on: looking straight at the -y face, the grip goes by the pointer's height
    cx = (lo1[0] + hi1[0]) / 2
    e.call(cmd='camera', pos=[cx, lo1[1] - 420, (lo1[2] + hi1[2]) / 2], ang=[0, 90])
    e.settle(10)
    g = rects(e, 'grip:')
    print('head-on grips:', sorted(g))
    check(len(g) == 1, f'only the face turned to the camera has a grip: {sorted(g)}')
    if g:
        c = centre(next(iter(g.values())))
        e.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [c[0], c[1] - 90], 'frames': 14}}, {'wait': 4}, frames=4)
        print('head-on drag:', e.ui().get('grip_drag'))
        print(e.shot('grip_head_on'))
        e.inp({'release': 'left'}, frames=12)
        e.settle(6)
    lo2, hi2, s2 = bounds(e)
    grow = s2[1] - s1[1]
    check(grow >= 16 and abs(grow / 16 - round(grow / 16)) < 1e-6 and abs(hi2[1] - hi1[1]) < 0.01 and lo2[1] < lo1[1], f'pulling up brings the face toward the camera by grid steps: {s1} -> {s2}')

    # 4. «Вершины»: a corner pulled across the top would dent the block: refused, red, with the reason
    e.call(cmd='camera', **CAM)
    e.settle(6)
    e.call(cmd='tool', name='vertex')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)
    corners = e.call(cmd='brush', op='corners', brush=sid)['corners']
    tops = [c for c in corners if abs(c[2] - hi2[2]) < 0.01]
    # three quarters of the way to the opposite top corner: inside the top, so the corner would be lost
    far = next(c for c in tops if abs(c[0] - tops[0][0]) > 1 and abs(c[1] - tops[0][1]) > 1)
    mid = [tops[0][k] + 0.75 * (far[k] - tops[0][k]) for k in range(3)]
    vr = rects(e, 'vert:')
    pts = px(e, tops[0], mid)
    ia = min(vr, key=lambda k: (centre(vr[k])[0] - pts[0][0]) ** 2 + (centre(vr[k])[1] - pts[0][1]) ** 2) if vr else None
    if ia:
        c0 = centre(vr[ia])
        e.inp({'move': c0}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pts[1], 'frames': 14}}, {'wait': 4}, frames=4)
        gd = e.ui().get('grip_drag') or {}
        print('corner drag:', gd)
        check(bool(gd.get('refused')), f'the dent is refused while dragging: {gd}')
        print(e.shot('corner_refused'))
        e.inp({'release': 'left'}, frames=12)
        e.settle(6)
    lo3, hi3, s3 = bounds(e)
    check(s3 == s2 and 'Вершину так не сдвинуть' in say(e), f'the block keeps its shape and the refusal is plain: {say(e)}')

    # 5. «Грани» with no face picked: the whole block, without numbers
    before = face_map(e, sid, 0)
    e.call(cmd='tool', name='faces')
    e.call(cmd='face', op='clear')
    e.settle(8)
    n0 = len(e.call(cmd='history').get('undo') or [])
    for k in ('face:grow', 'face:nudge_r', 'face:rot_l90'):
        check(e.rect(k) is not None, f'{k} is on the card with no face picked')
        e.click(k, frames=8)
    e.settle(6)
    print(e.shot('faces_whole'))
    after = face_map(e, sid, 0)
    side3 = face_map(e, sid, 3)
    bm, am = before.get('map') or {}, after.get('map') or {}
    print('before', bm, 'after', am, 'side 3', side3.get('map'))
    sc_ok = bm and am and all(abs(abs(am['scale'][k]) - 2 * abs(bm['scale'][k])) < 1e-6 for k in (0, 1))
    check(sc_ok, f'«Крупнее» doubled the texture: {bm.get("scale")} -> {am.get("scale")}')
    check(am and abs(((am['rot'] - bm['rot']) % 360) - 90) < 1e-3, f'«⟲ 90°» turned it a quarter: {bm.get("rot")} -> {am.get("rot")}')
    hist = e.call(cmd='history').get('undo') or []
    check(len(hist) == n0 + 3, f'three buttons, three undo steps: {hist[-3:]}')
    check(abs(abs((side3.get('map') or {}).get('scale', [0])[0]) - 2 * abs(bm['scale'][0])) < 1e-6 if bm else False, 'another side changed too: the whole block')

    # 6. save; the block and its material come back after a restart
    e.call(cmd='tool', name='select')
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
    ok, _ = e.try_call(cmd='brush', op='select', brush=sid)
    lo, hi, s = bounds(e) if ok else (None, None, None)
    check(ok and lo and abs(lo[0] - N_HI[0]) < 0.01, f'the block is back after a restart: {lo}')
    fm = face_map(e, sid, 0) if ok else {}
    check((fm.get('material') or '').lower() == (mat or '-').lower(), f'with its material: {fm.get("material")}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
