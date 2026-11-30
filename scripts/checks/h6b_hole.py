"""Holes in floors and ceilings on the sandbox test map: a stair up a storey inside a room cuts its
stairwell through the ceiling (one undo step with the stair); «Проём» over the ceiling cuts a hatch by a
click and fills it in again with Delete; the holes survive saving and reopening.
usage: h6b_hole.py [scale]   (leaves maps/h6b_<scale>.vmf for h_vbsp.py)"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h6b_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def parts(kind=None):
    return [p for p in info()['parts'] if kind is None or p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def holes(kind):
    s = parts(kind)
    return s[0].get('holes', []) if s else None


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=[-256, -256], b=[256, 128])
    c0 = parts('ceiling')[0]

    # 1. a stair up the storey along the south wall goes through the ceiling
    ed.house(op='stair', a=[-200, -200], b=[40, -200])
    st = parts('stair')[0]
    h = holes('ceiling')
    check(st['z'][2] > c0['z'][0], f'the stair rises past the ceiling\'s underside: top {st["z"][2]}, ceiling {c0["z"]}')
    check(h is not None and len(h) == 1, f'the ceiling got one stairwell: {h}')
    if h:
        xs = sorted({p[0] for p in h[0]})
        ys = sorted({p[1] for p in h[0]})
        check(xs[1] == 40 and xs[0] > -200 and ys == [-226, -174], f'over the stair\'s upper run, 2 wider each side: x {xs} y {ys}')
    check(parts('ceiling')[0]['brushes'] > 1, f'the ceiling is now {parts("ceiling")[0]["brushes"]} brushes')
    cam([-300, -1000, 700], [40, 80])
    ed.shot('1_stairwell')
    ctrl('z')
    check(not parts('stair') and holes('ceiling') == [], f'one undo takes the stair and the stairwell: {len(parts("stair"))} {holes("ceiling")}')
    ctrl('y')
    check(len(holes('ceiling') or []) == 1, 'redo brings both back')

    # 2. a hatch through the ceiling by a click from above, filled in again by Delete
    ed.click('seg:Проём')
    cam([100, -600, 700], [55, 90])
    spot = px((150, 0, c0['z'][1]))[0]
    ed.inp({'move': spot}, {'wait': 4}, frames=6)
    i = info()
    check('люк' in (i['readout'] or ''), f'over the ceiling the card offers a hatch: {i["readout"]} / {i["hint"]}')
    ed.shot('2_hatch_ghost')
    ed.inp({'click': 'left'}, frames=10)
    h = holes('ceiling')
    check(len(h or []) == 2, f'the click cut a hatch: {len(h or [])} holes')
    ed.inp({'move': spot}, {'wait': 4}, frames=6)
    check('заделать' in info()['hint'], f'over the hatch: {info()["hint"]}')
    ed.shot('3_hatch')
    ed.key('Delete', frames=10)
    check(len(holes('ceiling') or []) == 1, f'Delete filled it in: {len(holes("ceiling") or [])} holes')

    # 3. save and reopen
    before = holes('ceiling')
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    ed.stop()
    ed = Ed(tag + 'b', {'WF_SCALE': scale}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(1)
    check(holes('ceiling') == before, f'the stairwell is still there after reopening: {holes("ceiling")}')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
