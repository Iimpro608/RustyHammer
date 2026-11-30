"""A physics model (prop_data without allowstatic: oil drum) put down from the build strip goes in as prop_physics,
a wall piece as prop_static; asking for prop_static on the drum is refused; the draft build finishes and its static
prop lump holds the wall only (vbsp would delete a static drum and fail the build). Usage: assets_phys.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'phys_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map('rhphys', '', roof=True)
DRUM = 'models/props_c17/oildrum001.mdl'
SET = 'Бочки'


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if pred():
            return True
        time.sleep(0.2)
    check(False, f'timed out: {what}')
    return False

ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    only_kit(ed, SET, [DRUM, WALLM])
    ed.call(cmd='camera', pos=[256, 256, 120], ang=[89.9, 90])
    ed.settle(6)
    ed.key('Escape', frames=3)
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('quick:bar', frames=6)
    b = ed.wait_rect('kit:bar')
    cx, cy = (b[0] + b[2]) / 2, b[1] - 160
    ed.settle(6)
    check(ed.rect('kit:bar:1:phys') is not None and ed.rect('kit:bar:2:static') is not None, 'the strip marks the drum «физ.», the wall as static')
    # the strip sits centred at the bottom of the view; aim above it, inside the room

    ed.key('1', frames=6)
    # the ghost needs a frame on the ground before the click puts it down
    ed.inp({'move': [cx - 120, cy]}, frames=6)
    ed.inp({'click': 'left'}, frames=8)
    ed.key('2', frames=6)
    ed.inp({'move': [cx + 120, cy]}, frames=6)
    ed.inp({'click': 'left'}, frames=8)
    ed.key('Escape', frames=4)
    drums = ed.call(cmd='list', model=DRUM)['entities']
    walls = ed.call(cmd='list', model=WALLM)['entities']
    check(len(drums) == 1 and drums[0]['class'] == 'prop_physics', f'the drum goes in as prop_physics: {[d["class"] for d in drums]}')
    check(len(walls) == 1 and walls[0]['class'] == 'prop_static', f'the wall stays prop_static: {[w["class"] for w in walls]}')
    if drums:
        ok, why = ed.try_call(cmd='set', ids=[drums[0]['id']], **{'class': 'prop_static'})
        check(not ok and 'prop_physics' in str(why), f'prop_static on the drum is refused: {why}')
    ed.settle(6)
    ed.shot('1_placed')

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'build finished: exit {s.get("exit")} {s.get("error")}')
    bsp = W + '/out/rhphys/rhphys.bsp'
    if os.path.isfile(bsp):
        sp = bsp_static_props(bsp)
        check(sp == [WALLM], f'static props: the wall only: {sp}')
    else:
        check(False, 'no BSP')
finally:
    ed.stop()
finish()
