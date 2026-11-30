"""A build never deletes what it did not write: files someone keeps in <output>/addon_models survive a draft build
without addon models and one with them; no new file appears there, no build work folder is left, and the addon model
still reaches the BSP. Everything is done by input. Usage: assets_addon_out.py [scale]"""
import glob, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'aao{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nmo'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfaao.exe'
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
for d in (W + '/maps', W + '/lad', W + '/out', W + '/autosave'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')
GOOD = ('rock', 'tree', 'stump', 'plant', 'furn', 'ware', 'build', 'light')


def plant_foreign(out):
    """What an owner might keep there: a note and a model file of his own."""
    files = {out + '/addon_models/owner_note.txt': b'mine', out + '/addon_models/models/mine/keep.mdl': b'IDST-not-a-real-model'}
    for p, b in files.items():
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'wb').write(b)
    return files


def survived(files):
    return [p for p, b in files.items() if not (os.path.isfile(p) and open(p, 'rb').read() == b)]


def build(ed):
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
    # the result window sits over the view; a person closes it with its button
    if ed.wait_rect('job:close', 10):
        ed.click('job:close', frames=8)
    return job


def bsp_has(model):
    from assetslib import bsp_static_props, bsp_lump
    bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
    if not bsps:
        return False
    bsp = max(bsps, key=os.path.getmtime)
    return model in bsp_static_props(bsp) or model in bsp_lump(open(bsp, 'rb').read(), 0).decode('latin1').lower()


def tree():
    """Every file under the output folder, so a build's own writes can be told from the owner's."""
    # os.walk, not glob: glob skips folders whose names start with a dot
    return {os.path.join(d, f).replace('\\', '/') for d, _, fs in os.walk(W + '/out') for f in fs}


ed = Ed(tag, scale=scale)
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    vmf = ed.app().get('map')
    name = os.path.splitext(os.path.basename(vmf))[0]
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    t0 = time.time()
    while not (ed.call(cmd='status').get('catalog') or {}).get('ready') and time.time() - t0 < 240:
        time.sleep(0.5)

    # a first build tells where this map's output folder is
    job = build(ed)
    check(job.get('exit') == 0, f'the empty map builds: {job.get("exit")}')
    bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
    check(bool(bsps), 'a BSP was written')
    out = os.path.dirname(max(bsps, key=os.path.getmtime)).replace('\\', '/')
    print('  output folder:', out, flush=True)
    files = plant_foreign(out)

    before = tree()
    job = build(ed)
    check(job.get('exit') == 0, f'built again without addon models: {job.get("exit")}')
    check(not survived(files), f'the owner files in addon_models survive a build without addon models: lost {survived(files)}')
    new = sorted(p for p in tree() - before if 'addon' in p.lower())
    check(not new, f'without addon models the build writes no unpack folder: {new[:3]}')

    # an addon model on the map, then the same build
    r = ed.call(cmd='catalog', pack='addons', limit=5000) or {}
    items = [i for i in r.get('items', []) if not i.get('hidden_by_default')]
    items.sort(key=lambda i: (i['cat'] not in GOOD, len(i['model'])))
    ed.click('group:things', frames=6)
    ed.click('tool:Поставить', frames=6)
    model = None
    for it in items[:8]:
        ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'},
               {'text': it['model'].rsplit('/', 1)[-1][:-4]}, frames=20)
        t0 = time.time()
        while time.time() - t0 < 10 and not ed.rect('model:0'):
            ed.settle(6)
        if ed.rect('model:0') and (ed.ui().get('cat_rows') or [{}])[0].get('model') == it['model']:
            model = it['model']
            break
    check(model is not None, f'an addon model is found: {model}')
    if model:
        r0 = ed.rect('model:0')
        ed.click_at((r0[0] + r0[2]) / 2, (r0[1] + r0[3]) / 2, frames=8)
        t0 = time.time()
        while time.time() - t0 < 5 and model not in str(ed.ui().get('tool')).lower():
            ed.settle(6)
        check(model in str(ed.ui().get('tool')).lower(), f'in hand: {ed.ui().get("tool")}')
        u = ed.ui()
        v, z = u['view_rect'], u.get('zoom') or 1
        ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
        ed.inp({'click': 'left'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not [e for e in ed.call(cmd='list').get('entities', []) if e.get('model') == model]:
            ed.settle(6)
        placed = any(e.get('model') == model for e in ed.call(cmd='list').get('entities', []))
        if not placed:
            ed.shot('not_placed')
        check(placed, f'placed {model}')
        ed.key('Escape', frames=4)
        job = build(ed)
        check(job.get('exit') == 0, f'built with the addon model: {job.get("exit")}')
        check(not survived(files), f'the owner files survive a build with addon models: lost {survived(files)}')
        check(bsp_has(model), f'{model} is in the BSP')
        job = build(ed)
        check(job.get('exit') == 0 and not survived(files) and bsp_has(model), f'a second build clears only its own unpacked files and builds again: {job.get("exit")}, lost {survived(files)}')
        # the unpacked copy lives in the build's own work folder, which goes away with the build
        in_owner = sorted(p for p in tree() if p.startswith(out + '/addon_models/'))
        check(in_owner == sorted(files), f'addon_models holds only what the owner put there: {[p for p in in_owner if p not in files][:3]}')
        left = [p for p in tree() if '/.rh_build/' in p]
        check(not left, f'no build work folder is left behind: {left[:3]}')
finally:
    ed.stop()
finish()
