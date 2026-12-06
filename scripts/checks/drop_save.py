"""Ctrl+S pressed while a dropped drum is still falling: the editor says it will save once things lie still, and
then does — the map on disk has the drum on the floor and nothing is left unsaved. Usage: drop_save.py [scale]"""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'dropsave_{str(scale).replace(".", "")}'
install_copy()
# high up in a room without a roof, so the fall lasts long enough for a key press
drum = 'entity\n{\n\t"id" "200"\n\t"classname" "prop_physics"\n\t"model" "models/props_c17/oildrum001.mdl"\n\t"angles" "10 0 20"\n\t"origin" "256 256 1500"\n}\n'
vmf = make_map('rhdropsave', drum, roof=False)


def drum_z():
    text = open(vmf, encoding='utf-8', errors='replace').read()
    m = re.search(r'"id" "200"[^}]*?"origin" "([-\d.e]+) ([-\d.e]+) ([-\d.e]+)"', text)
    return float(m.group(3)) if m else None


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.settle(30)
    check(not ed.unsaved(), 'the map opens with nothing unsaved')
    ed.call(cmd='drop', op='start', ids=[200])
    ed.ctrl('s', frames=4)
    falling = ed.call(cmd='drop', op='status').get('active')
    said = ed.call(cmd='status')
    print('while falling:', json.dumps({k: said.get(k) for k in ('unsaved', 'last_ui', 'message')}, ensure_ascii=False), flush=True)
    ed.shot('1_pressed')
    check(falling, 'Ctrl+S came while the drum was still falling')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='drop', op='status').get('active'):
        time.sleep(0.2)
    wait(lambda: not ed.unsaved(), 'the map saved after the fall', timeout=30)
    ed.shot('2_after')
    check(not ed.unsaved(), 'nothing is left unsaved after the drum lies still')
    z = drum_z()
    check(z is not None and z < 100, f'the saved map has the drum on the floor: z {z}')
finally:
    ed.stop()
finish()
if not FAILS:
    shutil.rmtree(f'{MAPS}/rhdropsave', ignore_errors=True)
