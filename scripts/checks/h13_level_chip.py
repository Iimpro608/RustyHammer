"""«Строить» in «Простой»: while a working level is on, the corner of the 3D view says «этаж на высоте N м»
with «На землю» next to it; one click there takes the level off. Real input on the sbhouse test map.
usage: h13_level_chip.py [scale] [exe]"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h13_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy(sys.argv[2]) if len(sys.argv) > 2 else install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def info():
    return ed.house(op='info')


def drag(a, b):
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 14}}, {'wait': 2}, {'release': 'left'}, frames=8)


def chip():
    return ed.rect('build:level_chip_ground')


def low():
    ed.call(cmd='camera', pos=[-480, -760, 60], ang=[2, 90])
    ed.settle(10)


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('seg:Простой')
    ed.call(cmd='camera', pos=[-480, -900, 700], ang=[40, 90])
    ed.settle(8)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Комната')
    drag((-640, -256, 0), (-320, -64, 0))
    walls = [p for p in info()['parts'] if p['kind'] == 'wall']
    check(len(walls) == 4, f'room built: {len(walls)} walls')
    ed.settle(4)
    check(info()['level'] is None and chip() is None, f'on the ground: no level note in the view ({chip()})')

    ed.click('build:level_up')
    ed.settle(6)
    lv = info()['level']
    top = walls[0]['top'] if walls else None
    check(lv is not None and lv == top, f'«Этаж выше»: level {lv} = wall top {top}')
    low()
    c = chip()
    v = ed.ui()['view_rect']
    check(c is not None and v[0] <= c[0] and c[2] <= v[2] and v[1] <= c[1] and c[3] <= v[3], f'«На землю» in the 3D view while the level is on: {c} in {v}')
    ed.shot('1_level_on')
    # the note stays while the mouse is over the card
    ed.inp({'move': [(v[2] + 40), (v[1] + v[3]) / 2]}, {'wait': 4}, frames=4)
    check(chip() is not None, 'the note stays with the mouse over the card')

    n = len(info()['parts'])
    ed.click('build:level_chip_ground', frames=8)
    ed.settle(4)
    check(info()['level'] is None and chip() is None, f'one click on «На землю»: level {info()["level"]}, note {chip()}')
    check(n == len(info()['parts']), 'the click built nothing under the note')
    ed.shot('2_level_off')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
