"""Modular building, B1, through real input: a 128 wall piece carried near another lands flush against it, edges
in line and on its floor, with the landing box and meeting line shown while carried; undo gives the file back byte
for byte; Ctrl carries it freely; R turns it a quarter while carried. Usage: assets_b1.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'b1_{str(scale).replace(".", "")}'
install_copy()
WALLM = 'models/props_debris/concrete_section128wall002a.mdl'
ents = (f'entity\n{{\n\t"id" "300"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n\t"origin" "256 128 64"\n\t"angles" "0 0 0"\n}}\n'
        f'entity\n{{\n\t"id" "301"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n\t"origin" "120 400 64"\n\t"angles" "0 0 0"\n}}\n')
vmf = make_map('rhkit', ents, roof=False)


def ent(ed, i):
    return [e for e in ed.call(cmd='list', model=WALLM)['entities'] if e['id'] == i][0]


def mapping(ed):
    """Window point of a ground point at the pieces' pivot height, from two pivots and where their handles show."""
    pts = []
    for i in (300, 301):
        ed.call(cmd='select', ids=[i])
        ed.settle(4)
        h = ed.call(cmd='ui')['handles']
        pts.append((h['pivot'], h['centre'], h['tips'][0]))
    (w0, s0, tip), (w1, s1, _) = pts
    wa, wb = complex(w0[0], w0[1]), complex(w1[0], w1[1])
    sa, sb = complex(s0[0], s0[1]), complex(s1[0], s1[1])
    # the screen's y runs down: the view can be a mirror image of the ground, which two points cannot tell;
    # the X arrow says which way +X goes
    plain = (sb - sa) / (wb - wa)
    mirror = (sb - sa) / (wb - wa).conjugate()
    want = complex(tip[0], tip[1]) - sa
    flip = abs(mirror / abs(mirror) - want / abs(want)) < abs(plain / abs(plain) - want / abs(want))

    def to_screen(x, y):
        d = complex(x, y) - wa
        z = sa + (mirror * d.conjugate() if flip else plain * d)
        return [z.real, z.imag]
    return to_screen


def carry(ed, to_screen, frm, to, mid=(), hold_ctrl=False, look=None):
    """Press on the piece's handle centre, carry it there in steps (keys in `mid` pressed halfway), let go."""
    a, b = to_screen(*frm), to_screen(*to)
    steps = []
    if hold_ctrl:
        steps.append({'key_down': 'Control'})
    steps += [{'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2},
              {'drag': {'to': [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], 'frames': 8}}]
    for k in mid:
        steps.append({'key': k})
    steps += [{'drag': {'to': b, 'frames': 8}}, {'wait': 4}]
    ed.inp(*steps, frames=3)
    snap = ed.call(cmd='ui').get('kit_snap')
    if look:
        ed.shot(look)
    ed.inp({'release': 'left'}, *([{'key_up': 'Control'}] if hold_ctrl else []), frames=6)
    return snap


def boxes(ed):
    a, b = ent(ed, 300), ent(ed, 301)
    return a, b, a['box'], b['box']


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[220, 300, 900], ang=[89.9, 90])
    ed.settle(6)
    to_screen = mapping(ed)
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    t0 = time.time()
    while ed.unsaved() is not False and time.time() - t0 < 20:
        time.sleep(0.2)
    before = open(vmf, 'rb').read()

    # pick B with a click, carry it to end 10 short of A's far end and 5 off sideways
    b0 = ent(ed, 301)['origin']
    ed.click_at(*to_screen(b0[0], b0[1]), frames=6)
    check(ent(ed, 301)['selected'], 'a click picks the piece')
    _, _, abox, bbox = boxes(ed)
    a_hi_y = abox[1][1]
    half = (bbox[1][1] - bbox[0][1]) / 2
    target = (abox[0][0] + (b0[0] - bbox[0][0]) + 5, a_hi_y + half + 10 + (b0[1] - (bbox[0][1] + half)))
    snap = carry(ed, to_screen, b0[:2], target, look='1_carry')
    check(snap and snap['against'] and snap['step'] == 128 and snap['lines'] >= 1, f'while carried: kit 128, against a neighbour, a meeting line: {snap}')
    a, b, abox, bbox = boxes(ed)
    check(abs(bbox[0][1] - abox[1][1]) < 0.6, f'flush face to face: B starts where A ends ({bbox[0][1]:.1f} vs {abox[1][1]:.1f})')
    check(abs(bbox[0][0] - abox[0][0]) < 0.6, f'edges in line: {bbox[0][0]:.1f} vs {abox[0][0]:.1f}')
    check(abs(bbox[0][2] - abox[0][2]) < 0.6, f'same floor: {bbox[0][2]:.1f} vs {abox[0][2]:.1f}')
    ed.settle(8)
    ed.shot('2_landed')

    # undo is byte-exact
    ed.ctrl('z')
    ed.ctrl('s', frames=10)
    t0 = time.time()
    while ed.unsaved() is not False and time.time() - t0 < 20:
        time.sleep(0.2)
    check(open(vmf, 'rb').read() == before, 'undo gives the saved file back byte for byte')

    # with Ctrl it goes where it is put
    b0 = ent(ed, 301)['origin']
    snap = carry(ed, to_screen, b0[:2], target, hold_ctrl=True, look='3_ctrl')
    check(not snap, f'Ctrl: no kit snap while carried: {snap}')
    a, b, abox, bbox = boxes(ed)
    check(bbox[0][1] - abox[1][1] > 4, f'Ctrl: left with a gap ({bbox[0][1] - abox[1][1]:.1f})')
    ed.ctrl('z')

    # R turns it a quarter while carried, it still lands flush
    b0 = ent(ed, 301)['origin']
    # turned, it lies along x: aimed 10 short of A's side, near A's far end
    _, _, abox, _ = boxes(ed)
    snap = carry(ed, to_screen, b0[:2], (abox[1][0] + 64 + 10, abox[1][1] - 12), mid=('r',), look='4_turned')
    b = ent(ed, 301)
    yaw = (b.get('angles') or [0, 0, 0])[1] % 360
    check(abs(yaw - 90) < 0.5 or abs(yaw - 270) < 0.5, f'R turned it a quarter: angles {b.get("angles")}')
    check(snap and snap['against'], f'and it lands against A: {snap}')
    _, _, abox, bbox = boxes(ed)
    check(abs(bbox[0][0] - abox[1][0]) < 0.6, f'turned, flush against A\'s side: {bbox[0][0]:.1f} vs {abox[1][0]:.1f}')
    ed.settle(10)
    ed.shot('5_turned_landed')
    time.sleep(0.4)
    check(ed.call(cmd='ui').get('kit_snap') is None, 'nothing left drawn after letting go')

    # seen from an angle: held a little off, it stays against A and the seam shows
    _, _, abox, _ = boxes(ed)
    ed.call(cmd='camera', pos=[abox[1][0] + 260, abox[1][1] - 300, 260], ang=[30, 125])
    ed.settle(6)
    c = ed.call(cmd='ui')['handles']['centre']
    ed.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [c[0] + 14, c[1] + 6], 'frames': 6}}, {'wait': 4}, frames=3)
    snap = ed.call(cmd='ui').get('kit_snap')
    ed.shot('6_angled_carry')
    ed.inp({'release': 'left'}, frames=6)
    check(snap and snap['against'], f'held a little off it stays against A: {snap}')
finally:
    ed.stop()
finish()
