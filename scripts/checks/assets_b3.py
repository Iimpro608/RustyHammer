"""Modular building, B3–B4, through real input: «Строить из набора» in the catalogue opens the build strip along the bottom of the view;
keys 1–9 take its pieces into the place tool (not the tool groups the digits switch otherwise), a placed piece snaps
flush against one that stands and goes in as prop_static, the strip counts static props; the strip closes with its ×. Usage: assets_b3.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'b3_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhkit', ents, roof=False)
SET = 'Стены'
WALL2 = 'models/props_debris/concrete_section128wall001a.mdl'
CRATE = 'models/props_junk/wood_crate001a.mdl'


def tool(ed):
    return ed.call(cmd='ui').get('tool')


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='kit', name=SET, add=[WALLM, WALL2, CRATE])
    ed.call(cmd='camera', pos=[220, 420, 1000], ang=[89.9, 90])
    ed.settle(6)
    to_screen = mapping(ed)
    ed.key('Escape', frames=3)

    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('quick:bar', frames=6)
    check(ed.rect('kit:bar') is not None, '«Строить из набора» opens the build strip')
    check(all(ed.rect(f'kit:bar:{i}') for i in (1, 2, 3)) and not ed.rect('kit:bar:4'), 'three pieces, keys 1–3')
    ed.settle(20)
    ed.shot('1_strip')

    # 2 takes the second piece; digits do not switch tool groups while the strip is open
    ed.key('2', frames=6)
    t = tool(ed)
    check(isinstance(t, str) and WALL2 in t, f'key 2 takes the second piece: {t}')
    ed.key('1', frames=6)
    t = tool(ed)
    check(isinstance(t, str) and WALLM in t, f'key 1 takes the first: {t}')

    # put it down 12 units short of A's far end: it lands flush
    a = ent(ed, 300)
    abox = a['box']
    ln = abox[1][1] - abox[0][1]
    at = to_screen(a['origin'][0] + 4, a['origin'][1] + ln + 12)
    ed.inp({'move': at}, {'wait': 4}, frames=4)
    snap = ed.call(cmd='ui').get('kit_snap')
    check(snap and snap['against'], f'the placing ghost stands against A: {snap}')
    ed.shot('2_ghost')
    ed.inp({'click': 'left'}, frames=8)
    new = [e for e in ed.call(cmd='list', model=WALLM)['entities'] if e['id'] not in (300, 301)]
    check(len(new) == 1, f'one piece put down: {len(new)}')
    if new:
        b = new[0]['box']
        check(abs(b[0][1] - abox[1][1]) < 0.6 and abs(b[0][0] - abox[0][0]) < 0.6 and abs(b[0][2] - abox[0][2]) < 0.6,
              f'flush with A, in line, same floor: {b[0]} vs A {abox}')
        check(new[0]['class'] == 'prop_static', 'it is a prop_static')
    ed.settle(6)
    cnt = ed.rect('kit:bar:count')
    check(cnt is not None, 'the strip shows the static count')
    ed.shot('3_placed')

    # closes with ×; then 1 is a tool group key again
    ed.key('Escape', frames=4)
    ed.click('kit:bar:close', frames=6)
    check(ed.rect('kit:bar') is None, 'the × closes the strip')
    ed.key('1', frames=6)
    t = tool(ed)
    check(not (isinstance(t, str) and '.mdl' in t), f'with the strip closed 1 is not a piece: {t}')
finally:
    ed.stop()
finish()
