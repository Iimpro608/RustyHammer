"""The opening tool goes by what is seen, on the sandbox test map: with the near wall of a room hidden, a
click cuts the wall behind it; a click on a built wall covered by an ordinary brush cuts nothing.
usage: h_vis.py"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

MAP = f'{W}/maps/h_vis.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed('hvis', args=(MAP,))


def walls():
    return [p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall']


def wall_at(y):
    return next((p for p in walls() if p['a'][1] == p['b'][1] == y), None)


def ops():
    return {w['a'][1]: len(w['ops']) for w in walls() if w['a'][1] == w['b'][1]}


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 4}, {'click': 'left'}, frames=frames)


def window_tool():
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Проём')
    ed.click('build:op:window')


try:
    ed.wait_loaded()
    time.sleep(1)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.house(op='room', a=[-256, -256], b=[128, 64], ceiling=False)
    ed.call(cmd='camera', pos=[-64, -700, 70], ang=[0, 90])
    ed.settle(8)

    # 1. the south wall hidden: the click goes through to the north wall
    ed.call(cmd='brush', op='hide', ids=wall_at(-256)['solids'])
    window_tool()
    before = ops()
    click(px((-64, 58, 60))[0])
    after = ops()
    check(after.get(-256) == before.get(-256) and after.get(64) == before.get(64) + 1, f'the wall behind a hidden one is cut: {before} -> {after}')
    ed.shot('1_hidden')
    ed.inp({'key': 'Escape'}, frames=4)
    ed.call(cmd='brush', op='show_all')

    # 2. plain brushes in front of the south wall: a copy of it with a door, one of its brushes nudged,
    # so no longer a part
    ed.call(cmd='brush', op='select', ids=wall_at(-256)['solids'])
    ed.call(cmd='brush', op='duplicate', delta=[0, -128, 0])
    copy = wall_at(-384)
    if copy:
        ed.house(op='opening', ent=copy['ent'], u=40, kind='door')
        ed.call(cmd='brush', op='select', ids=wall_at(-384)['solids'][:1])
        ed.call(cmd='brush', op='move', delta=[0, 0, 1])
    check(len(walls()) == 4, f'the cover is plain brushes, the room keeps 4 walls: {len(walls())}')
    ed.call(cmd='brush', op='select', ids=[])
    window_tool()
    before = ops()
    click(px((-64, -262, 60))[0])
    check(ops() == before, f'a covered wall is not cut: {before} -> {ops()}')
    ed.shot('2_covered')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
