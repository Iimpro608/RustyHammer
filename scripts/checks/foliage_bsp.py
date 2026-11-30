"""Every built-in «Растения» set on a new map plants only what reaches every player: a stroke of each set and
«Заселить» → «Лес с опушкой», a draft build, then each planted model must be a static prop of the BSP and be
either the game's own (its VPK) or packed into the BSP. 0 missing.
Usage: foliage_bsp.py [scale]. Shares the sandbox of foliage_newmap.py (scratchpad/sbfol)."""
import glob, json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish
from assetslib import HL2, Vpk, bsp_pak_names, bsp_static_props

SB = nmlib.SB
nmlib.W = SB + '/sbfol'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wffol.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'fbsp{int(scale * 10)}'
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


def view_at(fx, fy):
    v = ed.ui()['view_rect']
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


# what every Garry's Mod player has: the game's own VPKs and the HL2 content it ships with
GAME_VPKS = []
for d in glob.glob(os.path.dirname(HL2) + '/sourceengine/*_dir.vpk') + glob.glob(os.path.dirname(HL2) + '/garrysmod/*_dir.vpk'):
    try:
        GAME_VPKS.append(Vpk(d))
    except Exception:
        pass


def in_game(m):
    return any(m in v.files for v in GAME_VPKS)


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Наборы'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -2600, 1400], ang=[30, 90])
    ed.settle(10)
    wait(lambda: (st().get('catalog') or {}).get('ready'), 900, 2)
    time.sleep(3)
    presets = st()['foliage']['presets']
    for p in presets:
        print(f"  {p['key']:7} {p['from']:40} {[m.rsplit('/', 1)[-1] for m in p['models']]}")

    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    # one stroke per set, each on its own strip of the view
    for k, p in enumerate(presets):
        ed.click(f'foliage:preset:{p["key"]}', frames=4)
        y = 0.45 + 0.1 * k
        a, b = view_at(0.25, y), view_at(0.75, y)
        n0 = len(statics())
        ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': 30}}, {'wait': 3}, {'release': 'left'}, frames=6)
        check(wait(lambda: len(statics()) > n0, 15), f'«{p["label"]}» planted: {len(statics()) - n0}')
    ed.click('foliage:populate', frames=8)
    ed.click('populate:area:map', frames=6)
    ed.click('populate:recipe:forest_edge', frames=6)
    wait(lambda: st()['populate']['state'] == 'ready', 180, 0.3)
    ed.click('populate:apply', frames=6)
    wait(lambda: st()['populate']['state'] not in ('laying', 'ready'), 180, 0.3)
    if ed.rect('populate:close'):
        ed.click('populate:close', frames=6)
    planted = sorted({(e.get('model') or '').lower().replace('\\', '/') for e in statics()})
    print(f'  planted models: {len(planted)}')

    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    wait(lambda: st().get('unsaved') is False, 30, 0.3)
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
    bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
    check(bool(bsps), f'a BSP in {W}/out')
    if bsps:
        bsp = max(bsps, key=os.path.getmtime)
        sp = set(bsp_static_props(bsp))
        pak = bsp_pak_names(bsp)
        dropped = [m for m in planted if m not in sp]
        unsure = [m for m in planted if m in sp and m not in pak and not in_game(m)]
        check(not dropped, f'every planted model is a static prop of the BSP: {len(planted) - len(dropped)} of {len(planted)}, dropped {dropped[:6]}')
        check(not unsure, f'every planted model is the game\'s own or packed into the BSP: missing {unsure[:6]}')
finally:
    ed.stop()
finish()
