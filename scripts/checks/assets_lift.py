"""Height while placing, through real input. In «Поставить» Alt held with the mouse going up lifts the ghost by grid
steps while it stays over the same ground point; let go, the ghost follows the cursor at that height and a click puts
the barrel exactly that much above the ground. Ctrl frees the step; the next barrel keeps the height and the chip
says so; a short tap of Alt and «На землю» on the chip put the next one back on the ground; the Alt hold itself is
no undo step. The same for a light and for a block (its bottom that much over the floor). Saved, closed and opened
again, the heights are in the file; a height set and then another map opened is gone there. Usage: assets_lift.py [scale]"""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lift_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhlift', roof=False)
DRUM = 'models/props_c17/oildrum001.mdl'
GRID = 16


def ui(ed):
    return ed.call(cmd='ui') or {}


def lift(ed):
    return ui(ed).get('lift') or {}


def drums(ed):
    return sorted(ed.call(cmd='list', model=DRUM)['entities'], key=lambda e: e['id'])


def lights(ed):
    return sorted(ed.call(cmd='list', **{'class': 'light'})['entities'], key=lambda e: e['id'])


def wait_saved(ed):
    t0 = time.time()
    while ed.unsaved() is not False and time.time() - t0 < 20:
        time.sleep(0.2)


def wait_ghost(ed, timeout=20):
    t0 = time.time()
    while time.time() - t0 < timeout:
        g = ui(ed).get('ghost')
        if g:
            return g
        ed.settle(3)
    return None


def hold_lift(ed, at, dy, ctrl=False, shot=None):
    """Alt down over `at`, the mouse `dy` points up, Alt still down: returns the lift report and the ghost."""
    steps = [{'move': at}, {'wait': 3}]
    if ctrl:
        steps.append({'key_down': 'Control'})
    steps += [{'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [at[0], at[1] - dy], 'frames': 10}}, {'wait': 4}]
    ed.inp(*steps, frames=3)
    u = ui(ed)
    if shot:
        ed.shot(shot)
    return u.get('lift') or {}, u.get('ghost'), u.get('rects') or {}


def let_go(ed, ctrl=False):
    ed.inp({'key_up': 'Alt'}, *([{'key_up': 'Control'}] if ctrl else []), {'wait': 3}, frames=3)


def click(ed, at):
    ed.inp({'move': at}, {'wait': 4}, {'click': 'left'}, frames=8)


def solids_min_z(path):
    """Lowest plane point of every solid of the saved file, by solid id."""
    out = {}
    text = open(path, encoding='utf-8', errors='replace').read()
    for m in re.finditer(r'solid\s*\{\s*"id" "(\d+)"(.*?)\n\t\}', text, re.S):
        zs = [float(z) for z in re.findall(r'\(\S+ \S+ (\S+)\)', m.group(2))]
        out[int(m.group(1))] = min(zs)
    return out


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='view', grid=GRID, snap=True)
    # inside the room, looking down at the floor: every point below meets the floor at z 0
    ed.call(cmd='camera', pos=[256, 20, 300], ang=[42, 90])
    ed.settle(6)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    pts = [[cx - 160, cy + 40], [cx - 60, cy + 60], [cx + 40, cy + 40], [cx + 140, cy + 60], [cx + 90, cy - 30], [cx - 120, cy - 30]]
    ed.call(cmd='tool', name='place', model=DRUM)
    ed.inp({'move': pts[0]}, {'wait': 4}, frames=4)
    check(wait_ghost(ed) is not None, 'the barrel ghost shows under the cursor')
    r = ui(ed).get('rects') or {}
    check('lift:hint' in r, 'a hint line by the cursor says what to press')
    ed.shot('0_hint')

    # 1. on the ground, as before
    click(ed, pts[0])
    d = drums(ed)
    check(len(d) == 1, f'a click puts one barrel ({len(d)})')
    z0 = d[0]['origin'][2] if d else 0.0

    # the Alt hold makes no undo step: one Ctrl+Z after it still takes the barrel away
    lf, _, _ = hold_lift(ed, pts[1], 50)
    let_go(ed)
    ed.ctrl('z')
    check(len(drums(ed)) == 0, 'Alt and the mouse make no undo step: one Ctrl+Z takes the barrel back')
    ed.ctrl('y')
    check(len(drums(ed)) == 1, 'and Ctrl+Y puts it back')
    # that hold already set a height: tap Alt to start this part from the ground
    ed.inp({'move': pts[1]}, {'wait': 4}, {'key_down': 'Alt'}, {'wait': 1}, {'key_up': 'Alt'}, {'wait': 3}, frames=3)
    check(lift(ed).get('by') == 0, f'a short tap of Alt puts the height back to the ground ({lift(ed).get("by")})')

    # 2. Alt + mouse up: the ghost rises by grid steps over the same ground point
    g0 = wait_ghost(ed)
    lf, g1, rects = hold_lift(ed, pts[1], 70, shot='1_holding')
    by = lf.get('by') or 0
    check(lf.get('holding') and by > 0, f'Alt held and the mouse up: the ghost goes up ({by})')
    check(by % GRID == 0, f'by grid steps of {GRID} ({by})')
    check(g0 and g1 and abs(g1[0] - g0[0]) < 0.5 and abs(g1[1] - g0[1]) < 0.5, f'it stays over the same ground point: {g0} -> {g1}')
    check(g0 and g1 and abs(g1[2] - (g0[2] + by)) < 0.5, f'the ghost is exactly that much higher: {g0} -> {g1}')
    check(lf.get('line') is not None, 'a line runs from the ground up to it')
    check('lift:hint' in rects, 'the height is written by the cursor')
    let_go(ed)
    lf = lift(ed)
    check(not lf.get('holding') and lf.get('by') == by, f'Alt let go: the height stays ({lf})')
    ed.inp({'move': pts[2]}, {'wait': 4}, frames=4)
    g2 = ui(ed).get('ghost')
    check(g2 and abs(g2[0] - g1[0]) > 8 and abs(g2[2] - (z0 + by)) < 0.5, f'the ghost follows the cursor again at that height: {g2}')
    r = ui(ed).get('rects') or {}
    check('lift:chip' in r and 'lift:reset' in r, 'the chip with «На землю» shows while a height is set')
    ed.shot('2_follows')
    click(ed, pts[2])
    d = drums(ed)
    check(len(d) == 2 and abs(d[-1]['origin'][2] - (z0 + by)) < 0.01, f'a click puts it exactly {by} over the ground: {d[-1]["origin"] if d else None} (ground {z0})')
    ed.ctrl('z')
    check(len(drums(ed)) == 1, 'putting it down is one undo step')
    ed.ctrl('y')

    # 3. Ctrl frees the step
    lf, _, _ = hold_lift(ed, pts[3], 9, ctrl=True)
    by2 = lf.get('by') or 0
    check(by2 % GRID != 0, f'Ctrl held: the height goes without the step ({by} -> {by2})')
    let_go(ed, ctrl=True)
    click(ed, pts[3])
    d = drums(ed)
    check(abs(d[-1]['origin'][2] - (z0 + by2)) < 0.01, f'and the barrel stands at {by2}: {d[-1]["origin"]}')

    # 4. the next one keeps it, and the chip says so
    click(ed, pts[4])
    d = drums(ed)
    check(len(d) == 4 and abs(d[-1]['origin'][2] - (z0 + by2)) < 0.01, f'the next barrel keeps the height: {d[-1]["origin"]}')
    r = ui(ed).get('rects') or {}
    check('lift:chip' in r, 'the chip still shows it')
    ed.shot('3_chip')

    # 5. «На землю» on the chip
    ed.click('lift:reset', frames=6)
    check(lift(ed).get('by') == 0, '«На землю» on the chip resets the height')
    check('lift:chip' not in (ui(ed).get('rects') or {}), 'and the chip goes')
    click(ed, pts[5])
    d = drums(ed)
    check(abs(d[-1]['origin'][2] - z0) < 0.01, f'the next barrel is on the ground: {d[-1]["origin"]}')

    # 6. a light
    ed.key('Escape', frames=4)
    ed.call(cmd='tool', name='light')
    ed.settle(4)
    n0 = len(lights(ed))
    # spots away from the barrels: a light clicked on a barrel's side goes on that side
    free = [[cx - 40, cy + 150], [cx + 120, cy + 150]]
    click(ed, free[0])
    ls = lights(ed)
    check(len(ls) == n0 + 1, 'a click puts a light')
    lz0 = ls[-1]['origin'][2]
    lf, _, _ = hold_lift(ed, free[1], 60, shot='4_light')
    lby = lf.get('by') or 0
    let_go(ed)
    check(lby > 0 and lby % GRID == 0, f'Alt + mouse lifts the light by steps ({lby})')
    click(ed, free[1])
    ls = lights(ed)
    check(abs(ls[-1]['origin'][2] - (lz0 + lby)) < 0.01, f'the light stands {lby} higher than the first: {ls[-1]["origin"]} vs {lz0}')
    light_z = ls[-1]['origin'][2]

    # 7. a block
    ed.key('Escape', frames=4)
    ed.call(cmd='tool', name='block')
    ed.settle(8)
    before = set(solids_min_z(vmf))
    a, b = pts[1], [pts[1][0] + 120, pts[1][1] - 40]
    lf, _, _ = hold_lift(ed, a, 60)
    bby = lf.get('by') or 0
    let_go(ed)
    check(bby > 0 and bby % GRID == 0, f'Alt + mouse in «Блок» sets a height by steps ({bby})')
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': 10}}, {'wait': 4}, frames=3)
    box = (ui(ed).get('block') or {}).get('box')
    ed.shot('5_block')
    ed.inp({'release': 'left'}, {'wait': 3}, frames=8)
    check(box and abs(box[0][2] - bby) < 0.01, f'the block being drawn has its bottom at {bby}: {box}')

    # 8. saved, closed, opened again
    ed.ctrl('s', frames=10)
    wait_saved(ed)
    after = solids_min_z(vmf)
    new = [z for i, z in after.items() if i not in before]
    check(len(new) == 1 and abs(new[0] - bby) < 0.01, f'the saved block stands {bby} over the floor: {new}')
    keep = [(e['id'], e['origin'][2]) for e in drums(ed)]
finally:
    ed.stop()

ed = Ed(tag + 'b', args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    again = [(e['id'], e['origin'][2]) for e in drums(ed)]
    check(sorted(z for _, z in again) == sorted(z for _, z in keep), f'opened again: the barrels keep their heights {sorted(z for _, z in again)}')
    lz = [e['origin'][2] for e in lights(ed)]
    check(any(abs(z - light_z) < 0.01 for z in lz), f'and the lifted light its height ({lz} vs {light_z})')
    ed.settle(6)
    ed.shot('6_reopened')

    # 9. heights belong to their map: another map opened starts on the ground
    ed.call(cmd='view', grid=GRID, snap=True)
    ed.call(cmd='camera', pos=[256, 20, 300], ang=[42, 90])
    # «Блок»: it needs no model, so the fresh map's catalogue does not matter
    ed.call(cmd='tool', name='block')
    ed.settle(8)
    lf, _, _ = hold_lift(ed, pts[1], 60)
    let_go(ed)
    check((lf.get('by') or 0) > 0 and 'lift:chip' in (ui(ed).get('rects') or {}), f'a height is set before the other map opens ({lf.get("by")})')
    other = make_map('rhlift2', roof=False)
    ed.call(cmd='open', path=other, force=True)
    t0 = time.time()
    while time.time() - t0 < 60 and not str(ed.call(cmd='status').get('map', '')).replace('\\', '/').endswith('rhlift2.vmf'):
        time.sleep(0.5)
    ed.wait_loaded()
    ed.call(cmd='view', grid=GRID, snap=True)
    ed.call(cmd='camera', pos=[256, 20, 300], ang=[42, 90])
    ed.call(cmd='tool', name='block')
    ed.settle(8)
    lf = lift(ed)
    check(lf.get('by') == 0 and not any(lf.get('all', {}).values()), f'on the other map every height is back to the ground ({lf})')
    check('lift:chip' not in (ui(ed).get('rects') or {}), 'and the height chip is gone')
    a, b = pts[1], [pts[1][0] + 120, pts[1][1] - 40]
    ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': 10}}, {'wait': 4}, frames=3)
    box = (ui(ed).get('block') or {}).get('box')
    ed.shot('7_other_map')
    ed.inp({'key': 'Escape'}, {'release': 'left'}, {'wait': 3}, frames=6)
    check(box and abs(box[0][2]) < 0.01, f'a block drawn there sits on the floor: {box}')
finally:
    ed.stop()
finish()
