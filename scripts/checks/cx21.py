"""Review #21: the catalogue's «уже на карте» follows the map: a model placed shows as on the map, and deleting
its last copy with the Delete key takes the flag off again. Delete goes through real input."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx21')


def item(model):
    r = e.call(cmd='catalog', query=model.rsplit('/', 1)[-1].replace('.mdl', ''), limit=200)
    return next((i for i in r['items'] if i['model'] == model), None)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    for _ in range(120):
        try:
            e.call(cmd='catalog', limit=1)
            break
        except RuntimeError:
            time.sleep(1)
    r = e.call(cmd='catalog', limit=4000)
    off = [i for i in r['items'] if not i['on_map'] and i['static'] and not i['hidden_by_default']]
    check(len(off) > 0, f'a model not on the map: {len(off)} of {r["total"]}')
    model = off[0]['model']
    print('model:', model)
    cam = e.call(cmd='camera')
    pos = cam.get('pos') or [-8176, 12000, 900]
    placed = e.call(cmd='place', model=model, pos=[pos[0], pos[1] + 200, pos[2] - 100])
    pid = (placed.get('changed') or [placed.get('id')])[0]
    e.settle(10)
    it = item(model)
    print('after place:', it and it['on_map'])
    check(it and it['on_map'], f'placed model is «on the map»: {it}')
    e.call(cmd='select', ids=[pid])
    e.settle(4)
    e.inp({'move': [600, 500]}, {'key': 'Delete'}, frames=10)
    e.settle(10)
    it = item(model)
    print('after delete:', it and it['on_map'])
    check(it and not it['on_map'], f'deleted again, the flag goes: {it}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
