"""Top-down map on a cold cache, driven by real input: open via the button, time the picture, save, restart, open again."""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

mmdir = W + '/lad/wfedit/minimap'
shutil.rmtree(W + '/lad/RustyHammer/minimap', ignore_errors=True)
shutil.rmtree(mmdir, ignore_errors=True)


def open_map(e, name):
    u = e.ui()
    keys = [k for k in u['rects'] if 'Карта сверху' in k or 'minimap' in k.lower() or k.endswith('Minimap')]
    print('rects for map:', keys)
    t0 = time.time()
    if keys:
        e.click(keys[0])
    else:
        e.key('m')
    seen_busy = False
    while time.time() - t0 < 90:
        m = e.call(cmd='status').get('minimap') or e.call(cmd='minimap')
        if m.get('busy') or m.get('queued'):
            seen_busy = True
        if m.get('ready') and not m.get('outdated') and not m.get('busy') and not m.get('queued'):
            break
        if m.get('error'):
            break
        time.sleep(0.1)
    dt = time.time() - t0
    e.settle(10)
    p = e.shot(name)
    return dt, m, p


install_copy()
e = Ed('mm1')
try:
    s = e.wait_loaded()
    e.settle(30)
    m0 = e.call(cmd='minimap')
    check(not m0['ready'], f'cold start: no picture yet ({m0})')
    dt, m, p = open_map(e, 'cold')
    check(m.get('ready') and not m.get('error'), f'cold: picture ready in {dt:.1f} s, render_ms={m.get("render_ms")}, captures={m.get("captures")}, err={m.get("error")} shot {p}')
    check(os.path.isfile(m.get('cache') or ''), f'cache written: {m.get("cache")}')
    # close with M, open again: warm
    e.key('m')
    e.settle(5)
    dt2, m2, p2 = open_map(e, 'warm')
    check(m2.get('ready') and dt2 < 3, f'warm reopen {dt2:.1f} s')
    # a small edit and save, so the file mtime changes
    sel = None
    ents = e.call(cmd='list', limit=5) if True else None
    first = (ents.get('entities') or ents.get('items') or [None])[0] if isinstance(ents, dict) else None
    print('list sample:', str(ents)[:300])
    if first:
        e.call(cmd='move', ids=[first['id']], delta=[0, 0, 8])
    sv = e.call(cmd='save')
    print('save:', str(sv)[:200])
finally:
    e.stop()

time.sleep(1)
e = Ed('mm2')
try:
    e.wait_loaded()
    e.settle(30)
    m0 = e.call(cmd='minimap')
    print('after restart:', m0)
    dt, m, p = open_map(e, 'after_save')
    check(m.get('ready') and not m.get('error'), f'after save+restart: ready in {dt:.1f} s (outdated at start: {m0.get("outdated")}) shot {p}')
finally:
    e.stop()

print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS')
