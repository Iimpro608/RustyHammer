"""Models of the installed addons and workshop packages are offered on a map made by «Новая карта» without importing:
the catalogue says where its models come from, a search by name finds an addon model, a click and a click on the
ground place it, save → reopen keeps it, and the draft build has it (the model is unpacked from its .gma for the
compilers). Usage: assets_addons.py [scale]"""
import glob, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'aad{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nma'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfaad.exe'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
shutil.rmtree(W + '/autosave', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')

def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=20)
    ed.settle(10)


def first_model(ed, timeout=20):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if ed.rect('model:0'):
            return True
        ed.settle(6)
    return False


def tile_point(ed):
    """The top of the first tile; the right panel is scrolled the way a hand does it when the list starts below the window."""
    r = ed.rect('model:0')
    u = ed.ui()
    z = u.get('zoom') or 1
    bottom = u['view_rect'][3]
    for _ in range(12):
        if r[1] + 30 * z < bottom:
            break
        ed.inp({'move': [r[0] + 10, bottom - 60]}, {'wait': 2}, {'wheel': -3}, {'wait': 4}, frames=6)
        r = ed.rect('model:0')
    return [(r[0] + r[2]) / 2, min((r[1] + r[3]) / 2, r[1] + 20 * z)]


def click_tile(ed):
    ed.click_at(*tile_point(ed), frames=8)


def _unused_hover(ed):
    c = tile_point(ed)
    ed.inp({'move': [c[0] + 1, c[1]]}, {'move': c}, frames=4)
    for _ in range(20):
        ed.settle(10)
        if ed.rect('tip:model'):
            return True
    return False


def props(ed, cls=None):
    out = []
    for e in ed.call(cmd='list').get('entities', []):
        if (e.get('model') or '').endswith('.mdl') and (cls is None or e.get('class') == cls):
            out.append(e)
    return out


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('ready'):
            return c
        time.sleep(0.5)
    return {}


# scenery first: these are what a beginner would set on a map
GOOD = ('rock', 'tree', 'stump', 'plant', 'furn', 'ware', 'build', 'light')


def pick_addon_model(ed):
    r = ed.call(cmd='catalog', pack='addons', limit=5000) or {}
    items = [i for i in r.get('items', []) if not i.get('hidden_by_default')]
    items.sort(key=lambda i: (i['cat'] not in GOOD, 'content_races' in i['pack'], len(i['model'])))
    return r.get('total', 0), items


ed = Ed(tag, scale=scale)
vmf = None
model = None
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    vmf = ed.app().get('map')
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    c = wait_catalogue(ed)
    check(c.get('ready'), f'the catalogue is ready: {c}')
    check((c.get('addons_shown') or 0) > 0, f'installed addon and workshop models are offered: {c.get("addons")} ({c.get("addons_shown")} shown)')
    src = dict(c.get('sources') or [])
    check('аддоны и мастерская' in src, f'the catalogue counts them apart: {src}')
    total, items = pick_addon_model(ed)
    check(bool(items), f'an addon model to place: {total} in the pack')
    ed.call(cmd='camera', pos=[0, -1400, 900], ang=[35, 90])
    ed.settle(20)

    ed.key('Escape', frames=3)
    ed.click('group:things', frames=6)
    ed.click('tool:Поставить', frames=6)
    r = ed.wait_rect('browser:sources')
    check(r is not None, 'the line «Откуда модели» is over the catalogue')
    for it in items[:8]:
        stem = it['model'].rsplit('/', 1)[-1][:-4]
        search(ed, stem)
        if first_model(ed, 10):
            model = it['model']
            break
    check(model is not None, f'a search by name finds an addon model: {model} ({items[0]["pack"] if items else ""})')
    if model:
        ed.shot('1_addon_search')
        click_tile(ed)
        t = ed.ui().get('tool')
        check(isinstance(t, str) and model in t.lower(), f'the addon model is in hand: {t}')
        u = ed.ui()
        v = u['view_rect']
        z = u.get('zoom') or 1
        ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
        ed.inp({'click': 'left'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not [p for p in props(ed) if p['model'] == model]:
            ed.settle(6)
        got = [p for p in props(ed) if p['model'] == model]
        check(len(got) == 1, f'it is placed: {[(p["class"], p["model"]) for p in got]}')
        ed.key('Escape', frames=4)
        ed.settle(30)
        ed.shot('2_addon_placed')
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while ed.call(cmd='status').get('unsaved') is not False and time.time() - t0 < 30:
        time.sleep(0.2)
    check(ed.call(cmd='status').get('unsaved') is False, 'saved')
finally:
    ed.stop()

if vmf and model:
    ed = Ed(tag + 'r', args=(vmf,), scale=scale)
    try:
        ed.wait_loaded()
        again = [p for p in props(ed) if p['model'] == model]
        check(len(again) == 1, f'reopened, the addon model is there: {len(again)}')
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
        check(job.get('exit') == 0, f'the map builds: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
        bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
        if bsps:
            from assetslib import bsp_static_props, bsp_lump
            bsp = max(bsps, key=os.path.getmtime)
            data = open(bsp, 'rb').read()
            sp = bsp_static_props(bsp)
            ents = bsp_lump(data, 0).decode('latin1').lower()
            check(model in sp or model in ents, f'the addon model is in the BSP ({"static prop" if model in sp else "entity"})')
            unpacked = glob.glob(W + '/out/**/.rh_addon_models/' + model, recursive=True)
            print('  unpacked for the compilers:', unpacked[:1] or 'no (the model is in an unpacked addon folder)', flush=True)
        else:
            check(False, f'a BSP in {W}/out')
    finally:
        ed.stop()
finish()
