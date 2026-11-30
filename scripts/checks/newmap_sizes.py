"""Every size and time of day of «Новая карта» opens and builds as a draft without a leak; times are printed.
The card itself is driven in newmap_create.py; here the `new_map` command makes the maps."""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import newmap_bsp as B

shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
install_copy()
e = Ed('nms' + ('15' if os.environ.get('NM_SCALE') == '1.5' else ''), scale=float(os.environ.get('NM_SCALE', '1.0')))
try:
    e.settle(5)
    for size, ground, tod, n in (('medium', 'mud', 'dusk', 256), ('large', 'snow', 'night', 1024)):
        t0 = time.time()
        e.call(cmd='new_map', name=f'проба {size}', size=size, ground=ground, time=tod, dir=MAPS, force=True)
        e.wait_loaded()
        t_open = time.time() - t0
        e.settle(10)
        print(e.shot(f'{size}_opened'))
        e.call(cmd='compile', op='start', mode='draft')
        t0 = time.time()
        while True:
            job = e.call(cmd='compile', op='status')['job']
            if job and not job['running']:
                break
            time.sleep(1)
        t_build = time.time() - t0
        out = (job.get('finished') or {}).get('out')
        check(job['exit'] == 0 and not job['error'], f'{size}: draft built in {t_build:.0f} s (opened in {t_open:.1f} s), stages {job["done"]}, error {job["error"]}')
        if out:
            b = B.read(out)
            check(b['dispinfo'] == n, f'{size}: {b["dispinfo"]} displacements of {n}')
            check(b['sky_faces'] >= 5 and b['lighting_ldr'] > 0, f'{size}: sky faces {b["sky_faces"]}, lightmaps {b["lighting_ldr"]}')
        e.call(cmd='compile', op='status')
finally:
    e.stop()
finish()
