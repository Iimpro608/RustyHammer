"""«Растения» and «Заселить» on a map from «Новая карта», which grows nothing yet. Each set resolves its models
from the map, else this install's catalogue (the owner's packs), else the game's standard ones; no tile is grey.
Through input: «Лес» → a stroke → the trees stand on the ground; Ctrl+Z gives back the file byte for byte;
«Заселить область» → «Лес с опушкой» → applied, on the ground; save → reopen; a draft build exits 0.
Usage: foliage_newmap.py [scale]. Own sandbox scratchpad/sbfol (its catalogue is kept between runs),
exe from WF_EXE (default lighttarget)."""
import glob, json, os, shutil, sys, time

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
shutil.rmtree(W + '/out', ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def st():
    return ed.call(cmd='status')


def statics():
    return [e for e in ed.call(cmd='list', query='prop_static', limit=20000).get('entities', []) if e.get('class') == 'prop_static']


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


def save(p):
    ed.call(cmd='save')
    return open(p, 'rb').read()


def ground_gap(e):
    """Bottom of the model's box over the world ground under it (negative: sunk), or None when no ground is
    found. The box, not the origin: some models (a tree for a cliff edge) hang below their origin."""
    x, y, _ = e['origin']
    bottom = e['box'][0][2]
    for dx, dy in ((0, 0), (24, 0), (-24, 0), (0, 24), (0, -24), (48, 48), (-48, -48)):
        for up in (1, 8):
            h = ed.call(cmd='raycast', **{'from': [x + dx, y + dy, bottom + up]}, dir=[0, 0, -1])
            if h.get('hit') and not h.get('entity'):
                return bottom - h['point'][2]
    return None

def on_ground(items, what):
    gaps = [ground_gap(e) for e in items]
    bad = [(e['id'], g) for e, g in zip(items, gaps) if g is None or not (-48 <= g <= 6)]
    check(items and not bad, f'{what}: {len(items)} stand on the ground (box bottom within 48 under to 6 over the ground), off: {bad[:5]}')


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Лесок'}, frames=4)
    ed.click('newmap:size:small')
    # «Сумерки» (the default) uses sky_day02_09, whose faces vbsp refuses (exit 1): reported apart
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -1400, 500], ang=[22, 90])
    ed.settle(10)
    check(len(statics()) == 0, f'the new map grows nothing: {len(statics())}')

    # the catalogue is built on a first start; the sets take it once it is read and tagged
    def cat_ready():
        c = st().get('catalog') or {}
        return c.get('ready')
    wait(cat_ready, 900, 2)
    time.sleep(3)
    presets = st()['foliage']['presets']
    for p in presets:
        print(f"  {p['key']:7} {p['from']:40} {[m.rsplit('/', 1)[-1] for m in p['models']]}")
    check(all(p['models'] for p in presets), f'no set is empty: {[(p["key"], len(p["models"])) for p in presets]}')
    forest = next(p for p in presets if p['key'] == 'forest')
    # whether they reach the game is foliage_bsp.py's question; here only that they come from a known place
    check(forest['from'] in ('стандартные модели игры', 'с этой карты') or forest['from'].startswith('из каталога'), f'«Лес» says where its models come from: {forest["from"]}')

    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    check(st()['foliage']['brush']['on'], 'brush on')
    tiles = {k: ed.rect(f'foliage:preset:{k}') for k in ('forest', 'edge', 'bushes', 'rocks', 'wet')}
    check(all(tiles.values()), 'five set tiles')
    check(not ed.rect('foliage:find'), 'no set needs «Выбрать в каталоге» (none grey)')
    hint, card = ed.rect('foliage:pick_hint'), ed.rect('foliage:card')
    check(hint and card and hint[1] >= max(r[3] for r in tiles.values()) and hint[3] <= card[3] + 1 and hint[2] <= card[2] + 1,
          f'the «choose a set» hint {hint} sits under the tiles, wrapped, inside the visible card {card}')
    print(ed.shot('card_hint'))
    ed.click('foliage:preset:forest', frames=4)
    check(st()['foliage']['brush']['models'] == forest['models'], 'a click on «Лес» puts its models in the brush')
    print(ed.shot('card'))

    # 1. a stroke, on the ground; Ctrl+Z gives back the file byte for byte
    before = save(path)
    ids0 = {e['id'] for e in statics()}
    a, b = view_mid(-180, 120), view_mid(180, 120)
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': 30}}, {'wait': 3}, {'release': 'left'}, frames=6)
    wait(lambda: len(statics()) > len(ids0), 15)
    new = [e for e in statics() if e['id'] not in ids0]
    check(new and all((e.get('model') or '').lower() in forest['models'] for e in new), f'the stroke put «Лес» trees down: {len(new)}')
    on_ground(new, 'stroke trees')
    ed.call(cmd='camera', pos=[0, -1300, 60], ang=[2, 90])
    ed.settle(20)
    print(ed.shot('stroke_side'))
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    wait(lambda: len(statics()) == len(ids0), 10)
    check(save(path) == before, 'Ctrl+Z after the stroke: the saved file is byte-exact the one before it')

    # 2. «Заселить область» → «Лес с опушкой» → applied
    ed.call(cmd='camera', pos=[0, -2600, 1400], ang=[30, 90])
    ed.settle(10)
    ed.click('foliage:populate', frames=8)
    ed.click('populate:area:map', frames=6)
    ed.click('populate:recipe:forest_edge', frames=6)
    p = wait(lambda: (lambda s: s if s['state'] not in ('planning', 'idle') else None)(st()['populate']), 180, 0.3)
    check(p and p['state'] == 'ready', f'«Лес с опушкой» plans on the new map: {p}')
    print(ed.shot('plan'))
    ids1 = {e['id'] for e in statics()}
    ed.click('populate:apply', frames=6)
    wait(lambda: st()['populate']['state'] not in ('laying', 'ready'), 180, 0.3)
    laid = [e for e in statics() if e['id'] not in ids1]
    check(len(laid) > 20, f'the plan is laid: {len(laid)} things')
    on_ground(laid[:60], 'laid by «Заселить»')
    ed.call(cmd='camera', pos=[0, -1800, 90], ang=[3, 90])
    ed.settle(20)
    time.sleep(2)
    print(ed.shot('populated_side'))
    if ed.rect('populate:close'):
        ed.click('populate:close', frames=6)

    # 3. save → reopen
    n3 = len(statics())
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    wait(lambda: st().get('unsaved') is False, 30, 0.2)
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    check(len(statics()) == n3, f'reopened: {len(statics())} static props, saved {n3}')

    # 4. draft build
    ed.click('tool:Собрать', frames=10)
    ed.click('build:mode:draft', frames=4)
    ed.click('build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'the draft build exits 0: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
    check(bool(glob.glob(W + '/out/**/*.bsp', recursive=True)), f'a BSP in {W}/out')
finally:
    ed.stop()
finish()
