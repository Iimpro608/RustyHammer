"""«Считать стеной» on the sandbox test map: two plain boxes are added to the map copy. In «Править» a click
on the thin one offers it as a wall and the button turns it into one (length along its long side, its
long faces as outer and inner, the ground as base); undo brings the box back. The thick one is refused
with the reason, and a click on the ground picks nothing.
usage: h6c_adopt.py [scale]"""
import re, shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h6c_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'

OUT, INN, TOP, END = 'BRICK/BRICKWALL001', 'PLASTER/PLASTERWALL001', 'WOOD/WOODFLOOR001', 'CONCRETE/CONCRETEWALL001'


def box(sid, x0, y0, z0, x1, y1, z1, mats):
    """A Hammer box: faces top, bottom, -x, +x, +y, -y, points as Hammer writes them."""
    f = [(f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mats['top']),
         (f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', mats['top']),
         (f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', mats['end']),
         (f'({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})', mats['end']),
         (f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', mats['py']),
         (f'({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})', mats['my'])]
    t = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    for i, (pl, m) in enumerate(f):
        t += (f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid + 1 + i}"\n\t\t\t"plane" "{pl}"\n\t\t\t"material" "{m}"\n'
              '\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 0 -1 0] 0.25"\n\t\t\t"rotation" "0"\n'
              '\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}\n')
    return t + '\t}\n'


src = open(TESTMAP, encoding='utf-8', newline='').read()
nl = '\r\n' if '\r\n' in src else '\n'
src = src.replace('\r\n', '\n')
thin = box(90001, -128, 0, -16, 128, 12, 120, {'top': TOP, 'end': END, 'py': INN, 'my': OUT})
thick = box(90101, 400, 400, 0, 600, 560, 240, {'top': TOP, 'end': END, 'py': END, 'my': END})
i = src.index('"skyname"')
i = src.index('\n', i) + 1
src = src[:i] + thin + thick + src[i:]
open(MAP, 'w', encoding='utf-8', newline='').write(src.replace('\n', nl))
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def walls():
    return [p for p in info()['parts'] if p['kind'] == 'wall']


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 2}, {'click': 'left'}, frames=frames)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None; ed.click('tool:Стена')
    ed.click('seg:Править')
    cam([0, -500, 200], [15, 90])

    # 1. the thin box is offered as a wall
    spot = px((0, 0, 60))[0]
    click(spot)
    pl = info()['plain']
    check(pl is not None and pl['solid'] == 90001 and pl['refused'] is None, f'the thin box is picked and can be a wall: {pl}')
    ed.shot('1_plain')
    ed.click('build:adopt', frames=10)
    ed.settle(6)
    w = walls()
    check(len(w) == 1, f'it became one wall: {len(w)}')
    if w:
        w = w[0]
        xs = sorted([w['a'][0], w['b'][0]])
        check(xs == [-128, 128] and w['a'][1] == 6 and w['b'][1] == 6, f'a–b along its long side, through the middle: {w["a"]} {w["b"]}')
        check(w['t'] == 12 and w['top'] == 120 and w['bottom'] == -16 and w['base'] == 0, f'thick 12, top 120, foot -16, base on the ground: t {w["t"]} {w["bottom"]}/{w["base"]}/{w["top"]}')
        out_y = -1 if w['b'][0] > w['a'][0] else 1
        want = [OUT, INN] if out_y < 0 else [INN, OUT]
        check(w['mats'][:2] == want and w['mats'][2] == TOP, f'faces kept: {w["mats"]}')
        check(info()['sel'] is not None and info()['sel']['ent'] == w['ent'], 'the new wall is picked for editing')
    ed.shot('2_wall')
    ctrl('z')
    check(not walls(), f'undo takes the wall back: {len(walls())}')
    click(spot)
    pl = info()['plain']
    check(pl is not None and pl['solid'] == 90001, f'and the box is there again: {pl}')

    # 2. the thick box is refused, with the reason on the card
    cam([500, -100, 300], [25, 90])
    click(px((500, 400, 120))[0])
    pl = info()['plain']
    check(pl is not None and pl['solid'] == 90101 and pl['refused'], f'the thick box is refused: {pl}')
    ed.shot('3_refused')

    # 3. the ground is not a candidate
    cam([1500, 1500, 300], [20, 90])
    click(px((1500, 2300, 0))[0])
    check(info()['plain'] is None and info()['sel'] is None, f'a click on the ground picks nothing: {info()["plain"]}')

    # 4. adopted and saved: the box is gone from the world, the wall is in the file
    cam([0, -500, 200], [15, 90])
    click(spot)
    ed.click('build:adopt', frames=10)
    ed.settle(6)
    stands(ed, check, 'before saving')
    ctrl('s')
    time.sleep(1)
    txt = open(MAP, encoding='utf-8').read()
    check(not re.search(r'"id" "90001"', txt) and 'rh_part' in txt and 'wall1' in txt, 'saved: the box gone, the wall recipe there')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
