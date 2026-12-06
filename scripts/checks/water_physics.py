"""Water made by the editor, built by the game's own compilers (no tools++), read back from the BSP: the game's water
material first, then «Свой вид воды». Prints bsp_water.py's report for each build."""
import json, os, re, shutil, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa

HERE = os.path.dirname(os.path.abspath(__file__))
install_copy()
for d in ('/packs', '/out', '/autosave'):
    shutil.rmtree(W + d, ignore_errors=True)
vmf = make_map(name='rhwater')
OUT = os.environ.get('WB_OUT', W + '/water_bsp')
os.makedirs(OUT, exist_ok=True)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def scrolled_click(ed, name):
    v = ed.view()
    over = [v[2] + 150, (v[1] + v[3]) / 2]
    for _ in range(40):
        r = ed.rect(name)
        if r and r[1] > 60 and r[3] < v[3] - 10:
            break
        ed.inp({'move': over}, {'wheel': -1 if (r is None or r[3] >= v[3] - 10) else 1}, frames=4)
    ed.click(name, frames=6)


def build(ed, label):
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    shutil.copy(vmf, f'{OUT}/{label}.vmf')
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
    check(s.get('exit') == 0, f'{label}: build with the game\'s compilers: exit {s.get("exit")} {s.get("error")}')
    bsp = W + '/out/rhwater/rhwater.bsp'
    shutil.copy(bsp, f'{OUT}/{label}.bsp')
    for f in os.listdir(W + '/out/rhwater'):
        if f.endswith('.log'):
            shutil.copy(f'{W}/out/rhwater/{f}', f'{OUT}/{label}_{f}')
    r = subprocess.run([sys.executable, '-I', '-X', 'utf8', HERE + '/bsp_water.py', f'{OUT}/{label}.bsp'], capture_output=True, text=True, encoding='utf-8')
    print(f'== {label}\n{r.stdout}{r.stderr}')
    return json.loads(r.stdout)


ed = Ed('wbuild', args=[vmf], extra_env={'WF_TOOLSPP': os.environ.get('WB_TOOLSPP', 'none'), 'WF_PICK_DRY': '1'})
try:
    ed.wait_loaded()
    made = ed.call(cmd='water', op='create', rect=[96, 96, 416, 416], level=40, depth=64)
    check(made.get('created'), f'«Создать воду»: {made.get("material")} {made.get("water")}')
    sid = made['created']
    text = open(vmf, encoding='utf-8').read()
    r1 = build(ed, 'game_water')
    # «Свой вид воды» on the same water, through its card
    ed.call(cmd='water', op='select', brush=sid)
    ed.settle(6)
    scrolled_click(ed, 'water:own')
    ed.settle(4)
    scrolled_click(ed, 'water:own:colour:1')
    scrolled_click(ed, 'water:own:apply')
    own = wait(lambda: (lambda l: l if l.get('own') else None)(ed.call(cmd='water', op='info').get('look') or {}), 'own water applied', 30)
    print('own look:', own)
    p = next(x for x in ed.assets(op='packs')['packs'] if x['name'] == 'Мои текстуры')
    vmt_path = f'{p["dir"]}/materials/{own["material"]}.vmt'
    print('own vmt:', vmt_path, '\n' + open(vmt_path, encoding='utf-8', errors='replace').read())
    r2 = build(ed, 'own_water')
finally:
    ed.stop()

for label, r in (('game water', r1), ('own water', r2)):
    wb = r['water_brushes']
    check(any(int(b['contents'], 16) & 0x20 for b in wb), f'{label}: a brush of CONTENTS_WATER: {wb[:2]}')
    check(any(int(k, 16) & 0x20 for k in r['leaves']), f'{label}: leaves of water: {r["leaves"]}')
    check(any(f.get('surfaceprop') for f in r['fluids']), f'{label}: a fluid in the physics lump (what makes things float): {r["fluids"]}')
finish()
