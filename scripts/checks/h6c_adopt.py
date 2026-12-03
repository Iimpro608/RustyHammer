"""A plain block in «Править», on the sandbox test map with two plain boxes added: a click on a block that is no
part of «Строить» does not make it one. It picks the block as «Выбор» does (the block is selected, its card has
the ordinary size fields), the map and the undo list stay as they were. That holds for a thin box, a thick one
and the ground alike; a height typed on the card then changes the block itself, still the same plain world
block, in one undo step.
usage: h6c_adopt.py [scale]"""
import os, re, sys, time
from hlib import *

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


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def click(p, frames=8):
    ed.inp({'move': p}, {'wait': 2}, {'click': 'left'}, frames=frames)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def text_of(i):
    ok, r = ed.try_call(cmd='brush', op='text', brush=i)
    return r.get('text') if ok else None


def to_edit():
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Править')


def picked(name, sid, at, cpos, cang):
    """Clicks block `sid` in «Править»: it is selected as by «Выбор», nothing written."""
    to_edit()
    cam(cpos, cang)
    before = {k: text_of(k) for k in (90001, 90101)}
    u0 = ed.call(cmd='status')['undo']
    click(px(at)[0])
    ed.settle(6)
    sel = ed.call(cmd='brush', op='info')
    i = info()
    print(f'   {name}: selected {sel["ids"]}, build sel {i["sel"]}')
    ok_sel = sel['ids'] == [sid] if sid else len(sel['ids']) == 1
    check(ok_sel and i['sel'] is None, f'{name}: a click picks the block itself: {sel["ids"]}')
    check(ed.rect('brush:width') is not None and ed.rect('brush:height') is not None, f'{name}: its card has the ordinary size fields')
    check(ed.call(cmd='status')['undo'] == u0 and {k: text_of(k) for k in (90001, 90101)} == before and not [p for p in i['parts'] if p['kind'] == 'wall'],
          f'{name}: nothing written, no wall made, no undo step')
    ed.shot(f'{name}_picked')
    return sel['ids']


try:
    ed.wait_loaded()
    time.sleep(2)
    picked('thin', 90001, (0, 0, 60), [0, -500, 200], [15, 90])
    picked('thick', 90101, (500, 400, 120), [500, -100, 300], [25, 90])
    picked('ground', None, (1000, 1200, 0), [1000, 700, 300], [30, 90])

    # a height typed on the card changes the block itself, in one step; it stays a plain world block
    picked('thin again', 90001, (0, 0, 60), [0, -500, 200], [15, 90])
    u0 = ed.call(cmd='status')['undo']
    r = ed.rect('brush:height')
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '3'}, {'key': 'Enter'}, frames=10)
    ed.settle(8)
    ids = ed.call(cmd='brush', op='info')['ids']
    t = text_of(ids[0]) if ids else None
    zs = [float(x) for x in re.findall(r'\(\S+ \S+ (\S+)\)', t or '')]
    print(f'   after the height field: ids {ids}, z {min(zs) if zs else None}..{max(zs) if zs else None}, undo {u0}→{ed.call(cmd="status")["undo"]}')
    ed.shot('resized')
    check(bool(zs) and ed.call(cmd='status')['undo'] == u0 + 1 and abs((max(zs) - min(zs)) - 3 / 0.01905) < 2, 'a height of 3 m typed on the card makes the block 3 m high in one step')
    out = f'{W}/maps/{tag}_saved.vmf'
    if os.path.exists(out):
        os.remove(out)
    ed.call(cmd='save', path=out)
    time.sleep(1)
    txt = open(out, encoding='utf-8').read()
    world = txt[:txt.find('\nentity')]
    check('rh_part' not in txt and '"material" "' + OUT + '"' in world, 'saved: still a plain world block, no recipe')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
