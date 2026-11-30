"""Models of the catalogue's packs (export packs, addons, workshop) placed on a new map by clicks, and pack trees
planted by a «Растения» stroke, all reach the draft BSP: none is missing. Every one that players may not have is named by the build window's warning, and after
«Вложить в карту» each such model is inside the BSP. Usage: assets_packs_bsp.py [scale]"""
import glob, io, os, shutil, sys, time, zipfile

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout and not (ed.call(cmd='status').get('catalog') or {}).get('ready'):
        time.sleep(0.5)


def props(ed):
    return [e for e in ed.call(cmd='list').get('entities', []) if (e.get('model') or '').endswith('.mdl')]


def ws(ed):
    return (ed.call(cmd='assets', op='state') or {}).get('workshop') or {}


def wait_ws(ed, pred, timeout=10):
    t0 = time.time()
    w = ws(ed)
    while time.time() - t0 < timeout and not pred(w):
        ed.settle(6)
        w = ws(ed)
    return w


def tile_point(ed):
    """The top of the first tile; the right panel is scrolled by the wheel when the tiles start below the window."""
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


def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=20)
    ed.settle(10)


scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'apb{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nmb'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfapb.exe'
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
for d in (W + '/maps', W + '/lad', W + '/out', W + '/autosave'):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
os.makedirs(nmlib.SHOTS, exist_ok=True)
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')

GOOD = ('rock', 'tree', 'stump', 'plant', 'furn', 'ware', 'light')
WANT = 6
GOTHIC = ('models/batrexus/gothic/shared/static/ow_forest_tree_v1.mdl', 'models/batrexus/gothic/shared/static/ow_lob_tree_v2.mdl')
# only ever on the brush, never placed by hand, so nothing else has loaded them before the stroke
BRUSH = ('models/batrexus/gothic/shared/static/ow_forest_tree_v4.mdl', 'models/batrexus/gothic/shared/static/ow_lob_tree_v10.mdl',
         'models/batrexus/gothic/shared/static/ow_lob_tree_v5.mdl')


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
    if ed.wait_rect('job:close', 10):
        ed.click('job:close', frames=8)
    return job


def game_files():
    """Every path in the game's own VPKs: what each player has, so it needs no warning and no packing."""
    import assetslib as A
    out = set()
    for d in (os.path.dirname(A.HL2) + '/garrysmod', A.HL2):
        for p in glob.glob(d + '/*_dir.vpk'):
            out |= set(A.Vpk(p).files)
    return out


def bsp():
    from assetslib import bsp_static_props, bsp_lump
    bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
    if not bsps:
        return set(), '', set()
    p = max(bsps, key=os.path.getmtime)
    data = open(p, 'rb').read()
    pak = {n.lower().replace('\\', '/') for n in zipfile.ZipFile(io.BytesIO(bsp_lump(data, 40))).namelist()}
    return set(bsp_static_props(p)), bsp_lump(data, 0).decode('latin1').lower(), pak


ed = Ed(tag, scale=scale)
placed = []
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    wait_catalogue(ed)
    items = [i for i in (ed.call(cmd='catalog', limit=20000) or {}).get('items', [])
             if i['pack'] not in ('stock', 'project', 'Стандартные модели игры') and i.get('static') and not i.get('hidden_by_default') and i['cat'] in GOOD]
    # one model from each of several packs, export packs first: those are what a beginner meets in the catalogue
    seen, pick = set(), []
    for i in sorted(items, key=lambda i: (i['pack'] == 'addons', len(i['model']))):
        if i['pack'] not in seen:
            seen.add(i['pack'])
            pick.append(i)
    # trees «Лес» once planted from Gothic MEGAPACK, of which only some reached the BSP
    gothic = [i for i in items if i['model'] in GOTHIC]
    pick = gothic + [i for i in pick if i['model'] not in GOTHIC]
    print('  packs to try:', [(i['pack'], i['model']) for i in pick[:WANT * 2]], flush=True)
    ed.call(cmd='camera', pos=[0, -1400, 900], ang=[35, 90])
    ed.settle(20)
    ed.key('Escape', frames=3)
    ed.click('group:things', frames=6)
    u = ed.ui()
    v, z = u['view_rect'], u.get('zoom') or 1
    for k, it in enumerate(pick[:WANT * 2]):
        if len(placed) >= WANT:
            break
        ed.click('group:things', frames=6)
        ed.settle(10)
        if not ed.rect('tool:Поставить'):
            u = ed.ui()
            print('  no «Поставить»:', ed.shot(f'no_place_{k}'), u.get('windows'), u.get('tool'), u.get('group'), flush=True)
            ed.key('Escape', frames=6)
            ed.click('group:things', frames=6)
        ed.click('tool:Поставить', frames=6)
        search(ed, it['model'].rsplit('/', 1)[-1][:-4])
        t0 = time.time()
        while time.time() - t0 < 10 and not (ed.rect('model:0') and (ed.ui().get('cat_rows') or [{}])[0].get('model') == it['model']):
            ed.settle(6)
        if (ed.ui().get('cat_rows') or [{}])[0].get('model') != it['model']:
            continue
        ed.click_at(*tile_point(ed), frames=8)
        t0 = time.time()
        while time.time() - t0 < 5 and it['model'] not in str(ed.ui().get('tool')).lower():
            ed.settle(6)
        # spread along the view so the things do not stand in one another
        x = v[0] + (v[2] - v[0]) * (0.25 + 0.12 * len(placed))
        ed.inp({'move': [x, (v[1] + v[3]) / 2]}, {'wait': 6}, frames=4)
        ed.inp({'click': 'left'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not [p for p in props(ed) if p['model'] == it['model']]:
            ed.settle(6)
        if [p for p in props(ed) if p['model'] == it['model']]:
            placed.append(it['model'])
        ed.key('Escape', frames=4)
    check(len(placed) >= 3, f'models of several packs placed by clicks: {placed}')

    # a «Растения» stroke with the pack trees put on the brush by catalogue clicks
    ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=8)
    ed.settle(10)
    for m in BRUSH:
        if m in ((ed.ui().get('foliage') or {}).get('models') or []):
            continue
        search(ed, m.rsplit('/', 1)[-1][:-4])
        t0 = time.time()
        while time.time() - t0 < 10 and (ed.ui().get('cat_rows') or [{}])[0].get('model') != m:
            ed.settle(6)
        if (ed.ui().get('cat_rows') or [{}])[0].get('model') == m:
            ed.click_at(*tile_point(ed), frames=8)
    brush = (ed.ui().get('foliage') or {}).get('models') or []
    check(all(m in brush for m in BRUSH), f'the pack trees are on the «Растения» brush: {brush}')
    n0 = len(props(ed))
    # view_rect is in window pixels already; the lower corner holds the light switch and its note
    a, b = [v[0] + (v[2] - v[0]) * 0.25, v[1] + (v[3] - v[1]) * 0.35], [v[0] + (v[2] - v[0]) * 0.65, v[1] + (v[3] - v[1]) * 0.35]
    ed.inp({'move': a}, {'wait': 4}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 24, a[1] + (b[1] - a[1]) * k / 24]} for k in range(25)], {'wait': 4}, {'release': 'left'}, frames=12)
    ed.settle(20)
    planted = [p['model'] for p in props(ed)][n0:]
    check(len(props(ed)) > n0 and any(m in BRUSH for m in planted), f'the stroke plants the pack trees: {len(props(ed)) - n0} new, {sorted(set(planted))[:6]}')
    ed.shot('stroke')
    ed.key('Escape', frames=4)
    on_map = sorted({p['model'] for p in props(ed)})
    placed = sorted(set(placed) | {m for m in on_map if m in BRUSH})
    # a pack may list a model the game itself has (props_forest/log.mdl): every player has that one
    have = game_files()
    shipped = [m for m in placed if m in have]
    print('  in the game\'s own VPKs:', shipped, flush=True)
    placed = [m for m in placed if m not in have]

    w = wait_ws(ed, lambda w: w.get('things'))
    job = build(ed)
    check(job.get('exit') == 0, f'the draft build: {job.get("exit")}')
    sp, ents, pak = bsp()
    gone = [m for m in on_map if m not in sp and m not in ents]
    check(not gone, f'every model on the map is in the BSP, missing {len(gone)} of {len(on_map)}: {gone}')
    # what is not in the game's own files must be warned about: the warning counts each pack model on the map
    named = w.get('models') or 0
    check(named == len(placed), f'the warning names each pack model and no game model: {named} for {len(placed)} ({w.get("line")})')

    ed.click('tool:Собрать', frames=10)
    if ed.wait_rect('build:ws_pack', 15):
        ed.click('build:ws_pack', frames=8)
        ed.wait_rect('build:ws_yes', 5)
        ed.click('build:ws_yes', frames=10)
    check(wait_ws(ed, lambda w: w.get('packed')).get('packed') is True, '«Вложить в карту» → «Да, вложить» from the build window')
    ed.shot('packed')
    ed.key('Escape', frames=8)
    job = build(ed)
    check(job.get('exit') == 0, f'the draft build with them packed: {job.get("exit")}')
    sp, ents, pak = bsp()
    not_in = [m for m in placed if m not in pak]
    check(not not_in and not [m for m in placed if m not in sp and m not in ents], f'packed: each model is inside the BSP, not inside: {not_in}')
finally:
    ed.stop()
finish()
