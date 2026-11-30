"""Review #21, thumbnails: cached pictures are read off the main thread, and a cached file that will not decode
is drawn again instead of staying an empty tile. The catalogue grid fills by real scrolling."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *


def thumbs(e, models):
    return {t['model']: t for t in e.call(cmd='thumbs', models=models)['thumbs']}


e = Ed('cx21t')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    ents = e.call(cmd='list', expr='class=prop_static', limit=400)['entities']
    models = []
    for x in ents:
        m = x.get('model', '').lower()
        if m and m not in models:
            models.append(m)
        if len(models) == 3:
            break
    first = thumbs(e, models)
    check(all(t['state'] == 'ready' for t in first.values()), f'thumbnails of three models: {[t["state"] for t in first.values()]}')
finally:
    e.stop()

bad = first[models[0]]['file']
with open(bad, 'wb') as f:
    f.write(b'\x89PNG\r\n\x1a\n' + os.urandom(3000))

e = Ed('cx21t_2')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    again = thumbs(e, models)
    print({m[-30:]: t['state'] for m, t in again.items()})
    check(again[models[0]]['state'] == 'ready', f'a cached file that does not decode is drawn again: {again[models[0]]["state"]}')
    head = open(bad, 'rb').read(8) if os.path.exists(bad) else b''
    check(head == b'\x89PNG\r\n\x1a\n' and os.path.getsize(bad) > 800 and os.path.getsize(bad) != 3008, f'and the file on disk is a fresh picture: {os.path.getsize(bad) if os.path.exists(bad) else None}')
    check(all(again[m]['state'] == 'ready' for m in models[1:]), 'the good cached ones load as before')

    # the grid by hand: the catalogue tab, a few wheel turns down the list
    v = e.ui()['view_rect']
    at = [v[2] + 180, v[1] + 0.65 * (v[3] - v[1])]
    t0 = time.time()
    for _ in range(6):
        e.inp({'move': at}, {'wheel': -6}, frames=6)
    pend = None
    while time.time() - t0 < 120:
        pend = (e.call(cmd='status').get('catalog') or {}).get('thumbs_pending')
        if pend == 0:
            break
        time.sleep(0.5)
    check(pend == 0, f'the grid settles with nothing pending: {pend}')
    print(e.shot('grid'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
