"""Modular building, B2, through real input: the «+» handle past the end of a selected wall piece, pulled three
lengths along it, lays three copies end to end, flush, as one undo step; undo gives the file back byte for byte, redo
brings the row back. Usage: assets_b2.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'b2_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhkit', ents, roof=False)


def walls(ed):
    return sorted(ed.call(cmd='list', model=WALLM)['entities'], key=lambda e: e['id'])


def wait_saved(ed):
    t0 = time.time()
    while ed.unsaved() is not False and time.time() - t0 < 20:
        time.sleep(0.2)


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[220, 420, 1000], ang=[89.9, 90])
    ed.settle(6)
    to_screen = mapping(ed)
    ed.key('Escape', frames=3)
    a = ent(ed, 300)
    ed.click_at(*to_screen(a['origin'][0], a['origin'][1]), frames=6)
    ed.settle(4)
    check(ed.rect('kit:row:+') is None, 'strip closed: a selected piece shows no «+»')
    ed.key('Escape', frames=3)
    build_strip(ed)
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait_saved(ed)
    before = open(vmf, 'rb').read()

    ed.click_at(*to_screen(a['origin'][0], a['origin'][1]), frames=6)
    check(ent(ed, 300)['selected'], 'a click picks the piece')
    ed.settle(4)
    r = ed.rect('kit:row:+')
    check(r is not None and ed.rect('kit:row:-') is not None, 'both ends show a «+» handle')
    ed.shot('1_handles')
    abox = a['box']
    ln = abox[1][1] - abox[0][1]
    # the handle past the far end along y; pulled to where the third copy's middle would be
    to = to_screen(a['origin'][0], a['origin'][1] + 3 * ln)
    # the end that faces the way of the pull
    hs = [[(q[0] + q[2]) / 2, (q[1] + q[3]) / 2] for q in (ed.rect('kit:row:+'), ed.rect('kit:row:-'))]
    h = min(hs, key=lambda p: (p[0] - to[0]) ** 2 + (p[1] - to[1]) ** 2)
    ed.inp({'move': h}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': to, 'frames': 12}}, {'wait': 4}, frames=3)
    ed.shot('2_pulling')
    ed.inp({'release': 'left'}, frames=8)
    ws = walls(ed)
    new = [w for w in ws if w['id'] not in (300, 301)]
    check(len(new) == 3, f'three copies: {len(new)}')
    ys = sorted(w['box'][0][1] for w in new)
    want = [abox[1][1] + k * ln for k in range(3)]
    check(all(abs(y - w) < 0.6 for y, w in zip(ys, want)), f'end to end, flush: {[round(y, 1) for y in ys]} vs {[round(w, 1) for w in want]}')
    check(all(abs(w['box'][0][0] - abox[0][0]) < 0.6 and abs(w['box'][0][2] - abox[0][2]) < 0.6 for w in new), 'in line with the piece, on its floor')
    check(all(w['class'] == 'prop_static' for w in new), 'copies stay prop_static')
    ed.settle(8)
    ed.shot('3_row')

    ed.ctrl('z')
    check(len(walls(ed)) == 2, 'one Ctrl+Z takes the whole row away')
    ed.ctrl('s', frames=10)
    wait_saved(ed)
    check(open(vmf, 'rb').read() == before, 'undo gives the saved file back byte for byte')
    ed.ctrl('y')
    check(len(walls(ed)) == 5, 'Ctrl+Y brings the row back')
finally:
    ed.stop()
finish()
