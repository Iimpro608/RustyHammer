"""Rusty Hammer shell: start screen → working copy by click → limits chip, build dialog, light bar and the minimap still work."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed('s4', args=('--start',))
try:
    for _ in range(60):
        if e.rect('start:wf'):
            break
        time.sleep(0.5)
    print(e.shot('start'))
    check(e.rect('start:wf') is not None, 'start screen with the working-copy button')
    e.click('start:wf', frames=10)
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    print(e.shot('opened'))
    st = e.call(cmd='status')
    check(st.get('loaded') and 'rp_widowsfield_a1' in (st.get('file') or ''), f"working copy opened from the start screen: {st.get('file')}")
    for _ in range(30):
        if e.rect('status:limits'):
            break
        e.settle(10)
    check(e.rect('status:limits') is not None, 'limits chip present')
    # «Простой» shows the light bar only while game light is on
    check((e.ui().get('rects') or {}).get('light:mode') is None, 'simple layout, flat light: no light bar until «Свет» is opened')
    e.click('status:limits', frames=8)
    print(e.shot('limits'))
    e.call(cmd='limits', open=False)
    e.click('tool:Собрать', frames=8)
    s = e.call(cmd='compile', op='status')
    check(s['dialog'] and not s['install'], f"build dialog opens, install off: {s['dialog']} {s['install']}")
    print(e.shot('build'))
    e.key('Escape', frames=6)
    e.click('menu:Карта сверху', frames=10)
    t0 = time.time()
    while time.time() - t0 < 30 and not e.call(cmd='minimap')['ready']:
        time.sleep(0.2)
    check(e.call(cmd='minimap')['ready'], f'minimap ready {time.time() - t0:.1f} s after the click')
    e.settle(6)
    print(e.shot('minimap'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
