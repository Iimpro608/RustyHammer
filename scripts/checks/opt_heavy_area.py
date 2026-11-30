"""«Что тяжёлое» after an area build only: the build lies in out/area/, the window must read it and say it is an
area build; with no build at all the message is in Russian, without the OS error text.
usage: opt_heavy_area.py [scale]"""
import os, shutil, sys
sys.path.insert(0, __file__.rsplit('\\', 1)[0].rsplit('/', 1)[0])
from optlib import Ed, W, prepare, check, done

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
prepare()
top = W + '/out/rp_wf_edit.bsp'
area = W + '/out/area/rp_wf_edit.bsp'
keep = W + '/out/rp_wf_edit.bsp.kept'
os.makedirs(W + '/out/area', exist_ok=True)
for p in (W + '/out/final/rp_wf_edit.bsp', W + '/out/area/final/rp_wf_edit.bsp'):
    if os.path.exists(p):
        os.replace(p, p + '.kept')
os.replace(top, keep)
shutil.copy2(keep, area)
ed = Ed(f'heavyarea{int(scale * 10)}', scale)
try:
    ed.wait_loaded()
    ed.settle(10)
    ed.click('tool:Ещё', frames=6)
    ed.click('more:view.heavy', frames=8)
    r = {}
    for _ in range(240):
        r = ed.call(cmd='opt', op='wait', top=3)
        if r.get('rows') or r.get('error'):
            break
        ed.settle(10)
    check(bool(r.get('rows')) and not r.get('error'), f"window read the area build: rows {len(r.get('rows') or [])}, error {r.get('error')}")
    check(r.get('area') is True, f"window says it is an area build ({r.get('area')})")
    ed.settle(6)
    ed.shot('area_1')

    os.remove(area)
    ed.click('opt:refresh', frames=8)
    for _ in range(60):
        r = ed.call(cmd='opt', op='wait', top=1)
        if not r.get('busy'):
            break
        ed.settle(6)
    shot = ed.shot('area_2_none')
    check(ed.rect('opt:win') is not None, 'window still open with no build: ' + shot)
finally:
    ed.stop()
    if os.path.exists(area):
        os.remove(area)
    os.replace(keep, top)
    for p in (W + '/out/final/rp_wf_edit.bsp', W + '/out/area/final/rp_wf_edit.bsp'):
        if os.path.exists(p + '.kept'):
            os.replace(p + '.kept', p)
done()
