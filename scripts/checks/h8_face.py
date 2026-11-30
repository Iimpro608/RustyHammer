"""Build tool and the brush grips, through real input on the sbhouse test map: a built wall picked in «Выбор»
says on its card that it is a part of «Строить»; dragging its top grip makes the wall taller, its front grip
thicker with the back face kept, its end grip longer, each through the wall's recipe in one undo step, with
the part still a part; a corner dragged in «Вершины» makes it plain brushes, the card says so, and Ctrl+Z
brings the part back; save and reopen.
usage: h8_face.py [scale]; leaves maps/h8f_<scale>.vmf for h_vbsp.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h8f_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def walls():
    return [p for p in info()['parts'] if p['kind'] == 'wall']


def rects(prefix):
    return {k: v for k, v in (ed.ui().get('rects') or {}).items() if k.startswith(prefix)}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def nearest(gr, p):
    return min(gr, key=lambda k: (centre(gr[k])[0] - p[0]) ** 2 + (centre(gr[k])[1] - p[1]) ** 2)


def undo_n():
    return len(ed.call(cmd='history').get('undo') or [])


def binfo():
    return ed.call(cmd='brush', op='info')


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def away():
    # the move gizmo sits where the brush was clicked; hovering it hides the grips
    v = ed.ui().get('view_rect')
    ed.inp({'move': [v[0] + 40, v[3] - 40]}, {'wait': 3}, frames=6)


def drag_grip(k, dx, dy):
    t = centre(rects('grip:')[k])
    ed.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0] + dx, t[1] + dy], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=12)
    ed.settle(8)
    away()


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.call(cmd='camera', pos=[220, -620, 300], ang=[18, 105])
    ed.settle(8)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    if info()['plinth']:
        ed.click('build:plinth')
    pa, pb = px((-128, 0, 0), (128, 0, 0))
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=8)
    w0 = walls()
    check(len(w0) == 1 and w0[0]['brushes'] == 1, f'one wall, one brush: {w0}')
    w0 = w0[0]
    sid = w0['solids'][0]

    # «Выбор»: a click on the wall picks its brush; the card says it is built
    ed.call(cmd='tool', name='select')
    ed.settle(6)
    ed.inp({'move': px((40, w0['a'][1] - w0['t'] / 2, w0['base'] + 60))[0]}, {'wait': 3}, {'click': 'left'}, frames=10)
    ed.settle(10)
    away()
    b = binfo()
    check(b['selected'] == 1 and b['built'] == 1, f'the wall brush picked, one built part: {b["selected"]} {b["built"]}')
    check(rects('brush:built'), 'the card says it is a part of «Строить»')
    ed.shot('1_card_built')
    gr = rects('grip:')
    check(len(gr) >= 3, f'face grips: {sorted(gr)}')

    # the top up
    top = nearest(gr, px((0, w0['a'][1], w0['top']))[0])
    n0 = undo_n()
    drag_grip(top, 0, -60)
    w1 = walls()
    check(len(w1) == 1 and w1[0]['top'] > w0['top'] + 1 and w1[0]['base'] == w0['base'], f'taller through the recipe: {w0["top"]} -> {[w["top"] for w in w1]}')
    check(undo_n() == n0 + 1, f'one undo step: {undo_n() - n0}')
    b = binfo()
    check(b['built'] == 1 and b['released'] == 0 and b['selected'] == len(w1[0]['solids']), f'still a part, its brushes selected: {b["built"]} {b["released"]} {b["selected"]}')
    ctrl('z')
    check(walls()[0]['top'] == w0['top'], 'Ctrl+Z gives the old height')
    ctrl('y')
    w1 = walls()[0]

    # the front face out: thicker, the back face stays
    ed.call(cmd='brush', op='select', brush=w1['solids'][0]) if binfo()['selected'] != 1 else None
    ed.settle(8)
    gr = rects('grip:')
    front = nearest(gr, px((0, w1['a'][1] - w1['t'] / 2, (w1['base'] + w1['top']) / 2))[0])
    # a real drag: the grip counts from where the press met it, so a few pixels stay under half a grid step
    drag_grip(front, 0, 24)
    w2 = walls()[0]
    back0, back2 = w1['a'][1] + w1['t'] / 2, w2['a'][1] + w2['t'] / 2
    check(w1['t'] < w2['t'] <= 128 and abs(back2 - back0) < 0.01, f'thickness {w1["t"]} -> {w2["t"]}, back face {back0} -> {back2}')

    # the right end out: longer, the left end stays
    ed.settle(8)
    gr = rects('grip:')
    end = nearest(gr, px((w2['b'][0], w2['b'][1], (w2['base'] + w2['top']) / 2))[0])
    drag_grip(end, 60, 0)
    w3 = walls()[0]
    check(w3['b'][0] > w2['b'][0] + 1 and w3['a'] == w2['a'], f'longer to the right: {w2["b"]} -> {w3["b"]}, a {w3["a"]}')
    ed.shot('2_after_grips')

    # «Вершины»: a corner moved by hand makes the wall plain brushes, and the card says so
    ed.call(cmd='tool', name='vertex')
    ed.settle(10)
    away()
    vs = rects('vert:')
    check(len(vs) >= 4, f'corner grips: {len(vs)}')
    k = min(vs, key=lambda k: centre(vs[k])[1])
    t = centre(vs[k])
    n0 = undo_n()
    ed.inp({'move': t}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'drag': {'to': [t[0], t[1] - 40], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, {'key_up': 'Alt'}, frames=12)
    ed.settle(10)
    b = binfo()
    check(not walls() and b['released'] == 1, f'the wall is plain brushes now: {len(walls())} parts, released {b["released"]}')
    ed.call(cmd='tool', name='select')
    ed.settle(8)
    check(rects('brush:released'), 'the card says the part became plain brushes')
    ed.shot('3_released')
    ctrl('z')
    ed.settle(8)
    w4 = walls()
    check(len(w4) == 1 and w4[0]['b'] == w3['b'] and w4[0]['top'] == w3['top'], f'Ctrl+Z brings the part back: {w4}')

    before = sorted((p['kind'], str(p.get('a')), p.get('t'), p.get('top')) for p in info()['parts'])
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((p['kind'], str(p.get('a')), p.get('t'), p.get('top')) for p in info()['parts'])
    check(after == before, f'after reopening the same parts: {after}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
