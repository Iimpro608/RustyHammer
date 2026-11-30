"""«Растения» and «Заселить» on a map from «Новая карта», which grows nothing yet: the sets are filled from the
catalogue, a brush stroke puts plants down, «Лес с опушкой» plans and lays a forest, save → reopen keeps them.
Usage: foliage_newmap.py [scale]. Own sandbox scratchpad/sbfol (its catalogue is kept between runs),
exe from WF_EXE (default lighttarget)."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sbfol'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wffol.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'fol{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def st():
    return ed.call(cmd='status')


def statics():
    return st()['foliage']['static_props']


def wait(cond, limit=120, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def view_mid(dx=0.0, dy=0.0):
    v = ed.ui()['view_rect']
    return [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + dy]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Лесок'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -1400, 700], ang=[30, 90])
    ed.settle(10)
    check(statics() == 0, f'the new map grows nothing: {statics()}')

    # the catalogue is built on a first start; the sets fill once it and its tags are ready
    full = wait(lambda: (lambda p: p if all(x['models'] for x in p) else None)(st()['foliage']['presets']), 600, 2)
    presets = st()['foliage']['presets']
    for p in presets:
        print(f"  {p['key']:7} {[m.rsplit('/', 1)[-1] for m in p['models']]}")
    check(bool(full), f'every set has models from the catalogue: {[(p["key"], len(p["models"])) for p in presets]}')

    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    check(st()['foliage']['brush']['on'], 'brush on')
    check(all(ed.rect(f'foliage:preset:{k}') for k in ('forest', 'edge', 'bushes', 'rocks', 'wet')), 'five set tiles')
    print(ed.shot('card'))
    ed.click('foliage:preset:forest', frames=4)
    want = next(p for p in presets if p['key'] == 'forest')['models']
    check(st()['foliage']['brush']['models'] == want, 'forest set picked into the brush')

    # 1. a stroke
    n0 = statics()
    a, b = view_mid(-150, 60), view_mid(150, 60)
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': 30}}, {'wait': 3}, {'release': 'left'}, frames=6)
    n1 = wait(lambda: (lambda n: n if n > n0 else None)(statics()), 15)
    check(bool(n1), f'a stroke put trees down: {n0} -> {statics()}')
    print(ed.shot('stroke'))

    # 2. «Заселить» over the whole map
    ed.call(cmd='populate', op='plan', area='map', recipe='forest_edge', seed=7)
    p = wait(lambda: (lambda s: s if s['state'] != 'planning' else None)(st()['populate']), 120, 0.3)
    items = ed.call(cmd='populate', op='items') if p and p['state'] == 'ready' else {}
    got = len(items.get('items') or [])
    check(got > 0, f'«Лес с опушкой» plans on the new map: {got} things ({p and p["state"]})')
    n2 = statics()
    ed.call(cmd='populate', op='apply')
    wait(lambda: st()['populate']['state'] != 'laying', 120, 0.3)
    n3 = statics()
    check(n3 > n2, f'the plan is laid: {n2} -> {n3}')
    ed.call(cmd='camera', pos=[0, -2600, 1400], ang=[30, 90])
    ed.settle(20)
    time.sleep(2)
    print(ed.shot('populated'))

    # 3. save → reopen
    ed.call(cmd='save', path=path)
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    check(statics() == n3, f'reopened: {statics()} static props, saved {n3}')
finally:
    ed.stop()
finish()
