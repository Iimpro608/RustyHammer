"""Build tool, item 1 (walls), through real input on a small plain test map in the sbhouse sandbox:
drag a wall, chain corners, close a loop, cancel with the right button and Esc, Ctrl for free ends,
undo heals the corner, a wall across a slope, save and reopen keeps what the walls are.
usage: h1_wall.py [scale]   (WF_SCALE, 1.0 or 1.5)"""
import json, os, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h1_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def parts():
    return [p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall']


def drag(a, b, frames=16, mods=()):
    steps = [{'key_down': m} for m in mods] + [{'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 2}, {'release': 'left'}] + [{'key_up': m} for m in mods]
    ed.inp(*steps, frames=6)


def click(p, frames=6):
    ed.inp({'move': p}, {'wait': 2}, {'click': 'left'}, frames=frames)


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.call(cmd='camera', pos=[-300, -1000, 560], ang=[35, 75])
    ed.settle(10)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    # these checks are about walls in the ground; the plinth has h_plinth.py
    ed.house(op='settings', plinth=False)
    check(ed.ui().get('tool') == 'Build', 'tool strip tile switches to the build tool')

    # 1. one wall by dragging; the ghost is there while the button is held
    a, b = px((-256, -256, 0), (128, -256, 0))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, frames=4)
    i = ed.house(op='info')
    check(i['drawing'] and i['drawing']['held'] and i['readout'] and '384' in i['readout'], f'readout while dragging: {i["readout"]}')
    ed.shot('1_drag')
    ed.inp({'release': 'left'}, frames=6)
    w = parts()
    check(len(w) == 1 and w[0]['a'] == [-256, -256] and w[0]['b'] == [128, -256], f'one wall from the drag: {[(x["a"], x["b"]) for x in w]}')
    check(w and w[0]['bottom'] == -16 and w[0]['top'] == 144, f'bottom -16 (16 into the ground), top 144: {w and (w[0]["bottom"], w[0]["top"])}')

    # 2. the chain goes on with clicks: two more corners, then back onto the first point closes it
    c, d, e = px((128, 128, 0), (-256, 128, 0), (-256, -256, 0))
    click(c)
    click(d)
    ed.shot('2_chain')
    click(e)
    i = ed.house(op='info')
    w = parts()
    check(len(w) == 4, f'four walls after closing the loop: {len(w)}')
    check(i['drawing'] is None, 'closing on the first point ends the chain')
    ed.key('Escape')
    check(ed.ui().get('tool') == 'Select', 'Esc with no chain leaves the tool')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.call(cmd='camera', pos=[-560, -560, 330], ang=[22, 45])
    ed.settle(6)
    ed.shot('3_room_corner')
    ed.call(cmd='camera', pos=[-262, -262, 200], ang=[60, 45])
    ed.settle(6)
    ed.shot('3b_corner_top')
    ed.call(cmd='camera', pos=[0, 0, 300], ang=[30, 225])
    ed.settle(6)
    ed.shot('3c_inside')
    ed.call(cmd='camera', pos=[-300, -1000, 560], ang=[35, 75])
    ed.settle(6)

    # 3. right click during a drag drops it; Esc drops a chain
    n0 = len(parts())
    f, g = px((400, -256, 0), (400, 128, 0))
    ed.inp({'move': f}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': g, 'frames': 10}}, {'click': 'right'}, {'wait': 2}, {'release': 'left'}, frames=6)
    check(len(parts()) == n0 and ed.house(op='info')['drawing'] is None, 'right click during the drag: no wall, nothing being drawn')
    click(f)
    i = ed.house(op='info')
    if i['drawing'] is None:
        print('   debug:', ed.ui().get('tool'), i['kind'], i['hint'], i['snap'], f)
    check(i['drawing'] is not None, 'a click starts a chain')
    ed.key('Escape')
    i = ed.house(op='info')
    check(i['drawing'] is None and ed.ui().get('tool') == 'Build', 'Esc drops the chain and keeps the tool')

    # 4. a T: a wall from the middle of the long wall stops at its face; undo takes it away in one step
    h, k = px((-64, -256, 0), (-64, -600, 0))

    drag(h, k)
    w = parts()
    t = [x for x in w if x['a'] == [-64, -256] or x['b'] == [-64, -256]]
    check(len(w) == n0 + 1 and len(t) == 1, f'T wall drawn from the wall line: {[(x["a"], x["b"]) for x in w]}')
    ed.shot('4_tee')

    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    check(len(parts()) == n0, f'Ctrl+Z takes the T wall away in one step: {len(parts())}')

    # 5. Ctrl draws without the grid
    m, n = px((300, 300, 0), (517, 300, 0))
    m2 = [m[0] + 3.3, m[1] + 2.1]
    ed.call(cmd='camera', pos=[300, -400, 560], ang=[45, 90])
    ed.settle(6)
    m, n = px((300, 300, 0), (517, 333, 0))
    drag([m[0] + 3.3, m[1] + 2.1], n, mods=('Control',))
    w = parts()
    free = [x for x in w if x['a'][0] > 250]
    off_grid = free and any(v % 16 != 0 for v in free[0]['a'] + free[0]['b'])
    check(len(free) == 1 and off_grid, f'Ctrl: ends off the 16 grid: {free and (free[0]["a"], free[0]["b"])}')
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)

    # 6. a wall across the slope (ground 0 -> 96 between x 512 and 1536): level top, bottom under the low end
    ed.call(cmd='camera', pos=[980, -1500, 700], ang=[30, 90])
    ed.settle(6)
    p, q = px((560, -200, 0), (1408, -200, 80))
    drag(p, q, frames=24)
    w = [x for x in parts() if x['a'][0] > 500]
    check(len(w) == 1, f'slope wall drawn: {[(x["a"], x["b"]) for x in w]}')
    if w:
        x = w[0]
        check(abs(x['base'] - 2) <= 3 and x['bottom'] <= x['base'] - 16, f'slope wall: base at the first click ({x["base"]}), bottom under the lowest ground ({x["bottom"]})')
    ed.call(cmd='camera', pos=[980, -620, 160], ang=[8, 90])
    ed.settle(6)
    ed.shot('6_slope')

    # 7. materials from the browser: the card slot opens it, a tile sets the slot
    ed.click('build:mat:out')
    ed.settle(8)
    rects = ed.ui()['rects']
    tile = next((k for k in rects if k.startswith('mat:') and 'stonewall013' in k.lower()), None) or next((k for k in rects if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map')), None)
    check(tile is not None, f'material browser open with tiles ({tile})')
    if tile:
        ed.click(tile)
        mo = ed.house(op='info')['mats'][0]
        check(mo.lower() in tile.lower(), f'the picked tile became the outer material: {mo}')

    # 8. save, reopen: the walls are still walls
    before = sorted((tuple(x['a']), tuple(x['b'])) for x in parts())
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=30)
    time.sleep(1)
    ed.stop()
    txt = open(MAP, encoding='utf-8', errors='replace').read()
    check(txt.count('"rh_part" "wall1') == len(before), f'file has {txt.count(chr(34) + "rh_part" + chr(34))} rh_part keys for {len(before)} walls')
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    after = sorted((tuple(x['a']), tuple(x['b'])) for x in parts())
    check(after == before, f'after reopening the same walls are known: {len(after)}')
    stands(ed, check, 'at the end')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
