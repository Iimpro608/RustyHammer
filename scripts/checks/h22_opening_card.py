"""The «Проём» card of «Строить» at 1280×800 and at 1600×900, by real input on the sbhouse test map: the kinds
in a roof and in a ceiling are cells with an icon and a name, as tall as the cells of the kinds in a wall and at
least as wide; each is taken by a click and shows as chosen; no text of the panel is cut or over another.
Frames: sbhouse/shots/h22_<size>_*.png
usage: h22_opening_card.py"""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hlib import *

tag = 'h22'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
WALL = ['build:op:door', 'build:op:window', 'build:op:arch', 'build:op:gate']
ROOF = ['build:op:roof_window', 'build:op:roof_hatch', 'build:op:roof_dormer', 'build:op:ladder_hatch']
ed = None


def texts_ok(where):
    t = ed.ui().get('texts') or {}
    cut = [c['text'] for c in t.get('cut') or []]
    over = [f"{o['a']} / {o['b']}" for o in t.get('overlap') or []]
    check(not cut and not over, f'{where}: no text cut at its box or over another: cut {cut[:4]}, overlap {over[:4]}')


try:
    for size in ('1280x800', '1600x900'):
        ed = Ed(f'{tag}_{size}', {'WF_SCALE': '1.0', 'WF_WINDOW': size}, args=(MAP,))
        ed.wait_loaded()
        time.sleep(2)
        ed.click('group:build') if ed.rect('tool:Стена') is None else None
        ed.click('tool:Стена')
        ed.click('seg:Проём')
        ed.settle(8)
        rects = ed.ui().get('rects') or {}
        wall = [rects.get(m) for m in WALL]
        roof = [rects.get(m) for m in ROOF]
        check(all(wall) and all(roof), f'{size}: the wall kinds and the four roof and ceiling kinds are on the card: {[m for m, r in zip(WALL + ROOF, wall + roof) if not r]}')
        if all(wall) and all(roof):
            hw = wall[0][3] - wall[0][1]
            ww = min(r[2] - r[0] for r in wall)
            sizes = [(round(r[2] - r[0]), round(r[3] - r[1])) for r in roof]
            check(all(abs((r[3] - r[1]) - hw) < 0.6 and r[2] - r[0] >= ww - 0.6 for r in roof), f'{size}: as tall as «Дверь» ({hw:.0f}) and at least as wide ({ww:.0f}): {sizes}')
            check(all(r[0] >= wall[0][0] - 0.6 and r[2] <= max(w[2] for w in wall) + 0.6 for r in roof), f'{size}: in the same column as the wall kinds')
        texts_ok(f'{size} «Проём» card')
        ed.shot('card')
        for k, m in enumerate(ROOF):
            ed.click(m)
            ed.settle(6)
            want = 4 + k
            got = ed.house(op='info')['op_kind']
            check(got == want, f'{size}: a click on {m.split(":")[-1]} takes it: kind {got}')
            texts_ok(f'{size} {m.split(":")[-1]} chosen')
            ed.shot(f'card_{m.split(":")[-1]}')
        ed.stop()
        ed = None
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
if not FAILS:
    os.remove(MAP)
sys.exit(1 if FAILS else 0)
