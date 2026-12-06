"""«Проверка карты» after a build: water the game will not treat as water (wholly under the map's floor, outside the
sealed map) gets the row «В этой воде предметы не будут плавать», and a click on the row selects that water. Water
standing in the room gets no row. Built with the game's own compilers.

    python -I scripts/checks/assets_drywater.py   (WF_EXE, RH_ASSETS_SB, WF_SCALE, RH_LAYOUT=full)"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa

scale = float(os.environ.get('WF_SCALE') or 1.0)
tag = f'dry{int(scale * 100)}'
install_copy()
for d in ('/packs', '/out', '/autosave'):
    shutil.rmtree(W + d, ignore_errors=True)
WATER = 'nature/water_coast01'


def water_box(x0, y0, z0, x1, y1, z1, sid):
    """As the editor writes water: the top the water material, the other five sides nodraw."""
    t = box(x0, y0, z0, x1, y1, z1, 'TOOLS/TOOLSNODRAW', sid)
    k = t.index('"material" "TOOLS/TOOLSNODRAW"')
    return t[:k] + f'"material" "{WATER}"' + t[k + len('"material" "TOOLS/TOOLSNODRAW"'):]


vmf = make_map(name='rhdry')
t = open(vmf, encoding='utf-8').read()
# in the room on its floor, and a pool wholly under the room's floor, outside the sealed map
t = t.replace('}\nentity', water_box(64, 64, 0, 192, 192, 32, 40) + water_box(256, 256, -200, 448, 448, -40, 41) + '}\nentity', 1)
open(vmf, 'w', encoding='utf-8', newline='\r\n').write(t)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def rows(ed):
    return {r['key']: r for r in ed.call(cmd='ready', op='scan').get('rows') or []}


ed = Ed(tag, args=[vmf], scale=scale, extra_env={'WF_TOOLSPP': 'none'})
try:
    ed.wait_loaded()
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}», scale {scale}')
    check('dry_water' not in rows(ed), 'before a build the check says nothing about the water')
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('finished') or s.get('error'):
            break
        time.sleep(1)
    check(s.get('exit') == 0, f'draft build with the game\'s compilers: exit {s.get("exit")} {s.get("error")}')
    ed.key('Escape', frames=4)
    r = wait(lambda: rows(ed).get('dry_water'), 'the row', 20)
    check(r['text'] == 'В этой воде предметы не будут плавать' and r['button'], f'the map check has the row: {r["text"]} — {r["why"][:80]}…')
    dry = r['go'][0]['ids']
    check(dry == [41], f'it is about the pool under the floor only: {dry}')
    ed.call(cmd='ready', op='open')
    ed.settle(8)
    box_ = wait(lambda: ed.rect('ready:row:dry_water'), 'the row in the window', 10)
    ed.shot('1_ready')
    ed.click('ready:row:dry_water', frames=10)
    sel = wait(lambda: ed.call(cmd='water', op='info').get('ids'), 'selected', 10)
    check(sel == [41], f'a click on the row selects that water: {sel}')
    ed.settle(8)
    ed.shot('2_selected')
finally:
    ed.stop()
finish()
