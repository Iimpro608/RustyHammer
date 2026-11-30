"""Alt at the press copies, Alt in the drag lifts, through real input. A wall piece dragged by its body with Alt
held at the press leaves the piece where it was and puts a copy where the drag ends (readout says «копия»), as one
undo step that gives the saved file back byte for byte; a copy whose Alt is let go and pressed again on the way is
lifted too; Alt pressed only in the drag lifts the piece itself and makes no copy. Usage: assets_altcopy.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'alt_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhkit', ents, roof=False)


def walls(ed):
    return sorted(ed.call(cmd='list', model=WALLM)['entities'], key=lambda e: e['id'])


def wait_saved(ed):
    t0 = time.time()
    while ed.unsaved() is not False and time.time() - t0 < 20:
        time.sleep(0.2)


def readout(ed):
    return (ed.call(cmd='ui').get('handles') or {}).get('readout') or ''


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[220, 420, 1000], ang=[89.9, 90])
    ed.settle(6)
    to_screen = mapping(ed)
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait_saved(ed)
    before = open(vmf, 'rb').read()
    b0 = ent(ed, 301)
    at = to_screen(b0['origin'][0], b0['origin'][1])
    far = to_screen(b0['origin'][0] + 200, b0['origin'][1] + 40)

    # 1. Alt held at the press: a copy
    ed.inp({'move': at}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'wait': 2},
           {'drag': {'to': far, 'frames': 12}}, {'wait': 4}, frames=3)
    ro = readout(ed)
    check('копия' in ro, f'the readout says it is a copy: {ro!r}')
    stays = ed.call(cmd='ui').get('copy_stays')
    check(stays == 1, f'a ghost marks the place the piece stays at: {stays}')
    ed.shot('1_copying')
    ed.inp({'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=8)
    ws = walls(ed)
    b = ent(ed, 301)
    new = [w for w in ws if w['id'] not in (300, 301)]
    check(abs(b['origin'][0] - b0['origin'][0]) < 0.1 and abs(b['origin'][1] - b0['origin'][1]) < 0.1, f'the piece stays: {b["origin"]} vs {b0["origin"]}')
    check(len(new) == 1, f'one copy: {len(new)}')
    if new:
        dx = new[0]['origin'][0] - b0['origin'][0]
        check(dx > 120, f'the copy stands where the drag ended (dx {dx:+.0f})')
        check(abs(new[0]['origin'][2] - b0['origin'][2]) < 1, 'on the same floor')
        check(new[0]['selected'] and not b['selected'], 'the copy is selected')
    ed.settle(6)
    ed.shot('2_copied')
    ed.ctrl('z')
    check(len(walls(ed)) == 2, 'one Ctrl+Z takes the copy away')
    ed.ctrl('s', frames=10)
    wait_saved(ed)
    check(open(vmf, 'rb').read() == before, 'undo gives the saved file back byte for byte')

    # 2. Alt at the press, let go, pressed again on the way: a lifted copy
    up = [far[0], far[1] - 90]
    ed.key('Escape', frames=3)
    ed.inp({'move': at}, {'wait': 2}, {'key_down': 'Alt'}, {'press': 'left'}, {'wait': 2},
           {'drag': {'to': far, 'frames': 10}}, {'wait': 2}, {'key_up': 'Alt'}, {'wait': 3}, {'key_down': 'Alt'}, {'wait': 2},
           {'drag': {'to': up, 'frames': 10}}, {'wait': 3}, {'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=8)
    new = [w for w in walls(ed) if w['id'] not in (300, 301)]
    b = ent(ed, 301)
    check(len(new) == 1 and abs(b['origin'][2] - b0['origin'][2]) < 0.1, f'a copy again, the piece in place ({len(new)})')
    if new:
        dz = new[0]['origin'][2] - b0['origin'][2]
        check(dz > 20, f'Alt pressed again on the way lifts the copy ({dz:+.0f})')
    ed.ctrl('z')

    # 3. Alt only in the drag: the piece itself goes up, no copy
    ed.key('Escape', frames=3)
    ed.inp({'move': at}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [at[0] + 20, at[1]], 'frames': 6}}, {'wait': 2},
           {'key_down': 'Alt'}, {'wait': 2}, {'drag': {'to': [at[0] + 20, at[1] - 90], 'frames': 10}}, {'wait': 3},
           {'release': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=8)
    b = ent(ed, 301)
    check(len(walls(ed)) == 2, f'no copy when Alt comes after the press ({len(walls(ed))})')
    dz = b['origin'][2] - b0['origin'][2]
    check(dz > 20, f'the piece itself is lifted ({dz:+.0f})')
finally:
    ed.stop()
finish()
